//! "Character models: High quality": the people drawn with the Microsoft Rocketbox avatars
//! (`omsi_platform::avatars`) in place of the content's own, on this computer only. The
//! simulation keeps its people as they are - where they go, sit and pay, what a LAN session
//! shares -; only the view gives each person an avatar of the same kind (a woman, a man, a
//! child), the same one every time for the same person, and poses it with the avatar's own
//! rig. Avatars have living faces (`omsi_sim::human::face`): within a few metres of the eye
//! their blend shapes are posed every frame, and the lips move with what the person says.

use glam::Vec3;
use omsi_sim::human::avatar::AvatarInfo;
use omsi_sim::human::clips::{Kind, Mix, Motion};
use omsi_sim::human::{HumanType, Manner};
use omsi_sim::people::own_figures::OwnFigures;
use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

/// "Character models: Mixed" (#3510): every other person stays the content's own.
static MIXED: AtomicBool = AtomicBool::new(false);

fn stays_original(id: u32, mixed: bool) -> bool {
    mixed && (id as u64).wrapping_mul(0xD6E8_FEB8_6659_FD93) >> 63 == 0
}

/// Beyond this distance (m) a face is not posed (nobody sees a blink there).
pub(super) const FACE_DISTANCE: f64 = 14.0;

/// A phone has no memory for the whole pack: these people only, without living faces and
/// with small pictures.
const LIGHT: bool = cfg!(target_os = "android");
const LIGHT_PEOPLE: [&str; 12] = [
    "Female_Adult_02",
    "Female_Adult_08",
    "Female_Adult_11",
    "Female_Adult_13",
    "Female_Adult_15",
    "Male_Adult_03",
    "Male_Adult_04",
    "Male_Adult_08",
    "Male_Adult_12",
    "Male_Adult_16",
    "Female_Child_01",
    "Male_Child_01",
];
const LIGHT_PICTURE: u32 = 512;

/// Whether this game session draws the avatars (read once per session, as the animation
/// choice: `OMSI_CHARACTER_MODELS` or the setting).
pub(super) fn enabled() -> bool {
    let mode = omsi_cfg::flags::OMSI_CHARACTER_MODELS
        .live_var()
        .unwrap_or_else(|_| crate::settings::Settings::load().character_models);
    let mixed = mode.eq_ignore_ascii_case("mixed");
    MIXED.store(mixed, Ordering::Relaxed);
    let on = mixed
        || mode.eq_ignore_ascii_case("improved")
        || mode.eq_ignore_ascii_case("high")
        || mode == "1";
    if on {
        // (loaded in the background; until then the people are the content's own)
        start_loading();
    }
    on
}

/// The avatars by kind: adult women, adult men, girls, boys.
pub(super) struct Pool {
    kinds: [Vec<Arc<HumanType>>; 4],
    motions: [[Vec<Motion>; 3]; 2],
}

enum State {
    Idle,
    Loading,
    Ready(Arc<Pool>),
    /// No pack yet (being downloaded) or none could be loaded.
    Missing,
}

static STATE: Mutex<State> = Mutex::new(State::Idle);

