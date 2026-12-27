//! `--pbr-map <map>`: PBR maps for the textures of a map that have none - its objects, its
//! splines and its ground - and `--pbr-vehicle <folder>` for a vehicle's, made from each texture with the PBRify models (`pbr_ai`, which
//! also upscale the textures), else the classic way (`omsi_texture::pbr_gen`), into a
//! mod folder of their own (`<content>/Mods/PBR - <map or vehicle>`). The game mounts that folder as
//! a mod and finds the maps beside the textures (`omsi_texture::pbr`); deleting it takes
//! them out again. The OMSI 2 installation is never written to.
//!
//! Textures that come with maps of their own are left as their author made them, and a
//! second run only makes what is new (`--pbr-redo`: everything again). The maps are made
//! from this machine's textures and are for this machine: they are not to be passed on.

mod ai;
mod ground;

use anyhow::{Result, bail};
use omsi_texture::pbr_gen::{self, GenOptions, Surface};
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

const EXTS: [&str; 6] = ["dds", "bmp", "tga", "png", "jpg", "jpeg"];

pub struct PbrRun<'a> {
    /// The map (`--pbr-map`), else
    pub map: Option<&'a str>,
    /// the vehicle's folder (`--pbr-vehicle`).
    pub vehicle: Option<&'a str>,
    pub to: Option<&'a Path>,
    /// The OMSI 2 installation: never written to.
    pub install: &'a Path,
    pub redo: bool,
    pub opt: GenOptions,
    /// The PBRify models' folder (else where `pbr_ai::models_dir` looks).
    pub models: Option<&'a Path>,
    /// Make the maps the classic way even when the models are there.
    pub classic: bool,
    /// Upscale the textures this many times (0: no; none given: `AiRun::size`),
    pub upscale: Option<u32>,
    /// The release's own upscaler (slow, fine) where it is there, not the SPAN one.
    pub fine: bool,
    /// up to this many texels a side (none given: `AiRun::size`).
    pub texture_size: Option<u32>,
}

/// The note in a folder of maps, which marks it as one `--pbr-redo` may empty.
const README: &str = "openomsi-pbr.txt";

#[derive(Default)]
struct Counts {
    made: AtomicUsize,
    plain: AtomicUsize,
    authored: AtomicUsize,
    done: AtomicUsize,
    failed: AtomicUsize,
    upscaled: AtomicUsize,
    bytes: AtomicU64,
}

/// Whether the map's file `rel` (relative to its content root) is a texture worth maps:
/// an object's or a spline's picture, or one of the map's ground textures (in its folder, or
/// named from the root: `Texture\str_k_kopfstein.bmp`) - not the map's own blend maps
/// (`texture/map/`), which are no surface, nor the pictures an object shows far away
/// (`#low`) or at night (`night/`), where no relief is seen. `details`: the ground layers'
/// detail textures (lower case, `/`), which are laid over a surface rather than being one.
fn is_surface_texture(rel: &str, details: &[String]) -> bool {
    let l = rel.to_ascii_lowercase();
    let path = Path::new(&l);
    let ext_ok = path
        .extension()
        .is_some_and(|x| EXTS.contains(&x.to_string_lossy().as_ref()));
    let stem_ok = path
        .file_stem()
        .is_some_and(|s| pbr_gen::is_diffuse_name(&s.to_string_lossy()));
    let place_ok = l.starts_with("sceneryobjects/")
        || l.starts_with("splines/")
        || l.starts_with("texture/")
        || (l.starts_with("maps/") && l.contains("/texture/") && !l.contains("/texture/map/"));
    let detail = details.iter().any(|d| *d == l);
    ext_ok && stem_ok && place_ok && !detail && !l.contains("#low") && !l.contains("/night/")
}

/// The detail textures of the map's ground layers, as `is_surface_texture` compares them.
/// (`global.cfg` names them from the map's folder or from the root.)
fn ground_details(cfg: &str) -> Vec<String> {
    let Some((_, path)) = omsi_cfg::find_in_roots(cfg) else {
        return Vec::new();
    };
    let map_dir = cfg
        .rsplit_once('/')
        .map_or("", |(d, _)| d)
        .to_ascii_lowercase();
    let Ok(g) = omsi_map::GlobalCfg::load(&path) else {
        return Vec::new();
    };
    g.ground_textures
        .iter()
        .filter(|t| !t.detail_texture.trim().is_empty())
        .flat_map(|t| {
            let d = t
                .detail_texture
                .trim()
                .replace('\\', "/")
                .to_ascii_lowercase();
            [d.clone(), format!("{map_dir}/{d}")]
        })
        .collect()
}

