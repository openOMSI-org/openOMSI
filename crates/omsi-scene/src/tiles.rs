//! Tile streaming: [`Streamer`] loads the tiles around the camera and the player's bus on a
//! worker thread, uploads what they produced a little each frame and unloads the far ones.
//! The map-wide index and the placement of the attached objects are
//! `omsi_world::map_index`.

use glam::DVec3;
use omsi_map::tile_size;
use std::path::PathBuf;

/// A finished batch from the worker: the prepared tiles, their statistics and how long the
/// preparation took.
/// A finished batch: the tiles asked for, what was made of them (a tile that could not be
/// made is missing), statistics and seconds.
type Batch = (Vec<(i32, i32)>, Vec<crate::Prepared>, crate::LoadStats, f64);

/// The threads tiles are prepared on while the game runs: a pool of their own, a third of
/// the cores, so that the frame's parallel work (culling, the AI scripts) never waits for a
/// tile to finish on the shared pool - and at a lower priority, so that they do not take
/// the cores those workers need either (see `threads`).
pub fn loader_pool() -> &'static rayon::ThreadPool {
    static POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();
    POOL.get_or_init(|| {
        let n = (std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            / 3)
        .max(2);
        rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .thread_name(|i| format!("tile loader {i}"))
            .start_handler(|_| crate::threads::lower_thread_priority())
            .build()
            .expect("tile loader pool")
    })
}

/// The hard ceiling of the view distance (m), wherever it came from: settings file,
/// command line or launcher.
pub const MAX_VIEW_DISTANCE: f64 = 2500.0;

/// The view distance (m) nobody has set: 49 tiles.
pub const DEFAULT_VIEW_DISTANCE: f64 = 1200.0;

/// Neighbouring tiles kept around a centre for a view distance, OMSI 2's way: a square
/// of `2n+1` tiles a side. 1, 2 or 3 neighbours are 9, 25 or 49 tiles of 300x300 m; 1500,
/// 2000 and 2500 m are 81, 169 and 225, no more than the circle of that size they were.
pub fn neighbours_for_distance(distance: f64) -> u8 {
    if distance <= 450.0 {
        1
    } else if distance <= 900.0 {
        2
    } else {
        ((distance.min(MAX_VIEW_DISTANCE) / 300.0).round() as u8 - 1).max(3)
    }
}

/// The rings the loading screen waits for when nobody chose more.
const START_NEIGHBOURS: u8 = 2;

/// The neighbouring tiles the loading screen waits for when `tiles` are asked for (0 = not set).
pub fn start_neighbours(tiles: u32) -> u8 {
    let rings = (tiles.isqrt().saturating_sub(1) / 2) as u8;
    rings.clamp(START_NEIGHBOURS, neighbours_for_distance(MAX_VIEW_DISTANCE))
}

/// The most tiles kept at once, however many centres there are: the 49 of the farthest view,
/// and the row and column more that a camera standing in the next tile adds. The count was
/// a centre's alone, so a free camera far from the bus doubled it and a LAN host kept 49 tiles
/// for every player. Only the nine around each centre, the ground under it, go over this.
pub const MOST_TILES: usize = 64;

/// [`MOST_TILES`], and as much room for the squares of a farther view.
pub fn most_tiles(level: u8) -> usize {
    MOST_TILES.max((2 * level as usize + 2).pow(2))
}

/// The most tiles that stay with those left behind: what one centre can leave within the margin
/// (81 at 1200 m), so that only several centres have to give some of them up.
pub fn most_kept(level: u8) -> usize {
    most_tiles(level).max((2 * level as usize + 3).pow(2))
}

pub(crate) fn tile_of(c: &DVec3) -> (i32, i32) {
    let ts = tile_size();
    ((c.x / ts).floor() as i32, (c.y / ts).floor() as i32)
}

/// Is tile (tx, ty) within its number of `neighbours` of any centre, in every direction (the
/// square OMSI 2 loads, not a circle)?
pub fn in_neighbour_square(centers: &[(i32, i32)], tx: i32, ty: i32, neighbours: &[u8]) -> bool {
    centers
        .iter()
        .zip(neighbours)
        .any(|((cx, cy), n)| (tx - cx).abs() <= *n as i32 && (ty - cy).abs() <= *n as i32)
}

/// How far beyond its square (m) a loaded tile stays: without that a stop, a loop or a road along
/// a tile's border dropped a whole row and loaded it again at every crossing. Less of it where
/// the least was asked for.
fn margin(force_minimum: bool) -> f64 {
    tile_size() * if force_minimum { 0.5 } else { 1.5 }
}

/// Is tile (tx, ty) in the square of any centre, or no more than `margin` (m) beyond it?
fn still_near(centers: &[DVec3], tx: i32, ty: i32, neighbours: &[u8], margin: f64) -> bool {
    let ts = tile_size();
    let away = |at: f64, tile: i32| {
        let edge = tile as f64 * ts;
        (edge - at).max(at - (edge + ts))
    };
    centers.iter().zip(neighbours).any(|(c, n)| {
        let (cx, cy) = tile_of(c);
        let n = *n as i32;
        ((tx - cx).abs() <= n && (ty - cy).abs() <= n)
            || away(c.x, tx).max(away(c.y, ty)) <= n as f64 * ts + margin
    })
}

/// The `loaded` tiles that go: those farther than `margin` beyond every square, and of the ones
/// inside it the farthest, while there are more than `most` with those `coming`. None of a square
/// goes, so none that went is asked for again before a centre moves on.
fn leaving(
    centers: &[DVec3],
    neighbours: &[u8],
    loaded: &[(i32, i32)],
    coming: usize,
    margin: f64,
    most: usize,
) -> Vec<(i32, i32)> {
    let at: Vec<_> = centers.iter().map(tile_of).collect();
    let mut out: Vec<_> = loaded
        .iter()
        .filter(|k| !in_neighbour_square(&at, k.0, k.1, neighbours))
        .map(|k| {
            let near = still_near(centers, k.0, k.1, neighbours, margin);
            (near, Streamer::nearest(centers, k.0, k.1), *k)
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)).then(a.2.cmp(&b.2)));
    let beyond = out.iter().take_while(|t| !t.0).count();
    let over = (loaded.len() + coming).saturating_sub(most);
    out.truncate(beyond.max(over));
    out.into_iter().map(|t| t.2).collect()
}

/// How many tiles those squares are together.
fn square_tiles(centers: &[(i32, i32)], neighbours: &[u8]) -> usize {
    let mut all = hashbrown::HashSet::new();
    for ((cx, cy), n) in centers.iter().zip(neighbours) {
        let n = *n as i32;
        all.extend((cx - n..=cx + n).flat_map(|x| (cy - n..=cy + n).map(move |y| (x, y))));
    }
    all.len()
}

/// The neighbours each centre gets of `level`: all for the first, the camera, as the player chose
/// that; one for the others, then a ring more in turn while the tiles stay within [`most_tiles`].
/// The bus comes second, so the rest, which only need the ground for the traffic round them,
/// give way.
fn shared_neighbours(centers: &[(i32, i32)], level: u8) -> Vec<u8> {
    let mut given = vec![1; centers.len()];
    if let Some(first) = given.first_mut() {
        *first = level.max(1);
    }
    for n in 2..=level {
        for i in 1..centers.len() {
            // (centres in one tile are one: the second costs nothing)
            let before = square_tiles(centers, &given);
            let had = std::mem::replace(&mut given[i], n);
            let all = square_tiles(centers, &given);
            if had + 1 < n || (all > most_tiles(level) && all > before) {
                given[i] = had;
            }
        }
    }
    given
}