fn start_loading() {
    {
        let mut s = STATE.lock();
        match *s {
            State::Idle => *s = State::Loading,
            // (a pack downloaded since the last session is taken now)
            State::Missing if omsi_platform::avatars::find_dir().is_some() => *s = State::Loading,
            _ => return,
        }
    }
    let Some(dir) = omsi_platform::avatars::find_dir() else {
        log::info!(
            "avatars: the passenger avatars are not here yet; downloading them (the people stay the content's own until they are)"
        );
        omsi_platform::avatars::fetch_if_missing();
        *STATE.lock() = State::Missing;
        return;
    };
    std::thread::Builder::new()
        .name("avatars load".into())
        .spawn(move || {
            let started = std::time::Instant::now();
            let mut list = omsi_platform::avatars::load(&dir);
            if LIGHT {
                list.retain(|a| LIGHT_PEOPLE.contains(&a.id.as_str()));
            }
            let loaded: Vec<(AvatarInfo, Arc<HumanType>)> = {
                use rayon::prelude::*;
                list.par_iter()
                    .filter_map(|a| {
                        let info = AvatarInfo { id: a.id.clone(), female: a.female, child: a.child };
                        match HumanType::load_avatar(&a.file, &info) {
                            Ok(mut t) => {
                                if LIGHT {
                                    without_face(&mut t);
                                }
                                Some((info, Arc::new(t)))
                            }
                            Err(e) => {
                                log::warn!("avatar {}: {e:#}", a.id);
                                None
                            }
                        }
                    })
                    .collect()
            };
            let n = loaded.len();
            let mut kinds: [Vec<Arc<HumanType>>; 4] = Default::default();
            for (info, t) in loaded {
                let k = &mut kinds[kind_index(info.female, info.child)];
                k.extend(std::iter::repeat_n(t, weight(&info.id)));
            }
            let motions = load_motions(&dir);
            log::info!(
                "avatars: {n} loaded from {} in {:.1} s (draw slots: {} women, {} men, {} girls, {} boys)",
                dir.display(),
                started.elapsed().as_secs_f32(),
                kinds[0].len(),
                kinds[1].len(),
                kinds[2].len(),
                kinds[3].len()
            );
            *STATE.lock() = if n == 0 { State::Missing } else { State::Ready(Arc::new(Pool { kinds, motions })) };
            omsi_platform::avatars::fetch_if_missing();
        })
        .ok();
}

/// Its blend shapes and, with them, its normal maps are left out.
fn without_face(t: &mut HumanType) {
    t.face = None;
    for m in &mut t.meshes {
        m.morphs = Vec::new();
    }
}

fn load_motions(dir: &std::path::Path) -> [[Vec<Motion>; 3]; 2] {
    use rayon::prelude::*;
    let started = std::time::Instant::now();
    let loaded: Vec<Motion> = omsi_platform::avatars::clips(dir)
        .par_iter()
        .filter_map(|c| {
            let kind = match c.kind.as_str() {
                "walk" => Kind::Walk,
                "stand" => Kind::Stand,
                "sit" => Kind::Sit,
                _ => return None,
            };
            match omsi_o3d::fbx::load_clip(&c.file) {
                Ok(clip) => Motion::from_clip(&clip, kind, c.female),
                Err(e) => {
                    log::warn!("avatar clip {}: {e:#}", c.file.display());
                    None
                }
            }
        })
        .collect();
    let mut out: [[Vec<Motion>; 3]; 2] = Default::default();
    for m in loaded {
        out[m.female as usize][m.kind as usize].push(m);
    }
    log::info!(
        "avatars: {} motion clips in {:.1} s",
        out.iter().flatten().map(|v| v.len()).sum::<usize>(),
        started.elapsed().as_secs_f32()
    );
    out
}

pub(super) fn clip_pose(
    id: u32,
    ty: &HumanType,
    pose: &omsi_sim::human::Pose,
    seconds: f32,
    posed: &mut omsi_sim::human::Posed,
) {
    if ty.biped.is_none() {
        return;
    }
    let Some(pool) = ready() else { return };
    let set = &pool.motions[ty.manner().female as usize];
    if set.iter().any(|v| v.is_empty()) {
        return;
    }
    let h = |salt: u64| ((id as u64 ^ salt).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as usize;
    let pick = |k: Kind| &set[k as usize][h(k as u64 + 1) % set[k as usize].len()];
    let mix = Mix {
        walk: pick(Kind::Walk),
        stand: pick(Kind::Stand),
        sit: pick(Kind::Sit),
    };
    let seconds = seconds + (h(7) % 600) as f32;
    omsi_sim::human::clips::apply(ty, posed, &mix, pose.clip_blend(), seconds);
}

fn weight(id: &str) -> usize {
    match id {
        // (the last five and the party dress: only in the pack before, `avatars-2`)
        "Female_Adult_06" | "Female_Child_02" | "Female_Child_02_b" | "Female_Child_02_c"
        | "Female_Adult_10" | "Female_Adult_16" | "Male_Adult_15" | "Male_Adult_19"
        | "Male_Adult_21" => 1,
        _ if id.contains("_Adult_") || id.contains("_Child_") => 10,
        _ if id.starts_with("Business_") => 4,
        _ if id.starts_with("Female_Party_") => 2,
        _ => 1,
    }
}

fn kind_index(female: bool, child: bool) -> usize {
    match (child, female) {
        (false, true) => 0,
        (false, false) => 1,
        (true, true) => 2,
        (true, false) => 3,
    }
}

fn ready() -> Option<&'static Pool> {
    static READY: OnceLock<Arc<Pool>> = OnceLock::new();
    if let Some(p) = READY.get() {
        return Some(&**p);
    }
    let p = pool()?;
    Some(&**READY.get_or_init(|| p))
}

