//! `--pbr-map <map>`: PBR maps for the textures of a map that have none - its objects, its
//! splines and its ground - and `--pbr-vehicle <folder>` for a vehicle's, made from each texture with the PBRify models (`ai`), else the classic way (`omsi_texture::pbr_gen`), into a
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
use parking_lot::Mutex;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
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
}

/// The note in a folder of maps, which marks it as one `--pbr-redo` may empty.
const README: &str = omsi_cfg::PBR_NOTE;

#[derive(Default)]
struct Counts {
    made: AtomicUsize,
    plain: AtomicUsize,
    authored: AtomicUsize,
    done: AtomicUsize,
    failed: AtomicUsize,
    /// The disk filled up: the run ends.
    disk_full: AtomicBool,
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

/// A map compressed as the graphics card takes it: as a `.png` it took four times the memory.
fn save(img: &omsi_texture::Image, to: &Path) -> Result<u64> {
    let dds = omsi_texture::dds::encode_map(img);
    std::fs::write(to, &dds)?;
    Ok(dds.len() as u64)
}

/// Whether a texture is lettering, a sign or a road marking by its name: flat paint. (With a
/// relief, the stripes of a sheet of markings slid into each other: a white line along a lane.)
fn is_sign(name: &str) -> bool {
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
        "markier",
        "marking",
    ]
    .iter()
    .any(|w| n.contains(w))
}

/// What a texture is on, which sets its relief and its maps' size.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// A road, a path, the grass: the full relief, with a height map.
    Ground,
    /// A building's facade is a photograph: its windows, cornices and the shadows painted in
    /// are no dents of the wall, and at full depth (as a road's cobbles get) the low sun
    /// turned London's stone fronts into crumpled, gritty sheets. Objects get a light relief.
    Object,
    /// A vehicle keeps its own shape: its panels and stickers are no relief, it only gets
    /// its roughness.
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

/// Whether a run made `src`'s maps in `dir` already: its packed map is written last.
fn is_made(src: &Path, dir: &Path) -> bool {
    let stem = src.file_stem().unwrap_or_default().to_string_lossy();
    ["orm", "ormh"]
        .iter()
        .any(|s| dir.join(format!("{stem}_{s}.dds")).is_file())
}