/// The frame rates under and over which the neighbour count changes. OMSI 2 has 15 and 20 for its
/// own; a game held to 30 fps is over both of ours, and one held lower is measured by its `limit`.
fn paces(limit: Option<f32>) -> (f32, f32) {
    let limit = limit.unwrap_or(f32::INFINITY);
    (20.0f32.min(limit * 0.7), 27.0f32.min(limit * 0.9))
}

/// Whether the card is too full for the tiles there are, and whether it has room for more, by its
/// `strain` (see [`crate::card_strain`]). The textures fill a card up to the reserve on purpose,
/// and give way over it: a ring goes only when that was not enough.
fn card_paces(strain: Option<f32>) -> (bool, bool) {
    (
        strain.is_some_and(|s| s > 0.5),
        strain.is_none_or(|s| s < 0.3),
    )
}

/// The shortest and the longest wait (s) before a level given up comes back.
const WAIT: (f32, f32) = (30.0, 480.0);

/// One step of the dynamic neighbour count, with hysteresis: pressure (low frame rate
/// or a nearly full card) sustained drops a level, relief sustained raises one after `wait` (s),
/// and a level never changes twice inside the cooldown. Returns the new level.
pub fn adapt_neighbours(
    level: u8,
    max_level: u8,
    pressure_for: f32,
    relief_for: f32,
    since_change: f32,
    wait: f32,
) -> u8 {
    if pressure_for >= 5.0 && since_change >= 15.0 && level > 1 {
        level - 1
    } else if relief_for >= 20.0 && since_change >= wait && level < max_level {
        level + 1
    } else {
        level
    }
}

/// Candidates whose tile rectangles may touch `radius` around a center. The exact
/// square check follows in `missing`.
fn tile_candidates(
    lookup: &hashbrown::HashMap<(i32, i32), Vec<usize>>,
    tile_count: usize,
    centers: &[DVec3],
    radius: f64,
) -> Vec<usize> {
    let ts = tile_size();
    let mut candidates: Vec<usize> = Vec::new();
    for c in centers {
        let min_x = ((c.x - radius) / ts).floor() as i32 - 1;
        let max_x = ((c.x + radius) / ts).floor() as i32;
        let min_y = ((c.y - radius) / ts).floor() as i32 - 1;
        let max_y = ((c.y + radius) / ts).floor() as i32;
        let cells = (max_x as i64 - min_x as i64 + 1) * (max_y as i64 - min_y as i64 + 1);
        if cells > tile_count as i64 * 2 {
            candidates.extend(0..tile_count);
            break;
        }
        for x in min_x..=max_x {
            for y in min_y..=max_y {
                if let Some(indices) = lookup.get(&(x, y)) {
                    candidates.extend_from_slice(indices);
                }
            }
        }
    }
    candidates.sort_unstable();
    candidates.dedup();
    candidates
}

fn initial_stall_due(
    stalled_for: std::time::Duration,
    since_last_stall: Option<std::time::Duration>,
) -> bool {
    stalled_for >= std::time::Duration::from_secs(15)
        && match since_last_stall {
            Some(age) => age >= std::time::Duration::from_secs(30),
            None => true,
        }
}

/// Loads the tiles around a few points as they move (the camera, and the player's bus,
/// which must not lose the ground under it when the free camera flies off), like OMSI's
/// tile streaming: the neighbouring tiles of any of them are read, tessellated and
/// placed on a worker thread (a few at a time, nearest first), put on the GPU a little each
/// frame, and the tiles a margin beyond them are taken away again, so the
/// memory a map needs is bounded by the view distance and not by the size of the map.
pub struct Streamer {
    world: std::sync::Arc<crate::World>,
    tiles: Vec<(i32, i32, PathBuf)>,
    /// Indices into `tiles`, including duplicate coordinates, in map-file order.
    tile_lookup: hashbrown::HashMap<(i32, i32), Vec<usize>>,
    /// Neighbouring tiles kept now (1..=7, see `neighbours_for_distance`), the most the
    /// view distance allows, and whether the minimum (1, nine tiles) is forced.
    neighbours: u8,
    max_neighbours: u8,
    force_minimum: bool,
    /// The centres' tiles, the neighbours each gets (see `shared_neighbours`) and the level
    /// they were worked out for.
    around: (Vec<(i32, i32)>, Vec<u8>, u8),
    /// How long the next level waits to come back (s): longer each time one had to go again.
    wait: f32,
    came_back: bool,
    /// A level went just now: what lies beyond goes at once, without the margin.
    trim: bool,
    pressure_since: Option<std::time::Instant>,
    relief_since: Option<std::time::Instant>,
    level_changed: std::time::Instant,
    last_frame: Option<std::time::Instant>,
    frame_ema: f32,
    tx: std::sync::mpsc::Sender<Batch>,
    rx: std::sync::mpsc::Receiver<Batch>,
    inflight: bool,
    queue: std::collections::VecDeque<crate::PendingUpload>,
    /// Tiles in flight or waiting for upload.
    requested: hashbrown::HashSet<(i32, i32)>,
    /// Tiles that could not be made (a damaged file): not asked for again.
    failed: hashbrown::HashSet<(i32, i32)>,
    /// The first area around the start: (tiles, of which uploaded).
    initial: Option<(hashbrown::HashSet<(i32, i32)>, usize)>,
    pub stats: crate::LoadStats,
    pub loaded_total: usize,
    pub unloaded_total: usize,
    /// Seconds the worker spent preparing, and the longest upload work of one frame.
    pub prepare_secs: f64,
    pub worst_upload_ms: f64,
    /// The longest frame share of streaming after the first area (upload, unload and the
    /// lists), in ms, and how often it took more than 16 ms.
    pub worst_frame_ms: f64,
    pub slow_frames: usize,
    /// OMSI_PROFILE: seconds from first missing a tile to having it in the world, for each that
    /// came after the first area.
    pub tile_seconds: Vec<f32>,
    missing_since: hashbrown::HashMap<(i32, i32), std::time::Instant>,
    started: std::time::Instant,
    last_summary: std::time::Instant,
    /// First-area diagnostics are deliberately tiny: one progress line per tile and a
    /// rate-limited stall line. They exist only while the loading screen is up.
    initial_last_done: usize,
    initial_last_progress: std::time::Instant,
    initial_last_stall_log: Option<std::time::Instant>,
    /// The worker batch currently being prepared, for a useful stall message.
    inflight_batch: Option<(Vec<(i32, i32)>, std::time::Instant)>,
    /// One initial tile may take several frames to upload/place; time it across those frames.
    initial_upload: Option<((i32, i32), std::time::Instant)>,
    /// Tiles loaded and unloaded when the heap's free pages were last given back, and when.
    relieved_at: (usize, usize, std::time::Instant),
    /// Hands memory the allocator holds free back to the system after tiles were let
    /// go (the game's own, per platform: see `new`).
    relieve: fn(),
    /// Since when tiles came in whose stops, obstacles and lights are not in the world's
    /// lists yet (see `update`).
    lists_due: Option<std::time::Instant>,
    /// Loaded tiles to be read again (see `reload`).
    stale: hashbrown::HashSet<(i32, i32)>,
    /// When it last looked for tiles to load and to take away; `None`: look now.
    looked: Option<std::time::Instant>,
}