/// The avatars, once they are loaded.
pub(super) fn pool() -> Option<Arc<Pool>> {
    match &*STATE.lock() {
        State::Ready(p) => Some(p.clone()),
        _ => None,
    }
}

impl Pool {
    /// The avatar person `id` (of the content's type `ty`) is drawn with: one of the same
    /// kind, the same for the same person; none for those who stay as the map has them.
    pub(super) fn pick(
        &self,
        id: u32,
        ty: &Arc<HumanType>,
        own: &OwnFigures,
    ) -> Option<Arc<HumanType>> {
        // (a player's character is one already)
        if ty.biped.is_some() {
            return None;
        }
        // (Mixed: half of everybody, the map's own figures among them)
        let mixed = MIXED.load(Ordering::Relaxed);
        if stays_original(id, mixed) || (!mixed && own.keeps(id, ty)) {
            return None;
        }
        let Manner { female, child } = ty.manner();
        let list = [
            kind_index(female, child),
            kind_index(female, false),
            kind_index(!female, child),
        ]
        .into_iter()
        .map(|k| &self.kinds[k])
        .find(|l| !l.is_empty())?;
        // (a hash of the id: neighbours in the id order are not neighbours in the list)
        let h = (id as u64 ^ 0x5bd1_e995).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
        Some(list[(h as usize) % list.len()].clone())
    }
}

/// What people are saying: by person id, when the line began and its loudness every
/// 20 ms (0 … 1).
static TALK: OnceLock<Mutex<hashbrown::HashMap<u32, (std::time::Instant, Arc<Vec<f32>>)>>> =
    OnceLock::new();

/// Person `speaker` starts saying `clip`: their lips follow its loudness.
pub(crate) fn speak(speaker: u32, clip: &omsi_audio::mixer::Clip) {
    let ch = clip.channels.max(1) as usize;
    let step = (clip.sample_rate as usize / 50).max(1) * ch;
    let mut env: Vec<f32> = clip
        .samples
        .chunks(step)
        .map(|c| {
            let s: f64 = c.iter().map(|v| (*v as f64 / 32768.0).powi(2)).sum();
            (s / c.len().max(1) as f64).sqrt() as f32
        })
        .collect();
    let peak = env.iter().copied().fold(0.0f32, f32::max).max(1e-4);
    for v in &mut env {
        *v = (*v / peak).sqrt();
    }
    TALK.get_or_init(Default::default)
        .lock()
        .insert(speaker, (std::time::Instant::now(), Arc::new(env)));
}

/// A voice can finish outside the camera; lip-sync lookups must not be
/// responsible for freeing the waveform forever.
fn voice_expired(start: std::time::Instant, frames: usize, now: std::time::Instant) -> bool {
    now.saturating_duration_since(start).as_secs_f64() * 50.0 >= frames as f64
}

/// Run infrequently from the people view, even when nobody has a visible face.
/// Prevents old voice envelopes accumulating as passengers despawn or walk away.
pub(super) fn trim_finished_speech() {
    let Some(talk) = TALK.get() else { return };
    let now = std::time::Instant::now();
    talk.lock()
        .retain(|_, (start, env)| !voice_expired(*start, env.len(), now));
}

/// How loud person `id` speaks now, if they do.
pub(super) fn talking(id: u32) -> Option<f32> {
    let talk = TALK.get()?;
    let mut t = talk.lock();
    let (start, env) = t.get(&id)?;
    let k = (start.elapsed().as_secs_f32() * 50.0) as usize;
    match env.get(k) {
        Some(v) => Some(*v),
        None => {
            t.remove(&id);
            None
        }
    }
}