/// The texture's kind of surface: its `.cfg`'s `[surface]` (OMSI names the sidecar after
/// the texture the model asks for, often a `.bmp` shipped as `.dds`) and its name.
fn surface_of(src: &Path, kind: Kind, img: &omsi_texture::Image) -> Surface {
    let name = src
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let cfgs = [
        src.with_file_name(format!("{name}.cfg")),
        src.with_extension("bmp.cfg"),
        src.with_extension("cfg"),
    ];
    let given = cfgs
        .iter()
        .find(|p| omsi_cfg::vfs::is_file(p))
        .map(|p| omsi_texture::TextureCfg::load(p))
        .filter(|c| c.surface_given)
        .map(|c| c.surface);
    if kind == Kind::Vehicle {
        Surface::of_vehicle(&name)
    } else {
        // (a name that says nothing: by the texture's look)
        Surface::guess(&name, given, img, kind == Kind::Object)
    }
}

fn save(img: &omsi_texture::Image, to: &Path) -> Result<u64> {
    let rgb: Vec<u8> = img
        .rgba
        .chunks_exact(4)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    image::save_buffer(
        to,
        &rgb,
        img.width,
        img.height,
        image::ExtendedColorType::Rgb8,
    )?;
    Ok(std::fs::metadata(to).map(|m| m.len()).unwrap_or(0))
}

/// What a run does beyond the maps.
pub(crate) struct AiRun {
    pub ai: parking_lot::Mutex<ai::Ai>,
    /// Make the texture this many times its size (0: leave it),
    pub upscale: Option<u32>,
    /// up to this many texels a side (2048 is 2 MB as DXT1, 4096 8 MB).
    pub max_side: Option<u32>,
}

impl AiRun {
    /// How many times a texture's size, and how large at most: as asked for, else less for an
    /// object's than for what is seen from close by, the ground and the player's bus.
    fn size(&self, kind: Kind) -> (u32, u32) {
        let (times, side) = if kind == Kind::Object {
            (2, 2048)
        } else {
            (4, 4096)
        };
        let side = self.max_side.unwrap_or(side);
        (self.upscale.unwrap_or(times), side.clamp(256, 8192))
    }
}

/// The texture's `.cfg` and `.surf` sidecars, beside `to`: the game reads them beside the
/// file it found, and without them an upscaled road would lose its `[surface]`, stay dry in
/// the rain and stop shaking the bus on its cobbles.
fn copy_sidecars(src: &Path, to: &Path) {
    let (Some(dir), Some(stem)) = (src.parent(), src.file_stem()) else {
        return;
    };
    let stem = stem.to_string_lossy().to_ascii_lowercase();
    for (name, is_dir) in omsi_cfg::vfs::list_dir(dir).unwrap_or_default() {
        let name = name.to_string_lossy().to_string();
        let l = name.to_ascii_lowercase();
        let ours = is_sidecar_of(&stem, &l);
        if !is_dir && ours {
            if let Ok(data) = omsi_cfg::vfs::read(&dir.join(&name)) {
                let _ = std::fs::write(to.join(&name), data);
            }
        }
    }
}

/// Whether `name` (lower case) is a sidecar of the texture `stem`: `<stem>.cfg`, or
/// `<stem>.<ext>.cfg` / `.surf`.
fn is_sidecar_of(stem: &str, name: &str) -> bool {
    let Some(rest) = name.strip_prefix(stem) else {
        return false;
    };
    let ext = rest
        .strip_suffix(".cfg")
        .or_else(|| rest.strip_suffix(".surf"));
    ext.is_some_and(|e| {
        (e.is_empty() && rest == ".cfg")
            || (e.starts_with('.') && e.len() > 1 && !e[1..].contains('.'))
    })
}