/// How long the lists of the world (`World::refresh_tile_lists`) may leave out tiles that
/// came in: they are made again for all the loaded tiles at once, 0.3 to 6 ms on
/// Berlin-Spandau, and while driving a tile came in every few frames.
const LISTS_AFTER_LOADS: std::time::Duration = std::time::Duration::from_millis(400);

/// How often the streamer looks for tiles to load or to take away while none comes or goes.
const LOOK_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

/// What a tile this close to the edge of the load radius (m) may take of one frame: it is
/// barely in view, and the bus needs seconds to come any nearer.
const EDGE: f64 = 150.0;
const EDGE_BUDGET: std::time::Duration = std::time::Duration::from_millis(2);

/// The share of a frame for a tile at `distance`, `waiting` tiles in the queue with it.
fn upload_budget(
    budget: std::time::Duration,
    distance: f64,
    load_radius: f64,
    waiting: usize,
) -> std::time::Duration {
    // (more than a batch waiting: they come in faster than they go up)
    if distance > load_radius - EDGE && waiting <= BATCH {
        budget.min(EDGE_BUDGET)
    } else {
        budget
    }
}

/// Since when each tile is missing. One that went out of range before it came is forgotten.
fn note_missing(
    since: &mut hashbrown::HashMap<(i32, i32), std::time::Instant>,
    missing: &[(i32, i32)],
    requested: &hashbrown::HashSet<(i32, i32)>,
    now: std::time::Instant,
) {
    since.retain(|k, _| requested.contains(k) || missing.contains(k));
    for k in missing {
        since.entry(*k).or_insert(now);
    }
}

/// Tiles the worker prepares at a time while the game runs.
const BATCH: usize = 3;