/// The hour of the day (for the yawns late in the evening), as the clock last said.
static HOUR: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(12 << 16);

pub(crate) fn set_hour(h: f32) {
    HOUR.store(
        (h.clamp(0.0, 24.0) * 65536.0) as u32,
        std::sync::atomic::Ordering::Relaxed,
    );
}

pub(super) fn hour() -> f32 {
    HOUR.load(std::sync::atomic::Ordering::Relaxed) as f32 / 65536.0
}

/// A person's face as drawn: its state, and the rest pose its expression made.
pub(crate) struct FaceView {
    pub(super) face: omsi_sim::human::face::Face,
    pub(super) rest: (Vec<Vec3>, Vec<Vec3>),
    /// The face was posed last frame (a face posed back to rest once more when it leaves).
    pub(super) live: bool,
}

impl FaceView {
    pub(super) fn new(seed: u32) -> FaceView {
        FaceView {
            face: omsi_sim::human::face::Face::new(seed as u64),
            rest: (Vec::new(), Vec::new()),
            live: false,
        }
    }
}

/// The file a body material's texture is read from: the clothing variant's own folder
/// first, else the type's folders (as `PeopleView::make_meshes` looks it up).
pub(super) fn material_texture(
    ty: &HumanType,
    dirs: &[std::path::PathBuf],
    texture: &str,
    variant: usize,
) -> Option<std::path::PathBuf> {
    let (name, first) = ty.variant_texture(texture, variant);
    let mut look: Vec<&std::path::Path> = first.into_iter().collect();
    look.extend(dirs.iter().map(|p| p.as_path()));
    omsi_texture::find_texture(name, &look).or_else(|| omsi_texture::find_texture(texture, &look))
}

/// The file of each material of each of a figure's meshes.
type FigureFiles = Vec<Vec<Option<std::path::PathBuf>>>;

fn figure_files(ty: &HumanType, root: &std::path::Path, variant: usize) -> FigureFiles {
    let dirs = ty.texture_dirs(root);
    let of = |m: &omsi_o3d::Material| material_texture(ty, &dirs, &m.texture, variant);
    ty.meshes
        .iter()
        .map(|hm| hm.materials.iter().map(of).collect())
        .collect()
}

/// A texture of an avatar read ahead on a worker: the picture for the GPU and the PBR maps
/// beside it.
pub(super) type Prepared = (
    Option<Arc<omsi_texture::TextureData>>,
    Option<omsi_texture::pbr::PbrImages>,
);

type FigurePictures = ((usize, usize), Vec<(std::path::PathBuf, Prepared)>);

/// The avatars whose textures are read on the workers before anybody is drawn with them.
/// Read on the frame, an avatar that came into view for the first time cost 25-70 ms
/// (colour, normal and opacity pictures of up to 2048 pixels decoded), and walking or
/// driving past new people was a string of such frames (#2463). Until its pictures are
/// there, a person is drawn as the content's own human and changes into the avatar then.
#[derive(Default)]
pub(crate) struct Warm {
    /// Figures (by `Arc` address and clothes) whose pictures are read.
    ready: hashbrown::HashSet<(usize, usize)>,
    /// Figures being read, kept alive so that no other takes their address.
    reading: hashbrown::HashMap<(usize, usize), Arc<HumanType>>,
    /// What the workers finished: the figure and its pictures by file.
    done: Arc<Mutex<Vec<FigurePictures>>>,
    /// Where the pictures of the figures lie, and what the workers found last.
    pub(super) files: hashbrown::HashMap<(usize, usize), FigureFiles>,
    found: Arc<Mutex<Vec<((usize, usize), FigureFiles)>>>,
    /// Pictures read and not uploaded yet, by file.
    pub(super) prepared: hashbrown::HashMap<std::path::PathBuf, Prepared>,
    /// The map's own figures being read ahead (see `Warm::map_figures`).
    figures: Option<FigureRead>,
}

/// How much the read-ahead of a map's figures decodes in all (bytes): it stops there, and
/// the figures left are decoded on the frame of their first person, as before.
const FIGURES_AHEAD_BYTES: usize = 160 << 20;

