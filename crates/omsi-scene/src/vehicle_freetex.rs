//! Bounded caches for script-switched vehicle pictures.
use super::*;

const KEEP_PICTURES: usize = 32;
const KEEP_BYTES: u64 = 16 * 1024 * 1024;
const DISPLAY_BUDGET: usize = 72 << 20;

/// One small batch per player bus. The slot still chooses its picture at
/// the usual time. Never wait for a worker or cache a speculative miss.
// Erase the backend types here. Otherwise every worker borrowing World
// has to prove Send through the whole graphics device and its resources.
type FinishUpload = Box<dyn FnOnce(&Renderer) -> Option<omsi_render::PreparedTexture> + Send>;
type DisplayPicture = (Vec<u8>, Image, Option<FinishUpload>);
pub(super) type DisplayPictures = Mutex<HashMap<PathBuf, DisplayPicture>>;

impl VehicleRender {
    /// Some dashboards switch several large PNGs on the same tick. Read
    /// direct string assignments to actual display slots on the loading
    /// pool. Computed names and pictures already in use take the usual path.
    pub fn prepare_displays(
        &mut self,
        world: &World,
        renderer: &Renderer,
        scene: &Scene,
        vehicle: &omsi_sim::VehicleInstance,
    ) {
        if !cfg!(windows) || omsi_render::no_device(&renderer.device) {
            return;
        }
        let program = vehicle.ty.program.clone();
        let ahead = Arc::new(DisplayPictures::default());
        let mut dirs = HashMap::new();
        for f in self.variants.iter_mut().flat_map(|v| &mut v.free) {
            if let Some(id) = program.str_var(&f.var) {
                dirs.entry(id)
                    .or_insert_with(|| (f.dirs.clone(), vehicle.str_var(&f.var)));
                f.ahead = Some(ahead.clone());
            }
        }
        if dirs.is_empty() {
            return;
        }
        let weak = Arc::downgrade(&ahead);
        let mut room = world.display_upload_room(renderer, scene);
        let device = renderer.device.clone();
        let queue = renderer.queue.clone();
        crate::threads::background_pool().spawn(move || {
            use omsi_script::Op;
            let mut seen = hashbrown::HashSet::new();
            let mut left = DISPLAY_BUDGET;
            for pair in program.blocks.iter().flat_map(|b| b.ops.windows(2)) {
                let [Op::PushStr(i), Op::StoreStr(id)] = pair else {
                    continue;
                };
                let Some((folders, current)) = dirs.get(id) else {
                    continue;
                };
                let name = &program.strings[*i as usize];
                if !name.to_ascii_lowercase().ends_with(".png")
                    || name.eq_ignore_ascii_case(current)
                    || !seen.insert((*id, name))
                {
                    continue;
                }
                if seen.len() > 24 || weak.strong_count() == 0 {
                    break;
                }
                let refs: Vec<_> = folders.iter().map(PathBuf::as_path).collect();
                let Some(path) = omsi_texture::find_texture_uncached(name, &refs) else {
                    continue;
                };
                let Some((bytes, img)) = display_png(&path, left) else {
                    continue;
                };
                // Keep the CPU pixels for live reload and fallback. No queue
                // submission or GPU wait here, and never hold the batch lock
                // while creating or writing a texture.
                if weak.strong_count() == 0 {
                    break;
                }
                let upload =
                    omsi_render::PendingMipUpload::try_new(&device, &queue, &img, &mut room)
                        .map(|pending| -> FinishUpload { Box::new(move |r| pending.finish(r)) });
                let Some(ready) = weak.upgrade() else { break };
                let mut batch = ready.lock();
                batch.insert(path, (bytes, img, upload));
                left = DISPLAY_BUDGET
                    - batch
                        .values()
                        .map(|(b, img, _)| b.len() + img.rgba.len())
                        .sum::<usize>();
            }
        });
    }
}

