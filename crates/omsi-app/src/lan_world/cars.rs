//! The host's cars as this game makes them: their types read off the frame, a car the host has
//! and this game does not fetched from it (`omsi_lan::mods::vehicles::ai_car`), and a green
//! box in its place meanwhile. A car left out was still there for everybody else: a player drove
//! through it, and saw the others stop for nothing.

use super::*;
use omsi_net::traffic_table::Kind;
use std::path::Path;

/// How often it is looked whether a car that a box stands for is here now.
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_secs(1);

/// What this game has of a vehicle of the host's.
enum Own {
    Ready(Arc<VehicleType>),
    /// Being read: here in a moment.
    Reading,
    /// Not here (yet), or not to be read.
    None,
}

/// The size of the box for a vehicle that is not here, as far as its kind says it: length,
/// width, height (m).
fn box_of(kind: Kind) -> [f32; 3] {
    match kind {
        Kind::Bus => [12.0, 2.5, 3.0],
        Kind::Rail => [14.0, 2.4, 3.4],
        Kind::Truck => [9.0, 2.5, 3.3],
        Kind::Motorcycle => [2.2, 1.0, 1.4],
        Kind::Car | Kind::Other => [4.3, 1.8, 1.5],
    }
}

impl Mirror {
    /// Vehicle types loaded in the background.
    pub(super) fn take_loaded_types(&mut self) {
        let m = self;
        if m.loaded_tx.is_none() {
            let (tx, rx) = mpsc::channel();
            m.loaded_tx = Some(tx);
            m.loaded_rx = Some(rx);
        }
        if let Some(rx) = m.loaded_rx.as_ref() {
            while let Ok((path, ty)) = rx.try_recv() {
                m.loading.remove(&path);
                if ty.is_none() {
                    log::warn!(
                        "LAN: the host's vehicle {} cannot be loaded here",
                        path.display()
                    );
                }
                m.types.insert(path, ty);
            }
        }
    }

    /// The host's vehicle `file` here: this game's own, else (or when that cannot be read) the
    /// host's, asked for and fetched in the background.
    fn own_type(&mut self, t: &Traffic, root: &Path, file: &str) -> Own {
        let fetched = || omsi_lan::mods::vehicles::ai_car(file);
        let sources: [&dyn Fn() -> Option<PathBuf>; 2] = [&|| local_file(root, file), &fetched];
        for source in sources {
            let Some(path) = source() else { continue };
            match self.types.get(&path) {
                Some(Some(ty)) => return Own::Ready(ty.clone()),
                Some(None) => continue,
                None => {}
            }
            if let Some(ty) = t.loaded_type(&path) {
                self.types.insert(path, Some(ty.clone()));
                return Own::Ready(ty);
            }
            if self.loading.insert(path.clone()) {
                let tx = self.loaded_tx.clone().unwrap();
                let root = root.to_path_buf();
                std::thread::spawn(move || {
                    let ty = VehicleType::load_ai(&root, &path).ok().map(Arc::new);
                    let _ = tx.send((path, ty));
                });
            }
            return Own::Reading;
        }
        Own::None
    }

    /// Car `id` is drawn no more.
    fn take_away(
        &mut self,
        id: u32,
        t: &mut Traffic,
        view: &mut SimView,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        t.remove_car(id as u64);
        crate::view_sync::apply_traffic(t, &mut view.traffic, world, renderer, scene);
        self.drawn_cars.remove(&id);
        self.shown.remove(&id);
        self.odometer.remove(&id);
        self.glide.remove(&id);
        self.stood_in.remove(&id);
    }

    /// The cars a box stands for whose own vehicle is here by now.
    fn come_since(&mut self, t: &Traffic, root: &Path) -> Vec<u32> {
        if self.stood_in.is_empty() || self.looked.is_some_and(|l| l.elapsed() < LOOK_AGAIN) {
            return Vec::new();
        }
        self.looked = Some(Instant::now());
        let files: HashSet<String> = self.stood_in.values().cloned().collect();
        let here: HashSet<String> = files
            .into_iter()
            .filter(|file| matches!(self.own_type(t, root, file), Own::Ready(_)))
            .collect();
        self.stood_in
            .iter()
            .filter(|(_, file)| here.contains(*file))
            .map(|(id, _)| *id)
            .collect()
    }