/// The read-ahead of one map's figures: on a thread of its own, after nothing else (the
/// timetable fleet's read-ahead and the avatars keep the shared workers), one figure file
/// at a time.
struct FigureRead {
    /// The figures' files, the list it was started for.
    figures: Vec<std::path::PathBuf>,
    /// Set when the map changes: the thread stops before its next picture.
    stop: Arc<std::sync::atomic::AtomicBool>,
    /// The pictures it finished, not yet taken in.
    out: Arc<Mutex<Vec<(std::path::PathBuf, Prepared)>>>,
    /// The bytes decoded so far by its threads together (see `FIGURES_AHEAD_BYTES`).
    decoded: Arc<std::sync::atomic::AtomicUsize>,
    /// The pictures it put into `Warm::prepared` (taken out again if the map changes before
    /// anybody is drawn with them).
    given: Vec<std::path::PathBuf>,
}

impl Drop for FigureRead {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Warm {
    /// Whether avatar `a`'s pictures are read; starts reading them on a worker if not.
    pub(super) fn ready(
        &mut self,
        a: &Arc<HumanType>,
        root: &std::path::Path,
        pbr_on: bool,
    ) -> bool {
        self.take_done();
        let key = (Arc::as_ptr(a) as usize, 0);
        if self.ready.contains(&key) {
            return true;
        }
        if self.reading.insert(key, a.clone()).is_none() {
            let (a, root, done) = (a.clone(), root.to_path_buf(), self.done.clone());
            omsi_scene::threads::background_pool().spawn(move || {
                let dirs = a.texture_dirs(&root);
                let mut seen = hashbrown::HashSet::new();
                let mut list = Vec::new();
                for m in a.meshes.iter().flat_map(|hm| hm.materials.iter()) {
                    let Some(path) = material_texture(&a, &dirs, &m.texture, 0) else {
                        continue;
                    };
                    if !seen.insert(path.clone()) {
                        continue;
                    }
                    let data = omsi_texture::gpu::load_gpu(&path)
                        .ok()
                        .map(|(t, _)| Arc::new(if LIGHT { t.at_most(LIGHT_PICTURE) } else { t }));
                    let pbr = if a.face.is_some() && pbr_on {
                        omsi_texture::pbr::load_set(&omsi_texture::pbr::find(&path))
                    } else {
                        None
                    };
                    list.push((path, (data, pbr)));
                }
                done.lock().push((key, list));
            });
        }
        false
    }

    pub(super) fn take_done(&mut self) {
        for (key, files) in self.found.lock().drain(..) {
            self.reading.remove(&key);
            self.files.insert(key, files);
        }
        for (key, list) in self.done.lock().drain(..) {
            self.reading.remove(&key);
            self.ready.insert(key);
            self.prepared.extend(list);
        }
    }

    pub(super) fn is_read(&self, key: (usize, usize)) -> bool {
        self.ready.contains(&key)
    }

    pub(super) fn is_reading(&self, key: (usize, usize)) -> bool {
        self.reading.contains_key(&key)
    }

    /// Look on a worker for the files of figure `ty` (`key`: its address and clothes).
    pub(super) fn look_up(
        &mut self,
        key: (usize, usize),
        ty: &Arc<HumanType>,
        root: &std::path::Path,
    ) {
        self.reading.insert(key, ty.clone());
        let (ty, root, found) = (ty.clone(), root.to_path_buf(), self.found.clone());
        crate::view_sync::reading_pool().spawn(move || {
            let files = omsi_cfg::panic_guard::catch(|| figure_files(&ty, &root, key.1));
            found.lock().push((key, files.unwrap_or_default()));
        });
    }

    /// Read the pictures `paths` of figure `ty` (`key`: its address and clothes) on a worker.
    pub(super) fn read(
        &mut self,
        key: (usize, usize),
        ty: Arc<HumanType>,
        paths: Vec<std::path::PathBuf>,
    ) {
        self.reading.insert(key, ty);
        let done = self.done.clone();
        crate::view_sync::reading_pool().spawn(move || {
            let list = paths
                .into_iter()
                .map(|path| {
                    let data =
                        omsi_cfg::panic_guard::catch(|| omsi_texture::gpu::load_gpu(&path).ok());
                    (path, (data.flatten().map(|(t, _)| Arc::new(t)), None))
                })
                .collect();
            done.lock().push((key, list));
        });
    }

