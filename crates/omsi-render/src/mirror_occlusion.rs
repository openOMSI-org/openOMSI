//! Bounded asynchronous occlusion-query readback for mirror visibility.
//! The caller must query conservative mirror geometry against opaque scene depth.
//! No query result is valid across a changed visibility epoch.

use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

mod visibility;
pub(crate) use visibility::Visibility;

const MAX_QUERIES: u32 = 64;

pub struct MirrorOcclusion {
    pub queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    pending: Option<(u64, u64, Vec<usize>)>,
    status: Arc<AtomicU8>,
}

impl MirrorOcclusion {
    /// Only construct on a backend verified to support occlusion queries.
    pub fn new(device: &wgpu::Device) -> Self {
        let queries = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("mirror visibility"),
            ty: wgpu::QueryType::Occlusion,
            count: MAX_QUERIES,
        });
        let buffer = |label, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: u64::from(MAX_QUERIES) * 8,
                usage,
                mapped_at_creation: false,
            })
        };
        Self {
            queries,
            resolve: buffer(
                "mirror query resolve",
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            ),
            read: buffer(
                "mirror query readback",
                wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            ),
            pending: None,
            status: Arc::new(AtomicU8::new(0)),
        }
    }

    pub fn available(&self, count: usize) -> bool {
        self.pending.is_none() && count > 0 && count <= MAX_QUERIES as usize
    }

    /// Call after submitting the pass that wrote every query in order.
    /// Each ID must represent all surfaces using that mirror texture.
    pub fn resolve(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        epoch: u64,
        frame: u64,
        ids: Vec<usize>,
    ) -> bool {
        if !self.available(ids.len()) {
            return false;
        }
        let n = ids.len() as u32;
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("mirror visibility resolve"),
        });
        enc.resolve_query_set(&self.queries, 0..n, &self.resolve, 0);
        enc.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, u64::from(n) * 8);
        queue.submit([enc.finish()]);
        self.status.store(0, Ordering::Relaxed);
        self.pending = Some((epoch, frame, ids));
        let status = self.status.clone();
        self.read.map_async(wgpu::MapMode::Read, .., move |result| {
            status.store(if result.is_ok() { 1 } else { 2 }, Ordering::Release);
        });
        true
    }

    /// Nonblocking. Missing, failed or stale results mean render normally.
    /// `epoch` is only asked for once a result is ready; `None` discards it as stale.
    pub fn collect(&mut self, epoch: impl FnOnce() -> Option<u64>, frame: u64) -> Vec<usize> {
        let status = self.status.load(Ordering::Acquire);
        if status == 0 {
            return Vec::new();
        }
        let Some((submitted_epoch, submitted_frame, ids)) = self.pending.take() else {
            return Vec::new();
        };
        self.status.store(0, Ordering::Relaxed);
        if status != 1 {
            return Vec::new();
        }
        let epoch = epoch();
        let hidden = crate::mapped(self.read.slice(0..ids.len() as u64 * 8))
            .map(|bytes| {
                hidden_ids(
                    &ids,
                    bytemuck::cast_slice(&bytes),
                    epoch.is_some_and(|epoch| {
                        result_fresh(submitted_epoch, epoch, submitted_frame, frame)
                    }),
                )
            })
            .unwrap_or_default();
        crate::unmap(&self.read);
        hidden
    }
}

fn result_fresh(submitted_epoch: u64, epoch: u64, submitted_frame: u64, frame: u64) -> bool {
    submitted_epoch == epoch
        && frame
            .checked_sub(submitted_frame)
            .is_some_and(|age| age <= 2)
}

fn hidden_ids(ids: &[usize], samples: &[u64], fresh: bool) -> Vec<usize> {
    if !fresh || ids.len() != samples.len() {
        return Vec::new();
    }
    let mut hidden: Vec<_> = ids
        .iter()
        .copied()
        .enumerate()
        .filter(|(i, id)| {
            samples[*i] == 0
                && ids
                    .iter()
                    .zip(samples)
                    .all(|(other, count)| other != id || *count == 0)
        })
        .map(|(_, id)| id)
        .collect();
    hidden.sort_unstable();
    hidden.dedup();
    hidden
}

#[cfg(test)]
mod tests {
    use super::{hidden_ids, result_fresh};
    #[test]
    fn delayed_future_and_changed_context_results_fail_open() {
        assert!(result_fresh(7, 7, 10, 11));
        assert!(result_fresh(7, 7, 10, 12));
        assert!(!result_fresh(7, 7, 10, 13));
        assert!(!result_fresh(7, 8, 10, 11));
        assert!(!result_fresh(7, 7, 10, 9));
    }
    #[test]
    fn all_surface_results_are_required_and_ids_are_unique() {
        assert_eq!(hidden_ids(&[2, 2, 3], &[0, 0, 1], true), vec![2]);
        assert!(hidden_ids(&[2, 2], &[0, 1], true).is_empty());
        assert!(hidden_ids(&[2, 2], &[0], true).is_empty());
    }
    #[test]
    fn only_fresh_fully_hidden_surfaces_are_culled() {
        assert_eq!(hidden_ids(&[0, 1, 2], &[0, 1, 42], true), vec![0]);
        assert!(hidden_ids(&[0], &[0], false).is_empty());
        assert!(hidden_ids(&[0], &[], true).is_empty());
        assert!(hidden_ids(&[0, 0], &[0, 1], true).is_empty());
    }
}