impl Streamer {
    /// Start streaming around `centers`: the neighbouring tiles of them form the first area, which is what the loading screen waits for.
    pub fn new(
        world: std::sync::Arc<crate::World>,
        centers: &[DVec3],
        load_radius: f64,
        force_minimum: bool,
        start: u8,
        relieve: fn(),
    ) -> Streamer {
        let load_radius = load_radius.min(MAX_VIEW_DISTANCE);
        let tiles = world.select_tiles(None, None);
        let mut tile_lookup: hashbrown::HashMap<(i32, i32), Vec<usize>> = hashbrown::HashMap::new();
        for (i, t) in tiles.iter().enumerate() {
            tile_lookup.entry((t.0, t.1)).or_default().push(i);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let mut s = Streamer {
            world,
            tiles,
            tile_lookup,
            neighbours: if force_minimum {
                1
            } else {
                neighbours_for_distance(load_radius)
            },
            max_neighbours: neighbours_for_distance(load_radius),
            force_minimum,
            around: Default::default(),
            wait: WAIT.0,
            came_back: false,
            trim: false,
            pressure_since: None,
            relief_since: None,
            level_changed: std::time::Instant::now(),
            last_frame: None,
            frame_ema: 0.0,
            tx,
            rx,
            inflight: false,
            queue: Default::default(),
            requested: Default::default(),
            failed: Default::default(),
            initial: None,
            stats: Default::default(),
            loaded_total: 0,
            unloaded_total: 0,
            prepare_secs: 0.0,
            worst_upload_ms: 0.0,
            worst_frame_ms: 0.0,
            slow_frames: 0,
            tile_seconds: Vec::new(),
            missing_since: Default::default(),
            started: std::time::Instant::now(),
            last_summary: std::time::Instant::now(),
            initial_last_done: 0,
            initial_last_progress: std::time::Instant::now(),
            initial_last_stall_log: None,
            inflight_batch: None,
            initial_upload: None,
            relieved_at: (0, 0, std::time::Instant::now()),
            relieve,
            lists_due: None,
            stale: Default::default(),
            looked: None,
        };
        s.look_around(centers);
        let first = s.first_area(start);
        log::info!(
            "tile streaming: {} tiles in the map, load radius {:.0} m around {} points ({} tiles now), first area {} tiles",
            s.tiles.len(),
            load_radius,
            centers.len(),
            s.tiles
                .iter()
                .filter(|t| in_neighbour_square(&s.around.0, t.0, t.1, &s.around.1))
                .count(),
            first.len()
        );
        s.initial = Some((first, 0));
        s
    }

    /// Distance from `p` to the nearest point of tile (tx, ty).
    pub fn distance(p: DVec3, tx: i32, ty: i32) -> f64 {
        let ts = tile_size();
        let (x0, y0) = (tx as f64 * ts, ty as f64 * ts);
        let dx = (x0 - p.x).max(0.0).max(p.x - (x0 + ts));
        let dy = (y0 - p.y).max(0.0).max(p.y - (y0 + ts));
        (dx * dx + dy * dy).sqrt()
    }

    /// Distance from the nearest of `centers` to tile (tx, ty).
    pub fn nearest(centers: &[DVec3], tx: i32, ty: i32) -> f64 {
        centers
            .iter()
            .map(|c| Self::distance(*c, tx, ty))
            .fold(f64::INFINITY, f64::min)
    }

    /// Read tiles `keys` again (a chrono scenario changed them, the season's textures
    /// changed), `None`: every loaded tile. The nearest go first, a batch at a time, and
    /// each stays in the picture until its new self stands: the whole map was gone for
    /// seconds when it began to snow.
    pub fn reload(&mut self, keys: Option<&[(i32, i32)]>) {
        let keys: Vec<(i32, i32)> = match keys {
            Some(k) => k.to_vec(),
            None => {
                self.world.forget_all_staged();
                self.world.forget_types();
                let mut all = self.world.loaded_tiles();
                all.extend(self.requested.iter().copied());
                all
            }
        };
        self.looked = None;
        for k in &keys {
            self.failed.remove(k);
            self.stale.insert(*k);
        }
        log::info!("tile streaming: {} tiles to be read again", keys.len());
    }

    /// The map's tiles round each centre, `rings` of them at most.
    fn first_area(&self, rings: u8) -> hashbrown::HashSet<(i32, i32)> {
        let near: Vec<u8> = self.around.1.iter().map(|n| (*n).min(rings)).collect();
        self.tiles
            .iter()
            .filter(|t| in_neighbour_square(&self.around.0, t.0, t.1, &near))
            .map(|t| (t.0, t.1))
            .collect()
    }

    /// Stop waiting for the chosen tiles once the card is nearly full: nothing makes room before the drive.
    pub fn shorten_start(&mut self, strain: Option<f32>) {
        let usual = match &self.initial {
            Some((set, _)) if card_paces(strain).0 => {
                let usual = self.first_area(START_NEIGHBOURS);
                (usual.len() < set.len()).then_some(usual)
            }
            _ => None,
        };
        let Some(usual) = usual else { return };
        let here: hashbrown::HashSet<_> = self.world.loaded_tiles().into_iter().collect();
        let done = usual
            .iter()
            .filter(|k| here.contains(*k) || self.failed.contains(*k))
            .count();
        log::info!(
            "tile streaming: the card is nearly full, the drive starts with {} tiles",
            usual.len()
        );
        self.initial = Some((usual, done));
    }

    /// (uploaded, total) of the first area while it is still loading.
    pub fn initial_progress(&self) -> Option<(usize, usize)> {
        self.initial
            .as_ref()
            .filter(|(set, done)| *done < set.len())
            .map(|(set, done)| (*done, set.len()))
    }

    fn missing(&self, centers: &[DVec3]) -> Vec<(f64, (i32, i32, PathBuf))> {
        let loaded: hashbrown::HashSet<(i32, i32)> =
            self.world.loaded_tiles().into_iter().collect();
        let in_range: Vec<&(i32, i32, PathBuf)> = tile_candidates(
            &self.tile_lookup,
            self.tiles.len(),
            centers,
            (self.neighbours as f64 + 1.0) * tile_size(),
        )
        .into_iter()
        .map(|i| &self.tiles[i])
        .filter(|t| in_neighbour_square(&self.around.0, t.0, t.1, &self.around.1))
        .collect();
        // (the area the parked cars of the options' cap are spread over)
        self.world.set_parked_area(in_range.len());
        let mut out: Vec<(f64, (i32, i32, PathBuf))> = in_range
            .into_iter()
            .filter(|t| {
                (!loaded.contains(&(t.0, t.1)) || self.stale.contains(&(t.0, t.1)))
                    && !self.requested.contains(&(t.0, t.1))
                    && !self.failed.contains(&(t.0, t.1))
            })
            .map(|t| (Self::nearest(centers, t.0, t.1), t.clone()))
            .collect();
        // (a hole in the map before a tile that is only to be read again)
        out.sort_by(|(a, s), (b, t)| {
            let again = |t: &(i32, i32, PathBuf)| loaded.contains(&(t.0, t.1));
            again(s).cmp(&again(t)).then(a.total_cmp(b))
        });
        out
    }

    /// OMSI_PROFILE: since when the tiles around `centers` are missing.
    fn profile_missing(&mut self, centers: &[DVec3]) {
        if self.initial.is_some() || !omsi_cfg::flags::OMSI_PROFILE.is_set() {
            return;
        }
        let missing: Vec<(i32, i32)> = self
            .missing(centers)
            .into_iter()
            .map(|(_, t)| (t.0, t.1))
            .collect();
        note_missing(
            &mut self.missing_since,
            &missing,
            &self.requested,
            std::time::Instant::now(),
        );
    }

    /// Work the neighbours out again when a centre went to another tile or the level changed.
    fn look_around(&mut self, centers: &[DVec3]) {
        let at = || centers.iter().map(tile_of);
        if self.around.2 != self.neighbours || !self.around.0.iter().copied().eq(at()) {
            let at: Vec<_> = at().collect();
            let given = shared_neighbours(&at, self.neighbours);
            self.around = (at, given, self.neighbours);
            self.looked = None;
        }
    }

    /// Where the square of tiles ends ahead (m); nine tiles have no edge that is far enough.
    fn edge(&self) -> f64 {
        self.neighbours.max(2) as f64 * tile_size()
    }

    /// Neighbouring tiles kept now (1..=7), see `neighbours_for_distance`.
    pub fn neighbours(&self) -> u8 {
        self.neighbours
    }

    /// No frame rate to judge by for a while (the window is hidden, the first area just came).
    pub fn pause_pressure(&mut self) {
        (self.last_frame, self.frame_ema) = (None, 0.0);
        (self.pressure_since, self.relief_since) = (None, None);
    }

    /// This frame's pressure, from the frame rate the streamer itself sees, the frame `limit`
    /// the player set and the `strain` on the card (see [`crate::card_strain`]). Sustained pressure
    /// drops the neighbour count a level (freeing whole tiles), sustained relief raises it back
    /// towards what the view distance allows; see `adapt_neighbours`.
    pub fn note_pressure(&mut self, strain: Option<f32>, limit: Option<f32>) {
        let now = std::time::Instant::now();
        if let Some(last) = self.last_frame {
            let dt = now.duration_since(last).as_secs_f32().clamp(0.001, 0.25);
            self.frame_ema = if self.frame_ema <= 0.0 {
                dt
            } else {
                self.frame_ema + (dt - self.frame_ema) * 0.05
            };
        }
        self.last_frame = Some(now);
        if self.force_minimum {
            self.neighbours = 1;
            return;
        }
        if self.frame_ema <= 0.0 {
            return;
        }
        let fps = 1.0 / self.frame_ema;
        let (low, back) = paces(limit);
        let (full, room) = card_paces(strain);
        let pressure = fps < low || full;
        let relief = fps > back && room;
        if pressure {
            self.pressure_since.get_or_insert(now);
            self.relief_since = None;
        } else if relief {
            self.relief_since.get_or_insert(now);
            self.pressure_since = None;
        } else {
            self.pressure_since = None;
            self.relief_since = None;
        }
        let since = |t: Option<std::time::Instant>| {
            t.map(|t| now.duration_since(t).as_secs_f32())
                .unwrap_or(0.0)
        };
        let level = adapt_neighbours(
            self.neighbours,
            self.max_neighbours,
            since(self.pressure_since),
            since(self.relief_since),
            now.duration_since(self.level_changed).as_secs_f32(),
            self.wait,
        );
        if level != self.neighbours {
            log::info!(
                "tile streaming: {} neighbouring tiles now ({} tiles a centre; {:.0} fps, the card's reserve {})",
                level,
                (2 * level as usize + 1).pow(2),
                fps,
                strain
                    .map(|s| format!("{:.0}% taken", s * 100.0))
                    .unwrap_or_else(|| "unknown".into())
            );
            if level < self.neighbours {
                self.trim = true;
                if self.came_back {
                    self.wait = (self.wait * 2.0).min(WAIT.1);
                }
            }
            self.came_back = level > self.neighbours;
            self.neighbours = level;
            self.level_changed = now;
            self.pressure_since = None;
            self.relief_since = None;
        }
    }

    /// Far tiles go (never the ones on their way in), the farthest first and only as many as fit
    /// in the `budget` (at least one a frame): a camera jump across a big map had 42 tiles taken
    /// away in one frame of 400 ms. It is a share of its own, so that a busy upload queue cannot
    /// hold the memory of the old area. Returns how many went, and whether object types did.
    fn drop_far(
        &mut self,
        renderer: &omsi_render::Renderer,
        scene: &mut omsi_render::Scene,
        centers: &[DVec3],
        budget: std::time::Duration,
        audio: Option<&omsi_audio::AudioEngine>,
    ) -> (usize, bool) {
        let deadline = std::time::Instant::now() + budget;
        let loaded = self.world.loaded_tiles();
        if !self.stale.is_empty() {
            let now_loaded: hashbrown::HashSet<(i32, i32)> = loaded.iter().copied().collect();
            self.stale
                .retain(|k| now_loaded.contains(k) || self.requested.contains(k));
        }
        let margin = if self.trim {
            0.0
        } else {
            margin(self.force_minimum)
        };
        let loaded: Vec<_> = loaded
            .into_iter()
            .filter(|k| !self.requested.contains(k))
            .collect();
        let going: hashbrown::HashSet<(i32, i32)> = leaving(
            centers,
            &self.around.1,
            &loaded,
            self.requested.len(),
            margin,
            most_kept(self.neighbours),
        )
        .into_iter()
        // (beyond the view's square nothing asks for them again)
        .chain(
            self.stale
                .iter()
                .copied()
                .filter(|k| !in_neighbour_square(&self.around.0, k.0, k.1, &self.around.1)),
        )
        .collect();
        let mut far: Vec<(f64, (i32, i32))> = loaded
            .into_iter()
            .filter(|k| going.contains(k))
            .map(|k| (Self::nearest(centers, k.0, k.1), k))
            .collect();
        far.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (mut gone, mut freed_types) = (0, false);
        // (their loader thread could not be started, and out of view nothing asks for them again)
        let unread: Vec<_> = (self.world.leaving.lock().keys().copied())
            .filter(|k| !self.requested.contains(k))
            .filter(|k| !in_neighbour_square(&self.around.0, k.0, k.1, &self.around.1))
            .collect();
        for key in unread {
            freed_types |= self.world.release_leaving(renderer, scene, key) == Some(true);
            self.unloaded_total += 1;
            gone += 1;
        }
        for (_, key) in far {
            if gone > 0 && std::time::Instant::now() >= deadline {
                return (gone, freed_types);
            }
            self.stale.remove(&key);
            freed_types |= self.world.unload_tile(renderer, scene, key, audio);
            self.unloaded_total += 1;
            gone += 1;
        }
        self.trim = false;
        (gone, freed_types)
    }

    /// One frame of streaming around `centers`: take in what the worker finished, upload and
    /// place for about `budget` (always a little), unload what is far from all of them (for
    /// about half a budget more, at least one tile), and start the next batch. Returns true
    /// when the loaded tiles changed (the caller then refreshes whatever copies world data).
    pub fn update(
        &mut self,
        renderer: &omsi_render::Renderer,
        scene: &mut omsi_render::Scene,
        centers: &[DVec3],
        budget: std::time::Duration,
        audio: Option<&omsi_audio::AudioEngine>,
    ) -> bool {
        let mut changed = false;
        let (mut unloaded, mut freed_types) = (0usize, false);
        let first_area = self.initial.is_some();
        self.look_around(centers);
        while let Ok((asked, prepared, stats, secs)) = self.rx.try_recv() {
            self.inflight = false;
            self.looked = None;
            if let Some((keys, started)) = self.inflight_batch.take() {
                let elapsed = started.elapsed().as_secs_f64();
                if elapsed >= 2.0 {
                    log::warn!(
                        "tile loading: first-area worker batch {:?} returned after {:.2} s",
                        keys,
                        elapsed
                    );
                } else {
                    log::info!(
                        "tile loading: first-area worker batch {:?} returned in {:.2} s",
                        keys,
                        elapsed
                    );
                }
            }
            // a tile the worker could not make is let go (else it stayed "requested" for
            // ever: never retried, never unloaded, and the loading screen waited for it)
            let made: hashbrown::HashSet<(i32, i32)> =
                prepared.iter().map(|p| (p.tx, p.ty)).collect();
            for k in asked.into_iter().filter(|k| !made.contains(k)) {
                log::warn!(
                    "tile streaming: tile {},{} could not be loaded; left out",
                    k.0,
                    k.1
                );
                self.requested.remove(&k);
                self.failed.insert(k);
                if let Some(freed) = self.world.release_leaving(renderer, scene, k) {
                    freed_types |= freed;
                    unloaded += 1;
                    changed = true;
                }
                if let Some((_, done)) = self.initial.as_mut().filter(|(set, _)| set.contains(&k)) {
                    *done += 1;
                    changed = true;
                }
            }
            self.prepare_secs += secs;
            self.stats.add_prepared(&stats);
            for p in prepared {
                let mut u = self.world.begin_upload(p);
                let away = Self::nearest(centers, u.prepared.tx, u.prepared.ty);
                self.world.hold_far_textures(&mut u, away);
                self.queue.push_back(u);
            }
        }
        let t0 = std::time::Instant::now();
        let mut uploaded = 0usize;
        *self.world.incoming_tile.lock() = None;
        while let Some(mut p) = self.queue.pop_front() {
            let key = p.key();
            let distance = Self::nearest(centers, key.0, key.1);
            let share = if first_area {
                budget
            } else {
                upload_budget(budget, distance, self.edge(), self.queue.len() + 1)
            };
            let initial = self
                .initial
                .as_ref()
                .map(|(set, _)| set.contains(&key))
                .unwrap_or(false);
            if initial && self.initial_upload.as_ref().map(|(k, _)| *k) != Some(key) {
                self.initial_upload = Some((key, std::time::Instant::now()));
            }
            let keep = margin(self.force_minimum);
            if !initial && !still_near(centers, key.0, key.1, &self.around.1, keep) {
                // gone out of range while it was being prepared: what it already holds on
                // the GPU goes back with it
                self.requested.remove(&key);
                self.world.abandon_upload(renderer, scene, p, audio);
                if let Some(freed) = self.world.release_leaving(renderer, scene, key) {
                    freed_types |= freed;
                    unloaded += 1;
                }
                changed = true;
                continue;
            }
            if uploaded > 0 && t0.elapsed() >= share {
                self.queue.push_front(p);
                break;
            }
            let t = std::time::Instant::now();
            // its new textures and object types first, then the tile itself, a little a frame
            let ready = self
                .world
                .upload_step(renderer, scene, &mut p, Some(t0 + share))
                && self
                    .world
                    .place_step(renderer, scene, &mut p, Some(t0 + share));
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            if !first_area {
                self.worst_upload_ms = self.worst_upload_ms.max(ms);
            }
            if !ready {
                *self.world.incoming_tile.lock() = Some(key);
                self.queue.push_front(p);
                break;
            }
            self.requested.remove(&key);
            if initial {
                let secs = self
                    .initial_upload
                    .take()
                    .filter(|(k, _)| *k == key)
                    .map(|(_, started)| started.elapsed().as_secs_f64())
                    .unwrap_or(ms / 1000.0);
                if secs >= 2.0 {
                    log::warn!(
                        "tile loading: slow upload/place tile {},{} took {:.2} s",
                        key.0,
                        key.1,
                        secs
                    );
                } else {
                    log::info!(
                        "tile loading: uploaded/placed tile {},{} in {:.2} s",
                        key.0,
                        key.1,
                        secs
                    );
                }
            }
            let mut stats = crate::LoadStats::default();
            self.world.commit_upload(p, &mut stats);
            if let Some(freed) = self.world.release_leaving(renderer, scene, key) {
                freed_types |= freed;
                self.unloaded_total += 1;
                unloaded += 1;
            }
            self.stats.objects += stats.objects;
            self.stats.trees += stats.trees;
            self.stats.splines += stats.splines;
            self.stats.tiles += 1;
            self.loaded_total += 1;
            if let Some(since) = self.missing_since.remove(&key) {
                self.tile_seconds.push(since.elapsed().as_secs_f32());
            }
            if let Some((_, done)) = self.initial.as_mut().filter(|(set, _)| set.contains(&key)) {
                *done += 1;
            }
            changed = true;
            uploaded += 1;
        }
        let t_upload = t0.elapsed();
        let look = self.initial.is_some()
            || changed
            || self.looked.is_none_or(|t| t.elapsed() >= LOOK_EVERY);
        if self
            .initial
            .as_ref()
            .map(|(set, done)| *done >= set.len())
            .unwrap_or(false)
        {
            let (set, _) = self.initial.take().unwrap();
            self.inflight_batch = None;
            self.initial_upload = None;
            // (the drive starts with the rest of the world on its way: no measure of it)
            self.level_changed = std::time::Instant::now();
            self.pause_pressure();
            log::info!(
                "tile streaming: first area of {} tiles loaded in {:.2} s",
                set.len(),
                self.started.elapsed().as_secs_f64()
            );
        }
        if self.initial.is_none() && look {
            let (gone, freed) = self.drop_far(renderer, scene, centers, budget / 2, audio);
            unloaded += gone;
            changed |= gone > 0;
            freed_types |= freed;
        }
        if freed_types {
            self.world.trim_object_types();
        }
        if unloaded > 0 {
            // the tiles only they depended on go too
            self.world.trim_staged(&self.requested);
            // (room under the parked cars' cap: the ones held back come out)
            self.world.release_held_parked(renderer, scene);
        }
        let t_unload = t0.elapsed();
        // A tile gone must leave the lists at once (they name its instances and materials,
        // which are handed to other objects); tiles that came in - at the edge of the load
        // radius - are put in together, 0.4 s after the first of them, as are the first
        // area's at once.
        if changed {
            self.lists_due.get_or_insert_with(std::time::Instant::now);
        }
        // (at most as long again while tiles are going up: not in the same frame)
        let wait = if t_upload.as_millis() == 0 {
            LISTS_AFTER_LOADS
        } else {
            LISTS_AFTER_LOADS * 2
        };
        let lists_now = self
            .lists_due
            .is_some_and(|t| unloaded > 0 || first_area || t.elapsed() >= wait);
        if lists_now {
            self.lists_due = None;
            self.world.refresh_tile_lists();
        }
        // (the caller hands the new lists on - the bus's obstacles - when they change)
        let changed = changed || lists_now;
        // Loading and unloading tiles leaves the allocator with pages it keeps for later: they
        // count as the game's memory until they are handed back (half a gigabyte on
        // Ahlheim). At most every few seconds, on a thread of its own.
        if (self.loaded_total, self.unloaded_total) != (self.relieved_at.0, self.relieved_at.1)
            && self.relieved_at.2.elapsed().as_secs_f32() >= 4.0
            && self.queue.is_empty()
            && !self.inflight
        {
            self.relieved_at = (
                self.loaded_total,
                self.unloaded_total,
                std::time::Instant::now(),
            );
            self.world.compact_slots(renderer, scene);
            (self.relieve)();
        }
        if self.last_summary.elapsed().as_secs_f32() >= 10.0
            && omsi_cfg::flags::OMSI_PROFILE.is_set()
        {
            self.last_summary = std::time::Instant::now();
            let at: Vec<String> = centers
                .iter()
                .map(|c| format!("({:.0}, {:.0})", c.x, c.y))
                .collect();
            log::info!(
                "tile streaming at {}: {} loaded / {} unloaded so far; {}",
                at.join(" "),
                self.loaded_total,
                self.unloaded_total,
                self.world.gpu_summary(scene)
            );
            if omsi_cfg::flags::OMSI_PROFILE.is_set() {
                log::info!("  {}", self.world.cpu_summary());
            }
        }
        let total = t0.elapsed();
        if !first_area && total.as_secs_f64() * 1000.0 > 16.0 {
            self.slow_frames += 1;
            if omsi_cfg::flags::OMSI_PROFILE.is_set() {
                log::info!(
                    "tile streaming: {:.0} ms this frame ({uploaded} uploaded in {:.0} ms, {unloaded} unloaded in {:.0} ms, lists {:.0} ms)",
                    total.as_secs_f64() * 1000.0,
                    t_upload.as_secs_f64() * 1000.0,
                    (t_unload - t_upload).as_secs_f64() * 1000.0,
                    (total - t_unload).as_secs_f64() * 1000.0
                );
            }
        }
        if !first_area {
            self.worst_frame_ms = self.worst_frame_ms.max(total.as_secs_f64() * 1000.0);
        }

        // While the loading screen is up, make a stuck worker visible without writing once
        // per frame. Progress is at most one line per initial tile; a genuine stall is one
        // warning after 15 s and then at most one every 30 s.
        if let Some((done, total_initial)) =
            self.initial.as_ref().map(|(set, done)| (*done, set.len()))
        {
            let now = std::time::Instant::now();
            if done != self.initial_last_done {
                self.initial_last_done = done;
                self.initial_last_progress = now;
                self.initial_last_stall_log = None;
                log::info!(
                    "tile loading: first area progress {}/{} after {:.1} s",
                    done,
                    total_initial,
                    self.started.elapsed().as_secs_f64()
                );
            } else {
                let stalled_for = now.duration_since(self.initial_last_progress);
                let since_last = self.initial_last_stall_log.map(|t| now.duration_since(t));
                if initial_stall_due(stalled_for, since_last) {
                    let worker = self
                        .inflight_batch
                        .as_ref()
                        .map(|(keys, t)| {
                            format!(
                                "worker {:?} running {:.1} s",
                                keys,
                                t.elapsed().as_secs_f64()
                            )
                        })
                        .unwrap_or_else(|| "worker idle".to_string());
                    let upload = self
                        .initial_upload
                        .as_ref()
                        .map(|(key, t)| {
                            format!(
                                "upload/place {},{} running {:.1} s",
                                key.0,
                                key.1,
                                t.elapsed().as_secs_f64()
                            )
                        })
                        .unwrap_or_else(|| {
                            format!("{} prepared tile(s) waiting for upload", self.queue.len())
                        });
                    log::warn!(
                        "tile loading: first area stalled at {}/{} for {:.1} s; {}; {}",
                        done,
                        total_initial,
                        stalled_for.as_secs_f64(),
                        worker,
                        upload
                    );
                    self.initial_last_stall_log = Some(now);
                }
            }
        }

        self.looked = match (look, changed) {
            (_, true) => None,
            (true, false) => Some(std::time::Instant::now()),
            (false, false) => self.looked,
        };
        if look {
            self.profile_missing(centers);
        }
        if !self.inflight && look {
            let missing = self.missing(centers);
            if !missing.is_empty() {
                // the first area in bigger bites (the loading screen shows the progress),
                // then a few tiles at a time
                let n = if self.initial.is_some() { 6 } else { BATCH };
                let batch: Vec<(i32, i32, PathBuf)> =
                    missing.into_iter().take(n).map(|(_, t)| t).collect();
                let keys: Vec<(i32, i32)> = batch.iter().map(|t| (t.0, t.1)).collect();
                self.requested.extend(keys.iter().copied());
                for k in &keys {
                    if self.stale.remove(k) {
                        self.world.retire_tile(*k, audio);
                    }
                }
                self.inflight = true;
                let world = self.world.clone();
                let tx = self.tx.clone();
                // the first area gets every core; later tiles only the loader's own threads
                let first = self.initial.is_some();
                if first {
                    log::info!("tile loading: first-area worker batch {:?} started", keys);
                    self.inflight_batch = Some((keys.clone(), std::time::Instant::now()));
                }
                let spawned = std::thread::Builder::new()
                    .name("tile loader".into())
                    .spawn(move || {
                        let t = std::time::Instant::now();
                        // (a panic on a damaged file must not end the streaming: the batch comes
                        // back empty and its tiles are let go)
                        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            if first {
                                world.prepare_tiles_initial(&batch)
                            } else {
                                loader_pool().install(|| world.prepare_tiles(&batch))
                            }
                        }));
                        let (prepared, stats) = made.unwrap_or_else(|_| {
                            log::error!(
                                "tile streaming: loading tiles {:?} failed",
                                batch.iter().map(|t| (t.0, t.1)).collect::<Vec<_>>()
                            );
                            Default::default()
                        });
                        let _ = tx.send((
                            batch.iter().map(|t| (t.0, t.1)).collect(),
                            prepared,
                            stats,
                            t.elapsed().as_secs_f64(),
                        ));
                    });
                if let Err(e) = spawned {
                    log::warn!("tile loader thread: {e}");
                    self.inflight = false;
                    self.inflight_batch = None;
                    for k in keys {
                        self.requested.remove(&k);
                    }
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_tile_is_missing_from_the_first_look_until_it_comes_or_is_left_behind() {
        let t = std::time::Instant::now();
        let later = t + std::time::Duration::from_secs(3);
        let (a, b, c) = ((0, 0), (1, 0), (2, 0));
        let mut since = hashbrown::HashMap::new();
        note_missing(&mut since, &[a, b, c], &Default::default(), t);
        // a is being loaded, b still waits for its turn, c went out of range
        note_missing(&mut since, &[b], &hashbrown::HashSet::from([a]), later);
        assert_eq!((since.get(&a), since.get(&b)), (Some(&t), Some(&t)));
        note_missing(&mut since, &[b, c], &Default::default(), later);
        assert_eq!(since.get(&c), Some(&later));
    }

    #[test]
    fn a_view_distance_is_a_square_of_tiles_no_bigger_than_its_circle() {
        assert_eq!(neighbours_for_distance(300.0), 1);
        assert_eq!(neighbours_for_distance(DEFAULT_VIEW_DISTANCE), 3);
        assert_eq!(neighbours_for_distance(600.0), 2);
        assert_eq!(neighbours_for_distance(1200.0), 3);
        for (distance, n, circle) in [(1500.0, 4, 101), (2000.0, 6, 169), (2500.0, 7, 249)] {
            assert_eq!(neighbours_for_distance(distance), n);
            let at = DVec3::new(150.0, 150.0, 0.0);
            let in_circle = (-10..=10)
                .flat_map(|x| (-10..=10).map(move |y| (x, y)))
                .filter(|(x, y)| Streamer::distance(at, *x, *y) <= distance)
                .count();
            assert_eq!(in_circle, circle);
            assert!((2 * n as usize + 1).pow(2) <= circle, "{distance} m");
            assert!(most_tiles(n) >= (2 * n as usize + 2).pow(2));
        }
        assert_eq!(neighbours_for_distance(1e9), 7);
        let start = [0, 24, 25, 48, 49, 81, 169, 225, u32::MAX].map(start_neighbours);
        assert_eq!(start, [2, 2, 2, 2, 3, 4, 6, 7, 7]);
        let c = [tile_of(&DVec3::new(150.0, 150.0, 0.0))];
        for (n, want) in [(1u8, 9usize), (2, 25), (3, 49)] {
            let got = (-4..=4)
                .flat_map(|x| (-4..=4).map(move |y| (x, y)))
                .filter(|(x, y)| in_neighbour_square(&c, *x, *y, &[n]))
                .count();
            assert_eq!(got, want, "{n} neighbours");
        }
    }

    #[test]
    fn however_many_centres_the_tiles_stay_within_the_limit() {
        let tiles = |c: &[(i32, i32)], level| {
            let given = shared_neighbours(c, level);
            (square_tiles(c, &given), given)
        };
        assert_eq!(tiles(&[(0, 0)], 3), (49, vec![3]));
        // the camera beside the bus, over a tile's corner
        assert_eq!(tiles(&[(0, 0), (1, 1)], 3), (62, vec![3, 3]));
        assert_eq!(tiles(&[(0, 0), (0, 0)], 1), (9, vec![1, 1]));
        // it flew off: 98 without the limit, and the camera's are the ones seen
        assert_eq!(tiles(&[(0, 0), (50, 0)], 3), (58, vec![3, 1]));
        // a LAN host's camera and bus, and three players elsewhere: 196 without it
        let lan = [(0, 0), (0, 0), (50, 0), (0, 50), (50, 50)];
        assert_eq!(tiles(&lan, 3), (76, vec![3, 3, 1, 1, 1]));
        // the ground under each is never given up
        let many: Vec<_> = (0..9).map(|i| (i * 10, 0)).collect();
        assert_eq!(tiles(&many, 1), (81, vec![1; 9]));
        // 2500 m: the bus beside the camera, one far from it, and the LAN host's players
        assert_eq!(tiles(&[(0, 0), (1, 1)], 7), (254, vec![7, 7]));
        assert_eq!(tiles(&[(0, 0), (50, 0)], 7), (250, vec![7, 2]));
        assert_eq!(tiles(&lan, 7), (252, vec![7, 7, 1, 1, 1]));
    }

    #[test]
    fn neighbours_adapt_with_hysteresis() {
        // pressure must be sustained, and a level cannot change twice in the cooldown
        assert_eq!(adapt_neighbours(3, 3, 4.0, 0.0, 60.0, 30.0), 3);
        assert_eq!(adapt_neighbours(3, 3, 6.0, 0.0, 10.0, 30.0), 3);
        assert_eq!(adapt_neighbours(3, 3, 6.0, 0.0, 60.0, 30.0), 2);
        assert_eq!(adapt_neighbours(1, 3, 60.0, 0.0, 60.0, 30.0), 1);
        assert_eq!(adapt_neighbours(1, 3, 0.0, 25.0, 60.0, 30.0), 2);
        assert_eq!(adapt_neighbours(1, 3, 0.0, 25.0, 60.0, 120.0), 1);
        assert_eq!(adapt_neighbours(3, 3, 0.0, 60.0, 60.0, 30.0), 3);
    }

    #[test]
    fn a_game_held_to_a_low_frame_rate_is_not_slow_and_gets_its_tiles_back() {
        for limit in [
            None,
            Some(144.0),
            Some(60.0),
            Some(30.0),
            Some(24.0),
            Some(15.0),
        ] {
            let (low, back) = paces(limit);
            let runs_at = limit.unwrap_or(30.0).min(30.0);
            assert!(low < back && back < runs_at, "{limit:?}: {low} {back}");
        }
    }

    #[test]
    fn a_card_the_textures_filled_keeps_its_rings_and_gets_them_back() {
        let card = |budget: u64, total: u64| omsi_render::GpuMemory {
            textures: total,
            budget: Some(budget),
            ..Default::default()
        };
        for gb in [1u64, 2, 4, 6, 8, 12, 16, 24] {
            let budget = gb << 30;
            let cap = card(budget, 0).cap(0);
            let paces = |total| card_paces(crate::card_strain(0, card(budget, total)));
            // where the textures' budget leaves it: nine tenths, or just under the next step
            // of shrinking
            let reserve = (cap / 8).clamp(128 << 20, 512 << 20);
            let filled = cap - reserve + (32 << 20) - 1;
            assert_eq!(paces(filled), (false, true), "{gb} GB");
            assert_eq!(paces(cap / 10 * 9).0, false, "{gb} GB");
            // the textures had nothing left to give
            assert_eq!(paces(cap), (true, false), "{gb} GB");
        }
        assert_eq!(
            card_paces(crate::card_strain(0, Default::default())),
            (false, true)
        );
    }

    /// How many tiles going through `way` loads after those of its first place, and the most
    /// there are at once, held to `limit`.
    fn drive(way: &[DVec3], n: u8, margin: f64, limit: usize) -> (usize, usize) {
        let mut have = hashbrown::HashSet::new();
        let (mut loads, mut most) = (0, 0);
        for (k, c) in way.iter().enumerate() {
            let (cx, cy) = tile_of(c);
            let r = n as i32;
            for t in (cx - r..=cx + r).flat_map(|x| (cy - r..=cy + r).map(move |y| (x, y))) {
                loads += (have.insert(t) && k > 0) as usize;
            }
            let loaded: Vec<_> = have.iter().copied().collect();
            for t in leaving(&[*c], &[n], &loaded, 0, margin, limit) {
                have.remove(&t);
            }
            most = most.max(have.len());
        }
        (loads, most)
    }

    #[test]
    fn going_to_and_fro_over_a_border_loads_its_row_once() {
        let way: Vec<_> = (0..40)
            .map(|i| DVec3::new(if i % 2 == 0 { 240.0 } else { 390.0 }, 150.0, 0.0))
            .collect();
        for n in 1..=7u8 {
            let row = 2 * n as usize + 1;
            for forced in [false, true] {
                let loads = drive(&way, n, margin(forced), most_kept(n)).0;
                assert_eq!(loads, row, "{n} neighbours");
            }
            // (as it was: a row at every crossing)
            let loads = drive(&way, n, -1.0, most_kept(n)).0;
            assert_eq!(loads, 39 * row, "{n} neighbours");
        }
        // straight on, no more than two rows behind stay
        let on: Vec<_> = (0..400)
            .map(|i| DVec3::new(i as f64 * 10.0, 150.0, 0.0))
            .collect();
        assert!(drive(&on, 1, margin(false), most_kept(1)).1 <= 15);
    }

    #[test]
    fn a_loop_round_a_terminus_keeps_the_tiles_within_the_limit() {
        // ten times round a point, over the borders on all four sides
        let round = |x: f64, y: f64, radius: f64| -> Vec<DVec3> {
            (0..=600)
                .map(|i| (i as f64 * 6.0 + 1.0).to_radians())
                .map(|a| DVec3::new(x + radius * a.cos(), y + radius * a.sin(), 0.0))
                .collect()
        };
        let (corner, tile) = (round(300.0, 300.0, 120.0), round(150.0, 150.0, 210.0));
        for n in 1..=7u8 {
            let side = 2 * n as usize + 1;
            // round a corner everything the loop needs stays: one row, one column
            let (loads, most) = drive(&corner, n, margin(false), most_kept(n));
            assert_eq!(loads, (side + 1).pow(2) - side.pow(2), "{n} neighbours");
            assert!(most <= most_kept(n), "{n} neighbours: {most}");
            // and round a whole tile: a row and a column on each side, but for the corners
            let (loads, most) = drive(&tile, n, margin(false), most_kept(n));
            assert_eq!(loads, 4 * side, "{n} neighbours");
            assert!(most <= most_kept(n), "{n} neighbours: {most}");
        }
        assert_eq!(most_kept(3), 81);
        // (held to the 64 of the squares themselves, that loop read ten times as many)
        assert_eq!(drive(&tile, 3, margin(false), most_tiles(3)), (287, 64));
        assert_eq!(drive(&tile, 3, -1.0, most_tiles(3)), (520, 49));
    }

    #[test]
    fn only_tiles_outside_every_square_give_way_the_farthest_first() {
        let at = [DVec3::new(150.0, 150.0, 0.0)];
        let block = |n: i32| -> Vec<(i32, i32)> {
            (-n..=n)
                .flat_map(|x| (-n..=n).map(move |y| (x, y)))
                .collect()
        };
        let go = |loaded: &[(i32, i32)], coming, most| {
            leaving(&at, &[3], loaded, coming, margin(false), most)
        };
        let loaded = block(4);
        assert!(go(&loaded, 0, 81).is_empty());
        let mut corners = go(&loaded, 0, 77);
        corners.sort_unstable();
        assert_eq!(corners, [(-4, -4), (-4, 4), (4, -4), (4, 4)]);
        assert_eq!(go(&loaded, 0, 64).len(), 17);
        // room is made for those on their way before they are there
        assert_eq!(go(&loaded, 3, 64).len(), 20);
        // the square stays, whatever the limit says
        let left = go(&loaded, 0, 10);
        assert_eq!(left.len(), 81 - 49);
        assert!(left.iter().all(|t| t.0.abs() == 4 || t.1.abs() == 4));
        // what is beyond the margin goes, limit or not
        assert_eq!(go(&[(0, 0), (6, 0)], 0, 64), [(6, 0)]);
    }

    use super::*;

    #[test]
    fn only_a_tile_at_the_edge_of_the_view_gets_the_small_share() {
        let full = std::time::Duration::from_millis(6);
        assert_eq!(upload_budget(full, 1190.0, 1200.0, 1), EDGE_BUDGET);
        assert_eq!(upload_budget(full, 900.0, 1200.0, 1), full);
        assert_eq!(upload_budget(full, 1190.0, 1200.0, BATCH + 1), full);
        let small = std::time::Duration::from_millis(1);
        assert_eq!(upload_budget(small, 1190.0, 1200.0, 1), small);
    }

    #[test]
    fn first_area_stall_log_is_delayed_and_rate_limited() {
        use std::time::Duration;

        assert!(!initial_stall_due(Duration::from_secs(14), None));
        assert!(initial_stall_due(Duration::from_secs(15), None));
        assert!(!initial_stall_due(
            Duration::from_secs(60),
            Some(Duration::from_secs(29))
        ));
        assert!(initial_stall_due(
            Duration::from_secs(60),
            Some(Duration::from_secs(30))
        ));
    }

    #[test]
    fn indexed_tile_search_matches_full_distance_scan() {
        let coords: Vec<(i32, i32)> = (-5..=5)
            .flat_map(|x| (-5..=5).map(move |y| (x, y)))
            .collect();
        let mut lookup: hashbrown::HashMap<(i32, i32), Vec<usize>> = hashbrown::HashMap::new();
        for (i, &key) in coords.iter().enumerate() {
            lookup.entry(key).or_default().push(i);
        }
        let ts = tile_size();
        for centers in [
            vec![DVec3::new(0.0, 0.0, 0.0)],
            vec![
                DVec3::new(-0.3 * ts, 1.8 * ts, 0.0),
                DVec3::new(3.2 * ts, -2.1 * ts, 0.0),
            ],
        ] {
            for radius in [0.0, 0.7 * ts, 2.5 * ts, 20.0 * ts] {
                let expected: Vec<usize> = coords
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &(x, y))| {
                        (Streamer::nearest(&centers, x, y) <= radius).then_some(i)
                    })
                    .collect();
                let actual: Vec<usize> = tile_candidates(&lookup, coords.len(), &centers, radius)
                    .into_iter()
                    .filter(|&i| Streamer::nearest(&centers, coords[i].0, coords[i].1) <= radius)
                    .collect();
                assert_eq!(actual, expected, "centers {centers:?}, radius {radius}");
            }
        }
    }
}