/// The texture at `upscale` times its size, its alpha kept (resized).
/// Whether a texture is lettering or a sign by its name: the upscaler bends small letters
/// into others ("Sitzplätze" on the SD200's stickers), and a font sheet's letters are found by
/// their texel positions - these keep their own texels.
fn keeps_its_texels(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "schild",
        "zeichen",
        "sign",
        "text",
        "schrift",
        "font",
        "werbung",
        "plakat",
        "poster",
        "logo",
        "aufkleber",
        "sticker",
        "matrix",
        "ibis",
        "linienliste",
        "fahrplan",
        "aushang",
    ]
    .iter()
    .any(|w| n.contains(w))
}

fn upscaled(
    a: &AiRun,
    img: &omsi_texture::Image,
    name: &str,
    kind: Kind,
) -> Result<Option<omsi_texture::Image>> {
    if keeps_its_texels(name) {
        return Ok(None);
    }
    let side = img.width.max(img.height);
    let (times, max_side) = a.size(kind);
    let target = (side * times).min(max_side);
    if times < 2 || target <= side {
        return Ok(None);
    }
    let (tw, th) = (img.width * target / side, img.height * target / side);
    // (the model makes four times what it is given: from half the target and scaled down,
    // which is sharper than its own size, but from no more than 1024 - the graphics card
    // holds the model's working pictures of the whole texture at once)
    // The release's own model is some twenty times the work: it is given a quarter of the
    // target (its four times is the target; the back-projection below brings the original's
    // own texels back in where it had more).
    let best = a.ai.lock().upscales_best();
    let side_in = if best {
        target / 4
    } else {
        (target / 2).min(1024).max(target / 4)
    };
    let input = omsi_texture::pbr_gen::capped(img.clone(), side_in.max(16));
    let planes = ai::Planes::from_rgba(&input.rgba, input.width as usize, input.height as usize);
    let up = a.ai.lock().upscale(&planes)?;
    let mut rgba = up.to_rgba();
    if (up.w as u32, up.h as u32) != (tw, th) {
        rgba = omsi_texture::bc::resize(&rgba, up.w as u32, up.h as u32, tw, th);
    }
    let mut out = omsi_texture::Image {
        width: tw,
        height: th,
        rgba,
        has_alpha: img.has_alpha,
    };
    // true to the original's colours (and, as far as it goes, its strokes)
    pbr_gen::back_project(img, &mut out, 3);
    let mut rgba = out.rgba;
    if img.has_alpha {
        let alpha = omsi_texture::bc::resize(&img.rgba, img.width, img.height, tw, th);
        for (p, a) in rgba.chunks_exact_mut(4).zip(alpha.chunks_exact(4)) {
            p[3] = a[3];
        }
    }
    Ok(Some(omsi_texture::Image {
        width: tw,
        height: th,
        rgba,
        has_alpha: img.has_alpha,
    }))
}

/// What a texture is on, which sets its relief and its size.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// A road, a path, the grass: the full relief, with a height map.
    Ground,
    /// A building's facade is a photograph: its windows, cornices and the shadows painted in
    /// are no dents of the wall, and at full depth (as a road's cobbles get) the low sun
    /// turned London's stone fronts into crumpled, gritty sheets. Objects get a light relief.
    Object,
    /// A vehicle keeps its own shape: its panels and stickers are no relief, it only gets
    /// sharper (and its roughness).
    Vehicle,
}

/// Whether a texture's name says asphalt or poured concrete, not laid stones: their grain,
/// taken for bumps at the full relief, made Hamburg's streets as rough as its cobbles.
fn is_smooth(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    has(&["asph", "strasse", "beton", "tarmac", "concrete", "road"])
        && !has(&[
            "kopf", "pflast", "stein", "platte", "schwelle", "cobble", "brick", "pav", "slab",
        ])
}

/// Whether a run made `src`'s maps in `dir` already: its `_orm.png` is written last.
fn is_made(src: &Path, dir: &Path) -> bool {
    let stem = src.file_stem().unwrap_or_default().to_string_lossy();
    dir.join(format!("{stem}_orm.png")).is_file()
}