    /// Let go of the pictures read ahead that somebody drawn meanwhile brought onto the card.
    pub(super) fn drop_uploaded(
        &self,
        on_card: &hashbrown::HashMap<std::path::PathBuf, Option<omsi_render::TextureId>>,
    ) {
        if let Some(f) = &self.figures {
            f.out.lock().retain(|(path, _)| !on_card.contains_key(path));
        }
    }

    /// Have the pictures of the map's own figures (their default clothes first) decoded ahead,
    /// up to `FIGURES_AHEAD_BYTES`: the first person of a figure otherwise read and decoded
    /// them on the frame - a busy stop with a big pack of figures stalled for up to half a
    /// second at a time. The person is drawn at once all the same; whatever is not there yet
    /// is read on the frame as before. A new list of figures (another map) stops the read of
    /// the old one and drops what it read that nobody used.
    pub(super) fn map_figures(&mut self, types: &[Arc<HumanType>], root: &std::path::Path) {
        // (the same figures, or the same with more at the end - the player's own figure joins
        // the list later: the read goes on, and the new ones get a thread of their own)
        let grown = |f: &FigureRead| {
            f.figures.len() <= types.len()
                && f.figures.iter().zip(types).all(|(p, t)| *p == t.def.path)
        };
        if self.figures.as_ref().is_some_and(|f| !grown(f)) {
            if let Some(old) = self.figures.take() {
                for p in &old.given {
                    self.prepared.remove(p);
                }
            }
        }
        let f = match self.figures.as_mut() {
            Some(f) => f,
            None if types.is_empty() => return,
            None => self.figures.insert(FigureRead {
                figures: Vec::new(),
                stop: Arc::default(),
                out: Arc::default(),
                decoded: Arc::default(),
                given: Vec::new(),
            }),
        };
        if f.figures.len() < types.len() {
            let fresh = &types[f.figures.len()..];
            f.figures.extend(fresh.iter().map(|t| t.def.path.clone()));
            read_figures_ahead(fresh, root, f);
        }
        let Some(f) = self.figures.as_mut() else {
            return;
        };
        for (path, pictures) in f.out.lock().drain(..) {
            if let hashbrown::hash_map::Entry::Vacant(entry) = self.prepared.entry(path.clone()) {
                f.given.push(path);
                entry.insert(pictures);
            }
        }
    }
}

/// Multiple read-ahead workers may be active while the figures list is growing.
/// Reserve atomically, without exceeding the configured decoded-image budget.
fn reserve_figure_bytes(decoded: &std::sync::atomic::AtomicUsize, bytes: usize) -> bool {
    use std::sync::atomic::Ordering;
    decoded
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |used| {
            used.checked_add(bytes)
                .filter(|&next| next <= FIGURES_AHEAD_BYTES)
        })
        .is_ok()
}

/// (clothes, figure) of figures with that many other clothes each: everybody's default ones
/// (0) before anybody's others.
fn clothes_in_turn(others: &[usize]) -> Vec<(usize, usize)> {
    let most = others.iter().copied().max().unwrap_or(0);
    (0..=most)
        .flat_map(|v| (0..others.len()).map(move |i| (v, i)))
        .filter(|&(v, i)| v <= others[i])
        .collect()
}