fn display_png(path: &Path, left: usize) -> Option<(Vec<u8>, Image)> {
    // Only speculate on ordinary files, bounded before both read and decode.
    if omsi_cfg::vfs::is_virtual(path) {
        return None;
    }
    let bytes = omsi_cfg::vfs::read_bounded(path, left.min(4 << 20) as u64).ok()?;
    let reader =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png);
    let (w, h) = reader.into_dimensions().ok()?;
    if u64::from(w) * u64::from(h) > (left.checked_sub(bytes.len())? / 4) as u64 {
        return None;
    }
    let img = omsi_texture::decode_bytes(&bytes, path).ok()?;
    Some((bytes, img))
}

type ReadPicture = Option<(Arc<TextureData>, bool)>;

/// A picture looked for and read by a worker: its file and data once done (no file where
/// there is none or its picture is on the GPU already, no data for one that cannot be read).
#[derive(Clone)]
pub(super) struct Reading {
    name: String,
    data: Arc<std::sync::OnceLock<Option<(PathBuf, ReadPicture)>>>,
}

impl VehicleRender {
    /// The first pictures of its signs may come late: nobody sees this vehicle yet.
    pub fn signs_may_wait(&mut self) {
        for f in self.variants.iter_mut().flat_map(|v| &mut v.free) {
            f.may_wait = true;
        }
    }
}

impl FreeTex {
    /// Whether the picture `name` is still being read (see `read_ahead`).
    pub fn waits_for(&self, name: &str) -> bool {
        self.reading
            .as_ref()
            .is_some_and(|r| r.name == name && r.data.get().is_none())
    }

    /// Have a worker `find` the picture `name` and read it; true while the slot should go on
    /// showing the one it has. The player's own displays and a first picture do not wait,
    /// unless it may (`signs_may_wait`).
    pub fn read_ahead(
        &mut self,
        name: &str,
        find: impl FnOnce() -> Option<PathBuf> + Send + 'static,
    ) -> bool {
        if self.is_player || (self.current.is_none() && !self.may_wait) {
            return false;
        }
        if self.reading.as_ref().is_none_or(|r| r.name != name) {
            let reading = Reading {
                name: name.to_owned(),
                data: Default::default(),
            };
            let (textures, data) = (self.textures.clone(), reading.data.clone());
            let shared = self.shared.clone();
            crate::threads::background_pool().spawn(move || {
                let path = find().filter(|p| !shared.lock().contains_key(p));
                let _ = data.set(path.map(|p| {
                    let read = textures.get_gpu_fast(&p);
                    (p, read)
                }));
            });
            self.reading = Some(reading);
        }
        self.waits_for(name)
    }

    pub fn load_picture(
        &mut self,
        renderer: &Renderer,
        scene: &mut Scene,
        path: PathBuf,
    ) -> Option<TextureId> {
        let ready = self
            .ahead
            .as_ref()
            .and_then(|a| a.try_lock()?.remove(&path));
        let mut player = self.player_textures.lock();
        let mut shared = self.shared.lock();
        let max_dimension = renderer.device.limits().max_texture_dimension_2d;
        let id = if let Some(e) = shared.get_mut(&path) {
            e.1 += 1;
            if self.reloads.snapshot(e.0).is_none() {
                if let Some((data, _, _)) = self.textures.get_gpu_fast_with(&path, ready) {
                    self.reloads.remember(e.0, data);
                }
            }
            e.0
        } else {
            let read = self
                .reading
                .take_if(|r| matches!(r.data.get(), Some(Some((p, _))) if *p == path));
            let (img, worth, upload) = match read.and_then(|r| r.data.get().cloned().flatten()) {
                Some((_, read)) => read.map(|(img, worth)| (img, worth, None))?,
                None => self.textures.get_gpu_fast_with(&path, ready)?,
            };
            let id = if let Some(id) = self.spare.pop() {
                renderer.replace_texture(scene, id, &img);
                id
            } else if let Some(prepared) = upload.and_then(|finish| finish(renderer)) {
                log::debug!("using queued display upload: {}", path.display());
                renderer.add_prepared_texture(scene, prepared)
            } else {
                renderer.add_texture_data(scene, &img)
            };
            self.reloads.remember(id, img.clone());
            if worth {
                self.wants_upgrade.lock().push(path.clone());
            }
            attach_pbr(renderer, scene, &path, id);
            shared.insert(path.clone(), (id, 1));
            id
        };
        if self.is_player {
            player.insert(path.clone());
        }
        self.reloads
            .watch(path.clone(), id, &self.shared, max_dimension);
        self.held.push(path);
        Some(id)
    }