/// The maps of one texture (and its upscaled copy) into `dir`.
fn make(
    src: &Path,
    dir: &Path,
    opt: GenOptions,
    ai: Option<&AiRun>,
    kind: Kind,
) -> Result<Option<(u64, bool, bool)>> {
    let stem = src
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let img = omsi_texture::decode_file(src).map_err(|e| anyhow::anyhow!("{e}"))?;
    let surface = surface_of(src, kind, &img);
    let opt = GenOptions {
        strength: opt.strength
            * if kind == Kind::Object || is_smooth(&stem) {
                0.35
            } else {
                1.0
            },
        ..opt
    };
    let Some(mut g) = pbr_gen::generate(&img, surface, opt) else {
        return Ok(None);
    };
    // a sign is a flat painted plate: its border and grime are no dents (the give-way signs
    // came out crumpled), so it gets no relief and the roughness of paint
    let sign = keeps_its_texels(&stem);
    if kind == Kind::Vehicle {
        g.normal = None;
        for p in g.orm.rgba.chunks_exact_mut(4) {
            p[0] = 255;
        }
    }
    if sign {
        g.normal = None;
        for p in g.orm.rgba.chunks_exact_mut(4) {
            p[1] = (0.45f32 * 255.0) as u8;
        }
    }
    let mut up = None;
    let mut height = None;
    if let Some(a) = ai.filter(|_| !sign) {
        // the maps at the size the classic ones have (`max_side`)
        let small = omsi_texture::pbr_gen::capped(img.clone(), opt.max_side.max(16));
        let planes =
            ai::Planes::from_rgba(&small.rgba, small.width as usize, small.height as usize);
        let (normal, rough, heights) = {
            let mut m = a.ai.lock();
            let heights = if kind == Kind::Ground {
                m.height(&planes)?
            } else {
                None
            };
            (m.normal(&planes)?, m.roughness(&planes)?, heights)
        };
        height = heights.map(|hm| {
            let (w, h) = (small.width, small.height);
            let v = pbr_gen::refine_height(&hm, w as usize, h as usize, 3.0);
            omsi_texture::Image {
                width: w,
                height: h,
                rgba: v.iter().flat_map(|&x| [x, x, x, 255]).collect(),
                has_alpha: false,
            }
        });
        let n = normal.w * normal.h;
        let rgb: Vec<[f32; 3]> = (0..n)
            .map(|i| [normal.data[i], normal.data[n + i], normal.data[2 * n + i]])
            .collect();
        g.normal = (kind != Kind::Vehicle)
            .then(|| pbr_gen::refine_normal(&rgb, normal.w, normal.h, opt.strength));
        if rough.len() * 4 == g.orm.rgba.len() {
            for (p, r) in g
                .orm
                .rgba
                .chunks_exact_mut(4)
                .zip(pbr_gen::refine_roughness(&rough, surface))
            {
                p[1] = r;
            }
        }
        up = upscaled(a, &img, &stem, kind)?;
    }
    std::fs::create_dir_all(dir)?;
    let mut bytes = 0;
    if let Some(nm) = &g.normal {
        bytes += save(nm, &dir.join(format!("{stem}_nn.png")))?;
    }
    if let Some(hm) = height.filter(|h| !h.rgba.is_empty()) {
        bytes += save(&hm, &dir.join(format!("{stem}_height.png")))?;
    }
    let upscaled = up.is_some();
    if let Some(u) = up {
        // as `.dds`: the game looks for that first, whatever the name the map asks for
        let dds = omsi_texture::dds::encode_with_mips(&u);
        bytes += dds.len() as u64;
        std::fs::write(dir.join(format!("{stem}.dds")), dds)?;
        copy_sidecars(src, dir);
    }
    // (last and whole: a run stopped before it makes this texture again, see `is_made`)
    let part = dir.join(format!("{stem}_orm.part.png"));
    bytes += save(&g.orm, &part)?;
    std::fs::rename(&part, dir.join(format!("{stem}_orm.png")))?;
    Ok(Some((bytes, g.normal.is_some(), upscaled)))
}

/// Whether a map lies in a folder of maps this tool made (another map's: they share their
/// objects and splines), which has its note in it.
fn made_by_us(p: &Path) -> bool {
    p.ancestors().skip(1).any(|d| d.join(README).is_file())
}