/// The maps of one texture into `dir`.
fn make(
    src: &Path,
    dir: &Path,
    opt: GenOptions,
    ai: Option<&Mutex<ai::Ai>>,
    kind: Kind,
) -> Result<Option<(u64, bool)>> {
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
        // (an object is seen from further away than the ground, and there are many more)
        max_side: if kind == Kind::Object {
            opt.max_side / 2
        } else {
            opt.max_side
        },
    };
    let Some(mut g) = pbr_gen::generate(&img, surface, opt) else {
        return Ok(None);
    };
    // a sign is a flat painted plate: its border and grime are no dents (the give-way signs
    // came out crumpled), so it gets no relief and the roughness of paint
    let sign = is_sign(&stem);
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
    let mut height = None;
    if let Some(a) = ai.filter(|_| !sign) {
        // the maps at the size the classic ones have (`max_side`)
        let small = omsi_texture::pbr_gen::capped(img.clone(), opt.max_side.max(16));
        let planes =
            ai::Planes::from_rgba(&small.rgba, small.width as usize, small.height as usize);
        let (normal, rough, heights) = {
            let mut m = a.lock();
            let heights = if kind == Kind::Ground {
                m.height(&planes)?
            } else {
                None
            };
            (m.normal(&planes)?, m.roughness(&planes)?, heights)
        };
        // (laid stones: joints a centimetre down)
        let gain = if is_smooth(&stem) { 3.0 } else { 6.0 };
        height = heights.map(|hm| {
            pbr_gen::refine_height(&hm, small.width as usize, small.height as usize, gain)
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
    }
    std::fs::create_dir_all(dir)?;
    let mut bytes = 0;
    if let Some(nm) = &g.normal {
        bytes += save(nm, &dir.join(format!("{stem}_nn.dds")))?;
    }
    // (last and whole: a run stopped before it makes this texture again, see `is_made`)
    let mut suffix = "orm";
    if let Some(h) = height.filter(|h| h.len() * 4 == g.orm.rgba.len()) {
        for (p, h) in g.orm.rgba.chunks_exact_mut(4).zip(h) {
            p[3] = h;
        }
        suffix = "ormh";
    }
    let part = dir.join(format!("{stem}_orm.part"));
    bytes += save(&g.orm, &part)?;
    std::fs::rename(&part, dir.join(format!("{stem}_{suffix}.dds")))?;
    Ok(Some((bytes, g.normal.is_some())))
}

/// Bytes the maps of `todo` take at most: two of a byte a texel, with their mip chains.
fn space_for(todo: &[(String, PathBuf, Kind)], side: u32) -> u64 {
    let of = |kind: &Kind| {
        let side = u64::from(if *kind == Kind::Object {
            side / 2
        } else {
            side
        });
        side * side * 8 / 3
    };
    todo.iter().map(|t| of(&t.2)).sum()
}

/// Whether a run that ended did its work: not with a full disk, nor when most textures failed
/// (a lost graphics card fails every one after it).
fn verdict(n: &Counts) -> Result<()> {
    let c = |a: &AtomicUsize| a.load(Ordering::Relaxed);
    if n.disk_full.load(Ordering::Relaxed) {
        bail!("the disk is full: make room and start again to go on");
    }
    let (failed, good) = (c(&n.failed), c(&n.made) + c(&n.plain) + c(&n.done));
    if failed > good + c(&n.authored) {
        bail!("{failed} textures failed, only {good} have maps: start again to go on");
    }
    Ok(())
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
    ai: Option<&Mutex<ai::Ai>>,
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
        Ok(Some((bytes, relief))) => {
            n.bytes.fetch_add(bytes, Ordering::Relaxed);
            if relief { &n.made } else { &n.plain }.fetch_add(1, Ordering::Relaxed);
        }
        Ok(None) => {
            n.plain.fetch_add(1, Ordering::Relaxed);
        }
        Err(e) => {
            log::warn!("{}: {e}", src.display());
            let io = e.downcast_ref::<std::io::Error>();
            if io.is_some_and(|e| e.kind() == std::io::ErrorKind::StorageFull) {
                n.disk_full.store(true, Ordering::Relaxed);
            }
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

/// The folder in `out` for the maps of the texture `rel`.
fn folder_of(out: &Path, rel: &str) -> PathBuf {
    Path::new(rel)
        .parent()
        .map_or(out.to_path_buf(), |p| out.join(p))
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
            Some(dir) => match ai::Ai::load(&dir) {
                Ok(ai) => {
                    eprintln!("PBRify models from {}, run on {}", dir.display(), ai.device);
                    Some(Mutex::new(ai))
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
    let mut left = todo.clone();
    left.retain(|(rel, src, _)| !is_made(src, &folder_of(&out, rel)));
    let need = space_for(&left, r.opt.max_side);
    if let Some(free) = omsi_cfg::disk_space::free_space(&out).filter(|f| *f < need) {
        bail!(
            "not enough disk space: the maps can take {} MB, {} MB are free",
            need / 1_000_000,
            free / 1_000_000
        );
    }
    std::fs::write(out.join(README), readme)?;
    let n = Counts::default();
    let seen = AtomicUsize::new(0);
    let said = Mutex::new(Instant::now());
    todo.par_iter().for_each(|(rel, src, kind)| {
        if n.disk_full.load(Ordering::Relaxed) {
            return;
        }
        one(
            src,
            &folder_of(&out, rel),
            &out,
            r.redo,
            r.opt,
            ai.as_ref(),
            *kind,
            &n,
        );
        let k = seen.fetch_add(1, Ordering::Relaxed) + 1;
        let mut s = said.lock();
        if s.elapsed().as_secs() >= 2 {
            *s = Instant::now();
            eprintln!("  {k} of {}", todo.len());
        }
    });
    verdict(&n)?;
    let c = |a: &AtomicUsize| a.load(Ordering::Relaxed);
    eprintln!(
        "Done in {:.0} s: {} textures got maps ({:.0} MB in all), {} plain ones only a roughness, \
         {} have their author's maps, {} had ours already, {} could not be read.",
        t0.elapsed().as_secs_f64(),
        c(&n.made),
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
        std::fs::remove_file(out.join("wall_orm.dds")).unwrap();
        assert_eq!(run(), (1, 0));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_run_that_mostly_failed_is_no_success() {
        let run = |made: usize, failed: usize, disk_full: bool| {
            verdict(&Counts {
                made: made.into(),
                failed: failed.into(),
                disk_full: disk_full.into(),
                ..Default::default()
            })
        };
        assert!(run(100, 3, false).is_ok());
        assert!(run(3, 100, false).is_err());
        assert!(run(100, 1, true).is_err());
        let one = |kind| [(String::new(), PathBuf::new(), kind)];
        assert_eq!(space_for(&one(Kind::Ground), 512), 512 * 512 * 8 / 3);
        assert_eq!(space_for(&one(Kind::Object), 512), 256 * 256 * 8 / 3);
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
        assert!(is_sign("StrSchild_1") && is_sign("2_markierungen"));
        assert!(!is_sign("str_kopfgr01"));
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