/// Read `types`' pictures on a thread of their own, into `read`'s output and budget
/// (see `FigureRead`).
fn read_figures_ahead(types: &[Arc<HumanType>], root: &std::path::Path, read: &FigureRead) {
    use std::sync::atomic::Ordering;
    let (list, root) = (types.to_vec(), root.to_path_buf());
    let (halt, sink, decoded) = (read.stop.clone(), read.out.clone(), read.decoded.clone());
    let spawned = std::thread::Builder::new()
        .name("figure pictures".into())
        .spawn(move || {
            let mut seen = hashbrown::HashSet::new();
            let others: Vec<usize> = list.iter().map(|t| t.variants.len()).collect();
            for (variant, i) in clothes_in_turn(&others) {
                let t = &list[i];
                if t.is_weather_variant(variant) {
                    continue;
                }
                let dirs = t.texture_dirs(&root);
                for m in t.meshes.iter().flat_map(|hm| hm.materials.iter()) {
                    if halt.load(Ordering::Relaxed)
                        || decoded.load(Ordering::Relaxed) >= FIGURES_AHEAD_BYTES
                    {
                        return;
                    }
                    let Some(path) = material_texture(t, &dirs, &m.texture, variant) else {
                        continue;
                    };
                    if !seen.insert(path.clone()) {
                        continue;
                    }
                    let Ok((data, _)) = omsi_texture::gpu::load_gpu(&path) else {
                        continue;
                    };
                    let bytes = data.levels.iter().map(Vec::len).sum::<usize>();
                    if !reserve_figure_bytes(&decoded, bytes) {
                        return;
                    }
                    sink.lock().push((path, (Some(Arc::new(data)), None)));
                }
            }
        });
    if let Err(e) = spawned {
        log::warn!("people: no thread to read the figures' pictures ahead: {e}");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mixed_keeps_about_half_the_people_as_they_are() {
        let kept = (0..1000)
            .filter(|id| super::stays_original(*id, true))
            .count();
        assert!((400..600).contains(&kept), "{kept}");
        assert!((0..100).all(|id| !super::stays_original(id, false)));
    }

    #[test]
    fn a_phone_has_everyday_people_of_every_kind() {
        let count = |start: &str| {
            let of_kind = super::LIGHT_PEOPLE
                .iter()
                .filter(|id| id.starts_with(start));
            of_kind.filter(|id| super::weight(id) == 10).count()
        };
        let kinds = [
            "Female_Adult_",
            "Male_Adult_",
            "Female_Child_",
            "Male_Child_",
        ];
        assert_eq!(kinds.map(count), [5, 5, 1, 1]);
    }

    #[test]
    fn everyday_avatars_outweigh_uniforms() {
        assert_eq!(super::weight("Female_Adult_01"), 10);
        assert_eq!(super::weight("Male_Child_01"), 10);
        assert_eq!(super::weight("Female_Child_02"), 1);
        assert_eq!(super::weight("Female_Child_02_b"), 1);
        assert_eq!(super::weight("Male_Child_01_c"), 10);
        assert_eq!(super::weight("Male_Adult_19"), 1);
        assert_eq!(super::weight("Pilot_Male_01"), 1);
        assert_eq!(super::weight("Construction_Male_03"), 1);
        assert_eq!(super::weight("Business_Female_02"), 4);
    }
}

#[cfg(test)]
mod speech_cache_tests {
    use super::voice_expired;
    use std::time::{Duration, Instant};

    #[test]
    fn finished_voice_expires_without_another_visible_face_lookup() {
        let start = Instant::now();
        assert!(!voice_expired(
            start,
            50,
            start + Duration::from_millis(999)
        ));
        assert!(voice_expired(start, 50, start + Duration::from_secs(1)));
        assert!(voice_expired(start, 0, start));
    }
}

#[cfg(test)]
mod figure_budget_tests {
    use super::{FIGURES_AHEAD_BYTES, clothes_in_turn, reserve_figure_bytes};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn every_figures_default_clothes_are_read_before_other_ones() {
        assert_eq!(
            clothes_in_turn(&[2, 0, 1]),
            [(0, 0), (0, 1), (0, 2), (1, 0), (1, 2), (2, 0)]
        );
        assert!(clothes_in_turn(&[]).is_empty());
    }

    #[test]
    fn figure_read_ahead_never_exceeds_its_budget() {
        let used = AtomicUsize::new(FIGURES_AHEAD_BYTES - 32);
        assert!(!reserve_figure_bytes(&used, 33));
        assert!(reserve_figure_bytes(&used, 32));
        assert_eq!(used.load(Ordering::Relaxed), FIGURES_AHEAD_BYTES);
        assert!(!reserve_figure_bytes(&used, 1));
    }
}