/// One texture: its maps into `dir`, unless it has some already.
#[allow(clippy::too_many_arguments)]
fn one(
    src: &Path,
    dir: &Path,
    out: &Path,
    redo: bool,
    opt: GenOptions,
    ai: Option<&AiRun>,
    kind: Kind,
    n: &Counts,
) {
    let found = omsi_texture::pbr::find(src);
    let theirs = found
        .normals
        .iter()
        .map(|(p, _)| p)
        .chain(found.rough.iter())
        .chain(found.packed.iter().map(|(p, _)| p))
        .any(|p| !p.starts_with(out) && !made_by_us(p));
    if theirs {
        n.authored.fetch_add(1, Ordering::Relaxed);
        return;
    }
    // (this run's own folder is no content root, so `find` does not see what a stopped run made)
    if !redo && (!found.is_empty() || is_made(src, dir)) {
        n.done.fetch_add(1, Ordering::Relaxed);
        return;
    }
    match make(src, dir, opt, ai, kind) {
        Ok(Some((bytes, relief, upscaled))) => {
            n.bytes.fetch_add(bytes, Ordering::Relaxed);
            if relief { &n.made } else { &n.plain }.fetch_add(1, Ordering::Relaxed);
            if upscaled {
                n.upscaled.fetch_add(1, Ordering::Relaxed);
            }
        }
        Ok(None) => {
            n.plain.fetch_add(1, Ordering::Relaxed);
        }
        Err(e) => {
            log::warn!("{}: {e}", src.display());
            n.failed.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// What a run is for: a map's `global.cfg`, or a vehicle's folder (both relative to the
/// content roots), and the name its mod folder takes.
enum Target {
    Map(String),
    Vehicle(String),
}

impl Target {
    fn of(r: &PbrRun) -> Result<(Target, String)> {
        if let Some(map) = r.map {
            let cfg = omsi_lan::map_pack::map_cfg(map);
            if omsi_cfg::find_in_roots(&cfg).is_none() {
                bail!("no map {cfg} here (the name of its folder under maps, e.g. \"Grundorf\")");
            }
            let name = cfg.split('/').nth(1).unwrap_or("map").to_string();
            return Ok((Target::Map(cfg), name));
        }
        let Some(v) = r.vehicle else {
            bail!("--pbr-map or --pbr-vehicle");
        };
        let rel = vehicle_folder(v);
        if omsi_cfg::find_in_roots(&rel).is_none() {
            bail!(
                "no vehicle {rel} here (the name of its folder under Vehicles, e.g. \"MAN_SD200\")"
            );
        }
        let name = rel.rsplit('/').next().unwrap_or("vehicle").to_string();
        Ok((Target::Vehicle(rel), name))
    }

    /// Its textures, as (path relative to the content root, where it is read from, its kind).
    fn textures(&self) -> Vec<(String, PathBuf, Kind)> {
        let mut ground = None;
        let files = one_per_name(match self {
            Target::Map(cfg) => {
                let (files, _) = omsi_lan::mods::session_files(cfg, None, None, None);
                let details = ground_details(cfg);
                ground = Some(ground::Ground::of(&files));
                files
                    .into_iter()
                    .filter(|(rel, _)| is_surface_texture(rel, &details))
                    .collect()
            }
            Target::Vehicle(rel) => {
                let mut seen = std::collections::HashSet::new();
                let mut out = Vec::new();
                // every content root's copy of the folder, the first one's file winning
                for root in omsi_cfg::content_roots() {
                    let dir = omsi_cfg::resolve_path(&root, rel);
                    if omsi_cfg::vfs::is_dir(&dir) {
                        walk(&dir, rel, &mut seen, &mut out);
                    }
                }
                out.retain(|(rel, _)| is_vehicle_texture(rel));
                out
            }
        });
        let kind = |rel: &str| match &ground {
            None => Kind::Vehicle,
            Some(g) if g.has(rel) => Kind::Ground,
            Some(_) => Kind::Object,
        };
        let of = |(rel, src): (String, PathBuf)| {
            let kind = kind(&rel);
            (rel, src, kind)
        };
        files.into_iter().map(of).collect()
    }
}

/// One file of each name: `wall.bmp` and `wall.dds` are one texture to the game, which takes
/// the `.dds`, and their maps would have the same names.
fn one_per_name(mut files: Vec<(String, PathBuf)>) -> Vec<(String, PathBuf)> {
    let mut seen = std::collections::HashSet::new();
    files.sort_by_cached_key(|(rel, _)| !rel.to_ascii_lowercase().ends_with(".dds"));
    files.retain(|(rel, _)| seen.insert(Path::new(&rel.to_ascii_lowercase()).with_extension("")));
    files
}

/// `Vehicles/<folder>` of a folder's name, its path or a `.bus` / `.ovh` in it.
fn vehicle_folder(v: &str) -> String {
    let v = v.trim().trim_matches('"').replace('\\', "/");
    let v = v.trim_end_matches('/');
    let l = v.to_ascii_lowercase();
    let v = if [".bus", ".ovh", ".zug", ".sco"]
        .iter()
        .any(|e| l.ends_with(e))
    {
        v.rsplit_once('/').map_or(v, |(d, _)| d)
    } else {
        v
    };
    if v.to_ascii_lowercase().starts_with("vehicles/") {
        v.to_string()
    } else {
        format!("Vehicles/{v}")
    }
}

fn walk(
    dir: &Path,
    rel: &str,
    seen: &mut std::collections::HashSet<String>,
    out: &mut Vec<(String, PathBuf)>,
) {
    for (name, is_dir) in omsi_cfg::vfs::list_dir(dir).unwrap_or_default() {
        let name = name.to_string_lossy().to_string();
        let r = format!("{rel}/{name}");
        if is_dir {
            walk(&dir.join(&name), &r, seen, out);
        } else if seen.insert(r.to_ascii_lowercase()) {
            out.push((r, dir.join(&name)));
        }
    }
}

/// Whether a vehicle's file is a texture worth maps: not its night and light maps, its
/// reflection pictures, nor the PBR maps it has.
fn is_vehicle_texture(rel: &str) -> bool {
    let l = rel.to_ascii_lowercase();
    let path = Path::new(&l);
    let ext_ok = path
        .extension()
        .is_some_and(|x| EXTS.contains(&x.to_string_lossy().as_ref()));
    let stem_ok = path
        .file_stem()
        .is_some_and(|s| pbr_gen::is_diffuse_name(&s.to_string_lossy()));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    // (masks, overlays and the pictures the displays write from: no surface of their own)
    let not_a_surface = [
        "envmap",
        "reflex",
        "mask",
        "bump",
        "alpha",
        "dreck",
        "_trans",
        "font",
        "matrix",
        "ibis",
        "textfeld",
        "linienliste",
    ]
    .iter()
    .any(|w| name.contains(w));
    ext_ok && stem_ok && !not_a_surface && !l.contains("/night/") && !l.contains("#low")
}

pub fn run(r: PbrRun) -> Result<()> {
    let (target, name) = Target::of(&r)?;
    let vehicle = matches!(target, Target::Vehicle(_));
    let out = match r.to {
        Some(t) => t.to_path_buf(),
        None => match omsi_cfg::content_dir() {
            Some(c) => c.join("Mods").join(format!("PBR - {name}")),
            None => bail!("no content folder to write the maps into: give --pbr-to"),
        },
    };
    let out = std::path::absolute(&out).unwrap_or(out);
    let install = std::path::absolute(r.install).unwrap_or_else(|_| r.install.to_path_buf());
    if out.starts_with(&install) {
        bail!(
            "{} is in the OMSI 2 installation, which is never written to",
            out.display()
        );
    }
    // (a run reads none of its own output: the game mounted the folder as a mod when it
    // started, and with --pbr-redo its files are about to go)
    for root in omsi_cfg::content_roots() {
        if root.starts_with(&out) {
            omsi_cfg::remove_content_root(&root);
        }
    }
    // (again from the start: only a folder an earlier run made, with its note in it)
    if r.redo && out.join(README).is_file() {
        std::fs::remove_dir_all(&out)?;
    }
    let ai = if r.classic {
        None
    } else {
        match ai::models_dir(r.models) {
            Some(dir) => match ai::Ai::load(&dir, r.upscale != Some(0), r.fine) {
                Ok(ai) => {
                    eprintln!(
                        "PBRify models from {}, run on {}{}",
                        dir.display(),
                        ai.device,
                        if ai.upscales_best() {
                            "; the textures are upscaled too, with the fine upscaler (slow)"
                        } else if ai.can_upscale() {
                            "; the textures are upscaled too"
                        } else {
                            ""
                        }
                    );
                    Some(AiRun {
                        ai: parking_lot::Mutex::new(ai),
                        upscale: r.upscale,
                        max_side: r.texture_size,
                    })
                }
                Err(e) => {
                    eprintln!(
                        "The PBRify models could not be loaded ({e:#}): the maps are made the classic way."
                    );
                    None
                }
            },
            None => {
                eprintln!(
                    "No PBRify models (a pbr-models folder, or --pbr-models): the maps are made the classic way."
                );
                None
            }
        }
    };
    let t0 = Instant::now();
    eprintln!("Listing the textures of {name}...");
    let todo: Vec<_> = target
        .textures()
        .into_iter()
        .filter(|(_, src, _)| !src.starts_with(&out))
        .collect();
    eprintln!(
        "{} textures ({} of them ground); making their maps into {}",
        todo.len(),
        todo.iter().filter(|t| t.2 == Kind::Ground).count(),
        out.display()
    );
    let readme = format!(
        "PBR maps for {} {name}, made by openOMSI (--pbr-map) from the textures on this \
         computer{}.\nThey are derived from the map's textures: do not pass them on without their \
         authors' permission.\nDelete this folder to take them out again.\n",
        if vehicle { "the vehicle" } else { "the map" },
        if ai.is_some() {
            " with Kim2091's PBRify models (CC0)"
        } else {
            ""
        }
    );
    // (first: a run stopped half way leaves a folder that is known as ours, to go on with
    // or to delete)
    std::fs::create_dir_all(&out)?;
    std::fs::write(out.join(README), readme)?;
    let n = Counts::default();
    let seen = AtomicUsize::new(0);
    let said = parking_lot::Mutex::new(Instant::now());
    todo.par_iter().for_each(|(rel, src, kind)| {
        let dir = Path::new(rel).parent().map_or(out.clone(), |p| out.join(p));
        one(src, &dir, &out, r.redo, r.opt, ai.as_ref(), *kind, &n);
        let k = seen.fetch_add(1, Ordering::Relaxed) + 1;
        let mut s = said.lock();
        if s.elapsed().as_secs() >= 2 {
            *s = Instant::now();
            eprintln!("  {k} of {}", todo.len());
        }
    });
    let c = |a: &AtomicUsize| a.load(Ordering::Relaxed);
    eprintln!(
        "Done in {:.0} s: {} textures got maps ({} of them upscaled; {:.0} MB in all), {} plain ones only a roughness, \
         {} have their author's maps, {} had ours already, {} could not be read.",
        t0.elapsed().as_secs_f64(),
        c(&n.made),
        c(&n.upscaled),
        n.bytes.load(Ordering::Relaxed) as f64 / 1e6,
        c(&n.plain),
        c(&n.authored),
        c(&n.done),
        c(&n.failed),
    );
    if out.starts_with(omsi_cfg::content_dir().unwrap_or_default().join("Mods")) {
        eprintln!("The game uses them from its next start (delete the folder to go back).");
    } else {
        eprintln!(
            "Put {} into the content folder's Mods to use them.",
            out.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_run_goes_on_from_what_it_made() {
        let d = std::env::temp_dir().join(format!("omsi-pbr-resume-{}", std::process::id()));
        let (src, out) = (d.join("wall.png"), d.join("out"));
        std::fs::create_dir_all(&d).unwrap();
        let noise = |x, y| image::Rgb([(x * 37 + y * 91) as u8, (x * y) as u8, 90]);
        image::RgbImage::from_fn(64, 64, noise).save(&src).unwrap();
        let run = || {
            let n = Counts::default();
            let opt = GenOptions::default();
            one(&src, &out, &out, false, opt, None, Kind::Object, &n);
            (n.made.into_inner(), n.done.into_inner())
        };
        assert_eq!(run(), (1, 0));
        assert_eq!(run(), (0, 1));
        // stopped before the last file: made again
        std::fs::remove_file(out.join("wall_orm.png")).unwrap();
        assert_eq!(run(), (1, 0));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn asphalt_is_smooth_and_laid_stones_are_not() {
        for n in ["2_strasse4i", "str_asphdrk_1line", "beton5", "Road_01"] {
            assert!(is_smooth(n), "{n}");
        }
        for n in [
            "kopfstein2",
            "str_Betonplatten",
            "gehweg2",
            "strasse_pflaster",
            "gras1",
        ] {
            assert!(!is_smooth(n), "{n}");
        }
    }

    #[test]
    fn a_texture_there_twice_is_made_once_from_its_dds() {
        let files = ["a/Wall.bmp", "a/wall.dds", "a/wall.1.bmp", "b/wall.tga"];
        let files = files.map(|f| (f.to_string(), PathBuf::from(f)));
        let kept: Vec<_> = one_per_name(files.to_vec())
            .into_iter()
            .map(|f| f.0)
            .collect();
        assert_eq!(kept, ["a/wall.dds", "a/wall.1.bmp", "b/wall.tga"]);
    }

    #[test]
    fn sidecars_go_with_an_upscaled_texture() {
        assert!(is_sidecar_of("str_kopfgr01", "str_kopfgr01.bmp.cfg"));
        assert!(is_sidecar_of("str_kopfgr01", "str_kopfgr01.bmp.surf"));
        assert!(is_sidecar_of("str_kopfgr01", "str_kopfgr01.cfg"));
        assert!(!is_sidecar_of("str_kopfgr01", "str_kopfgr01.surf"));
        assert!(!is_sidecar_of("str_kopfgr01", "str_kopfgr01_2.bmp.cfg"));
        assert!(!is_sidecar_of(
            "str_kopfgr01",
            "kopie von str_kopfgr01.bmp.surf"
        ));
        assert!(!is_sidecar_of("str", "str.a.b.cfg"));
    }

    fn is_surface_texture_(rel: &str) -> bool {
        is_surface_texture(rel, &["texture/noise_low.bmp".into()])
    }

    #[test]
    fn a_vehicle_is_named_by_its_folder_its_path_or_its_bus() {
        assert_eq!(vehicle_folder("MAN_SD200"), "Vehicles/MAN_SD200");
        assert_eq!(
            vehicle_folder("Vehicles\\MAN_SD200\\"),
            "Vehicles/MAN_SD200"
        );
        assert_eq!(
            vehicle_folder("Vehicles/MAN_SD200/MAN_SD80.bus"),
            "Vehicles/MAN_SD200"
        );
    }

    #[test]
    fn a_vehicles_lights_and_reflections_get_no_maps() {
        assert!(is_vehicle_texture(
            "Vehicles/MAN_SD200/Texture/sd200_aussen.bmp"
        ));
        assert!(!is_vehicle_texture(
            "Vehicles/MAN_SD200/Texture/sd200_aussen_LM.bmp"
        ));
        assert!(!is_vehicle_texture("Vehicles/MAN_SD200/Texture/envmap.bmp"));
        assert!(!is_vehicle_texture("Vehicles/MAN_SD200/Model/sd200.o3d"));
        assert!(!is_vehicle_texture(
            "Vehicles/MAN_SD200/Texture/Matrix_Ziel_font.bmp"
        ));
        assert!(!is_vehicle_texture(
            "Vehicles/MAN_SD200/Texture/SD80_fenstermaske02.bmp"
        ));
        assert!(!is_vehicle_texture(
            "Vehicles/MAN_SD200/Texture/SD77_LOD_env_alpha.bmp"
        ));
        assert!(keeps_its_texels("StrSchild_1"));
        assert!(!keeps_its_texels("str_kopfgr01"));
    }

    #[test]
    fn only_surfaces_get_maps() {
        assert!(is_surface_texture_("Sceneryobjects/Haus/texture/wand.dds"));
        assert!(is_surface_texture_("Splines/Strasse/texture/str_asph.bmp"));
        assert!(is_surface_texture_("maps/Grundorf/texture/gras.bmp"));
        assert!(!is_surface_texture_(
            "maps/Grundorf/texture/map/tile_0_0.bmp"
        ));
        assert!(!is_surface_texture_("maps/Grundorf/picture.jpg"));
        assert!(!is_surface_texture_("Vehicles/MAN/texture/body.dds"));
        assert!(!is_surface_texture_(
            "Sceneryobjects/Haus/texture/wand_n.dds"
        ));
        assert!(!is_surface_texture_("Sceneryobjects/Haus/model/haus.o3d"));
        assert!(!is_surface_texture_(
            "Sceneryobjects/Haus/texture/wand_#low.dds"
        ));
        assert!(!is_surface_texture_(
            "Sceneryobjects/Haus/texture/night/wand.dds"
        ));
        // the ground, named from the root, but not its detail texture
        assert!(is_surface_texture_("Texture/str_k_kopfstein.bmp"));
        assert!(!is_surface_texture_("Texture/noise_low.bmp"));
    }
}