    fn over_limit(&self, scene: &Scene) -> bool {
        self.pictures.len() > KEEP_PICTURES || {
            let current_bytes = self.image.map(|id| scene.texture_bytes_of(id)).unwrap_or(0);
            let keep_bytes = KEEP_BYTES.max(current_bytes.saturating_mul(2));
            let shared = self.shared.lock();
            self.held
                .iter()
                .filter_map(|p| shared.get(p))
                .map(|(id, _)| scene.texture_bytes_of(*id))
                .sum::<u64>()
                > keep_bytes
        }
    }

    fn trim(&mut self, renderer: &Renderer, scene: &mut Scene, materials: &[MaterialId]) {
        let mut player = self.player_textures.lock();
        let mut shared = self.shared.lock();
        let keep = |id| {
            self.image == Some(id)
                || materials
                    .iter()
                    .any(|m| scene.materials.get(*m).is_some_and(|m| m.uses_texture(id)))
        };
        self.pictures
            .retain(|name, id| self.current.as_ref() == Some(name) || id.is_some_and(&keep));
        let mut gone = Vec::new();
        self.held.retain(|path| {
            let Some(e) = shared.get_mut(path) else {
                return false;
            };
            if keep(e.0) {
                return true;
            }
            e.1 = e.1.saturating_sub(1);
            if e.1 == 0 {
                gone.push(e.0);
                shared.remove(path);
                self.textures.release(path);
                player.remove(path);
            }
            false
        });
        for id in gone {
            self.reloads.forget(id);
            renderer.free_texture(scene, id);
            self.spare.push(id);
        }
    }
}

impl VariantSlot {
    pub fn trim_free_textures(&mut self, renderer: &Renderer, scene: &mut Scene) {
        if self.free_built.len() <= KEEP_PICTURES && !self.free.iter().any(|f| f.over_limit(scene))
        {
            return;
        }
        let shown = |b: &FreeBuilt| {
            b.materials()
                .any(|m| m == self.base || m == self.item || self.more.contains(&m))
        };
        let mut materials: Vec<_> = self
            .free_built
            .values()
            .filter(|b| shown(b))
            .flat_map(FreeBuilt::materials)
            .collect();
        materials.extend([self.base, self.item]);
        materials.extend(&self.more);
        self.free_built.retain(|_, b| {
            if shown(b) {
                return true;
            }
            for m in b.materials().filter(|m| !materials.contains(m)) {
                renderer.free_material(scene, m);
            }
            false
        });
        // Drop materials before their old pictures; bind groups otherwise keep the pixels alive.
        for f in &mut self.free {
            f.trim(renderer, scene, &materials);
        }
    }
}

#[cfg(test)]
#[path = "vehicle_freetex_tests.rs"]
mod tests;

impl World {
    /// Cache state and reload ownership shared by free textures in this world: one
    /// `[matl_freetex]` of a vehicle slot, standing in for `key` (`diffuse`: the slot's own
    /// texture), on the halves its bits name (see `free_texture_defs`).
    pub(super) fn free_texture_slot(
        &self,
        var: String,
        key: Option<TextureId>,
        diffuse: bool,
        halves: u32,
        dirs: &[PathBuf],
    ) -> FreeTex {
        FreeTex {
            ahead: None,
            player_textures: self.player_textures.clone(),
            is_player: false,
            remote: None,
            remote_key: String::new(),
            image: None,
            reloads: self.freetex_reloads.clone(),
            var,
            diffuse,
            key,
            halves,
            dirs: dirs.to_vec(),
            textures: self.textures.clone(),
            pictures: HashMap::new(),
            spare: Vec::new(),
            current: None,
            shared: self.vehicle_textures.clone(),
            held: Vec::new(),
            wants_upgrade: self.freetex_upgrades.clone(),
            reading: None,
            may_wait: false,
        }
    }
}