    /// The host's cars that are gone taken away, the new ones made (their types loaded in
    /// the background first).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn add_and_remove_cars(
        &mut self,
        table: &ClientTable,
        t: &mut Traffic,
        view: &mut SimView,
        args: &LanConfig,
        world: &World,
        renderer: &Renderer,
        scene: &mut Scene,
    ) {
        let m = self;
        let mut gone: Vec<u32> = m
            .drawn_cars
            .iter()
            .copied()
            .filter(|raw| !TrafficId::from_raw(*raw).is_some_and(|id| table.get(id).is_some()))
            .collect();
        // (made again below, as themselves)
        gone.extend(m.come_since(t, &args.root));
        for id in gone {
            m.take_away(id, t, view, world, renderer, scene);
        }
        let new: Vec<TrafficId> = table
            .ids()
            .filter(|id| !m.drawn_cars.contains(&id.raw()))
            .collect();
        m.waiting = (0, 0, 0);
        for tid in new {
            let id = tid.raw();
            let Some(row) = table.get(tid) else { continue };
            let Some(look) = table.look(row) else {
                m.waiting.2 += 1;
                continue;
            };
            let (file, alone) = omsi_lan::coupled::file_of(look);
            let (file, scheme, paint) = (file.to_string(), look.scheme, look.paint.clone());
            let hof_name = row.meta.hof.clone();
            // Never run init with an incomplete host timetable. (A train's further car has none:
            // the first one's stands for the train.)
            let context = m.contexts.get(&id).cloned();
            let Some(context) = context.or_else(|| alone.then(Default::default)) else {
                m.waiting.0 += 1;
                continue;
            };
            let Some(first) = table.newest(tid) else {
                m.waiting.2 += 1;
                continue;
            };
            let (ty, own) = match m.own_type(t, &args.root, &file) {
                Own::Ready(ty) => (ty, true),
                Own::Reading => {
                    m.waiting.1 += 1;
                    continue;
                }
                Own::None => {
                    if m.types.insert(PathBuf::from(&file), None).is_none() {
                        log::warn!(
                            "LAN: the host's vehicle {file} is not installed here; a green box stands for it, and the host is asked for it"
                        );
                    }
                    let Some(ty) = omsi_lan::mods::placeholder::green(&args.root, box_of(row.kind))
                    else {
                        m.waiting.2 += 1;
                        continue;
                    };
                    (ty, false)
                }
            };
            // the repaint by its name: the index counts the host's repaints, and this game
            // may have others installed (#2018); one it does not have is not guessed at
            let scheme = if paint.is_empty() {
                scheme.map(|s| s as usize)
            } else {
                ty.paint_schemes
                    .iter()
                    .position(|p| p.name.trim().eq_ignore_ascii_case(&paint))
            };
            t.add_mirror_car(
                world,
                id as u64,
                ty.clone(),
                scheme,
                &context,
                mirror_hof(&mut m.hofs, world, &ty, &hof_name),
                DVec3::new(first.pos[0], first.pos[1], first.pos[2]),
                first.heading,
                alone,
            );
            crate::view_sync::apply_traffic(t, &mut view.traffic, world, renderer, scene);
            m.drawn_cars.insert(id);
            if !own {
                m.stood_in.insert(id, file);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The box loads as every vehicle, of the size asked for.
    #[test]
    fn a_box_stands_for_every_kind() {
        let root = std::env::temp_dir();
        for kind in [Kind::Car, Kind::Bus, Kind::Rail, Kind::Motorcycle] {
            let size = box_of(kind);
            let ty = omsi_lan::mods::placeholder::green(&root, size).expect("a box");
            let (front, rear, half) = omsi_sim::ai_traffic::model::extents(&ty, 4.5);
            let is = [front + rear, half * 2.0];
            assert!(
                (is[0] - size[0]).abs() < 0.2 && (is[1] - size[1]).abs() < 0.2,
                "{kind:?}: {is:?}"
            );
        }
    }
}
