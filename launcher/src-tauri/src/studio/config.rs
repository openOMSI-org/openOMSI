use super::*;
use super::{cti::Catalog, osc::Program, texture::Lookup};

#[derive(Default, Clone, Copy, Serialize)]
pub struct CameraView {
    pub pos: Point,
    pub fov: f32,
    pub yaw: f32,
    pub pitch: f32,
}
#[derive(Default, Serialize)]
pub struct Bus {
    pub file: String,
    pub maker: String,
    pub model: String,
    pub paint: String,
    pub trailer: String,
    pub driver: Option<Point>,
    pub driver_view: Option<CameraView>,
    pub pax: Option<Point>,
    #[serde(skip)]
    pub front: Option<Point>,
    #[serde(skip)]
    pub back: Option<Point>,
    #[serde(skip)]
    pub cfg: PathBuf,
    #[serde(skip)]
    pub dir: PathBuf,
    #[serde(skip)]
    pub refs: Vec<(String, PathBuf)>,
}
impl Bus {
    pub fn parse(root: &Path, path: &Path) -> Result<Self> {
        let txt = read(path)?;
        let a: Vec<_> = txt.lines().collect();
        let dir = path.parent().ok_or("无效车辆目录")?;
        let mut b = Bus {
            dir: dir.into(),
            file: path
                .strip_prefix(root)
                .map_err(|_| "车辆路径无效")?
                .to_string_lossy()
                .replace('\\', "/"),
            ..Default::default()
        };
        let mut drivers = Vec::<CameraView>::new();
        let mut paxes = Vec::<Point>::new();
        let mut primary = 0;
        for (i, s) in a.iter().enumerate() {
            let x = at(&a, i + 1);
            let tag = s.trim().to_ascii_lowercase();
            match tag.as_str() {
                "[friendlyname]" => {
                    b.maker = x.into();
                    b.model = at(&a, i + 2).into();
                    b.paint = at(&a, i + 3).into()
                }
                "[model]" => b.cfg = dir.join(x),
                "[couple_back]" => b.trailer = x.into(),
                "[coupling_back]" => b.back = Some(coord(&a, i + 1)),
                "[coupling_front]" => b.front = Some(coord(&a, i + 1)),
                "[add_camera_driver]" => {
                    let pos = coord(&a, i + 1);
                    let raw_fov = num(at(&a, i + 5)) as f32;
                    let fov = if raw_fov > 10.0 {
                        raw_fov.clamp(42.0, 78.0)
                    } else {
                        58.0
                    };
                    let yaw = num(at(&a, i + 6)) as f32;
                    let pitch = (num(at(&a, i + 7)) as f32).clamp(-60.0, 60.0);
                    drivers.push(CameraView {
                        pos,
                        fov,
                        yaw,
                        pitch,
                    });
                }
                "[set_camera_std]" => primary = num(x) as usize,
                "[add_camera_pax]" => paxes.push(coord(&a, i + 1)),
                "[varnamelist]" | "[script]" | "[constfile]" => {
                    for f in a.iter().skip(i + 2).take(num(x) as usize) {
                        b.refs.push((tag.clone(), dir.join(f.trim())))
                    }
                }
                _ => {}
            }
        }
        b.driver_view = drivers.get(primary).or_else(|| drivers.first()).copied();
        b.driver = b.driver_view.map(|v| v.pos);
        // Prefer an actual in-cabin passenger camera over exterior spotter cameras
        b.pax = paxes
            .iter()
            .copied()
            .find(|p| p[0].abs() <= 1.35 && p[2].abs() <= 6.8 && p[1] >= 1.1 && p[1] <= 3.3)
            .or_else(|| paxes.first().copied());
        if b.cfg.as_os_str().is_empty() {
            return Err("未指定车辆模型".into());
        }
        if b.maker.is_empty() {
            b.maker = dir
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .replace('_', " ")
        }
        if b.model.is_empty() {
            b.model = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .replace('_', " ")
        }
        Ok(b)
    }
}
#[derive(Default)]
pub struct Part {
    pub program: Program,
    pub lookup: Lookup,
    pub sizes: Vec<[u32; 2]>,
    pub text_displays: Vec<Option<TextDisplay>>,
}
pub struct TextDisplay {
    pub destination: bool,
    pub font: String,
    pub size: [u32; 2],
    pub color: [u8; 4],
}
#[derive(Default, Clone)]
pub struct Hint {
    pub alpha: i32,
    pub two_sided: bool,
    pub no_z: bool,
    pub clamp: bool,
    pub text: Option<usize>,
    pub trans: String,
    pub scale: String,
    pub script: Option<usize>,
    pub direct: bool,
    pub color: Option<[f32; 4]>,
    pub lights: Vec<(String, String)>,
    pub change: String,
    pub swaps: Vec<(String, String)>,
}
pub struct Condition {
    pub var: String,
    pub lo: f64,
    pub hi: Option<f64>,
    pub neg: bool,
}
#[derive(Default, Serialize)]
pub struct Motion {
    pub pivot: Point,
    pub angles: Point,
    pub local: bool,
    pub variable: String,
    pub rotate: bool,
    pub amount: f64,
    pub curve: Vec<[f64; 2]>,
}
// The transform belongs to the whole [newanim] block. Some buses put
// origin_rot_z after the translation distance, others before anim_trans.
fn animation(block: &[&str]) -> Option<Motion> {
    let mut m = Motion::default();
    for (i, line) in block.iter().enumerate() {
        let arg = at(block, i + 1);
        let tag = line.to_ascii_lowercase();
        match tag.as_str() {
            "origin_from_mesh" => m.local = true,
            "origin_trans" => m.pivot = coord(block, i + 1),
            "origin_rot_x" => m.angles[0] = num(arg) as f32,
            "origin_rot_y" => m.angles[1] = num(arg) as f32,
            "origin_rot_z" => m.angles[2] = num(arg) as f32,
            "anim_rot" | "anim_trans" => {
                m.variable = arg.to_lowercase();
                m.rotate = tag == "anim_rot";
                m.amount = num(at(block, i + 2));
            }
            _ => {}
        }
    }
    (!m.variable.is_empty()).then_some(m)
}

#[test]
fn sliding_axis_after_distance() {
    let m = animation(&[
        "anim_trans",
        "Door2_positiony",
        "-0.6",
        "origin_rot_z",
        "90",
    ])
    .unwrap();
    assert_eq!(m.angles, [0., 0., 90.]);
    assert!(!m.rotate && !m.local);
    assert_eq!(m.amount, -0.6);
    assert_eq!(m.variable, "door2_positiony");
}
#[derive(Clone, Debug)]
pub struct CompactTri {
    pub center: Point,
    pub lo: Point,
    pub hi: Point,
    pub normal: Point,
    pub area: f32,
    pub mat_hash: u64,
    pub exact_hash: u64,
    pub ext: bool,
    pub scale: String,
    pub script: bool,
}
#[derive(Default)]
pub struct Mesh {
    pub path: PathBuf,
    pub file: String,
    pub part: usize,
    pub offset: Point,
    pub vp: i32,
    pub ext_illum: Option<bool>,
    pub lod: Option<f64>,
    pub shadow: bool,
    pub ident: String,
    pub parent: String,
    pub motions: Vec<Motion>,
    pub visible: Vec<Vec<Condition>>,
    pub hints: HashMap<(String, usize), Hint>,
    pub bounds: [Point; 2],
    pub display: bool,
    pub area: f32,
    pub ext_shell_area: f32,
    pub int_face_area: f32,
    pub tris: Vec<CompactTri>,
    pub sub_scales: Vec<String>,
    pub has_opaque_sub: bool,
}
impl Mesh {
    pub fn shown(&self, env: &Env) -> bool {
        self.visible.is_empty()
            || self.visible.iter().any(|g| {
                g.iter().all(|c| {
                    let v = *env.get(&c.var).unwrap_or(&0.);
                    c.neg
                        != c.hi
                            .map_or((v - c.lo).abs() < 0.5, |hi| v >= c.lo && v <= hi)
                })
            })
    }
}
pub fn load(
    root: &Path,
    bus: &Bus,
    (idx, offset): (usize, Point),
    catalog: &mut Catalog,
    meshes: &mut Vec<Mesh>,
    lights: &mut Vec<Value>,
    warnings: &mut Vec<String>,
) -> Result<Part> {
    let mut part = Part::default();
    let base = bus.cfg.parent().ok_or("缺少模型目录")?;
    part.lookup.roots = vec![
        bus.dir.join("Texture"),
        base.into(),
        bus.dir.clone(),
        root.join("Texture"),
    ];
    let txt = read(&bus.cfg)?;
    let a: Vec<_> = txt.lines().map(str::trim).collect();
    let mut lod: Option<f64> = None;
    let mut max_lod = f64::MIN;
    let mut all = Vec::<Mesh>::new();
    let mut active = false;
    let mut mat_key: Option<(String, usize)> = None;
    let mut after_envmap = false;
    let mut or = false;
    let mut pixels = 0u64;
    for (i, s) in a.iter().enumerate() {
        let tag = s.to_ascii_lowercase();
        let arg = |n: usize| at(&a, i + n);
        let val = |n| num(arg(n));
        let (x, y, z) = (arg(1), arg(2), arg(3));
        match tag.as_str() {
            "[ctc]" => {
                if !y.is_empty()
                    && let Some(d) = inside(&bus.dir, &bus.dir.join(y))
                    && d.is_dir()
                {
                    catalog.scan(&d)
                }
            }
            "[ctctexture]" => {
                part.lookup.ctc.insert(basename(y), x.to_lowercase());
            }
            // Text textures have their own index space. Keep non-display slots
            // (number plates, IBIS, etc.) so useTextTexture indices stay valid.
            "[texttexture]" | "[texttexture_enh]" => {
                let name = x.to_ascii_lowercase();
                let display = if matches!(name.as_str(), "matrix_nr" | "matrix_terminus") {
                    let size = [
                        (val(3) as u32).clamp(1, 4096),
                        (val(4) as u32).clamp(1, 4096),
                    ];
                    pixels += size[0] as u64 * size[1] as u64;
                    if pixels > 32_000_000 {
                        return Err("脚本画布超出容量".into());
                    }
                    Some(TextDisplay {
                        destination: name == "matrix_terminus",
                        font: y.to_string(),
                        size,
                        color: [val(6) as u8, val(7) as u8, val(8) as u8, 0],
                    })
                } else {
                    None
                };
                part.text_displays.push(display);
            }
            "[scripttexture]" => {
                let size = [
                    (val(1) as u32).clamp(1, 4096),
                    (val(2) as u32).clamp(1, 4096),
                ];
                pixels += size[0] as u64 * size[1] as u64;
                if pixels > 32_000_000 {
                    return Err("脚本画布超出容量".into());
                }
                part.sizes.push(size);
            }
            "[lod]" => {
                lod = Some(val(1));
                max_lod = max_lod.max(val(1));
                active = false
            }
            "[mesh]" => {
                mat_key = None;
                after_envmap = false;
                or = false;
                active = false;
                let file = x.replace('\\', "/");
                if file.to_ascii_lowercase().ends_with(".o3d")
                    && !has(&file.to_lowercase(), "dum_gelenk|/dummy/|dummy/")
                {
                    let path = [base.join(x), bus.dir.join("Model").join(x), bus.dir.join(x)]
                        .into_iter()
                        .find(|p| p.is_file());
                    if let Some(path) = path {
                        all.push(Mesh {
                            file,
                            path,
                            part: idx,
                            offset,
                            lod,
                            ..Default::default()
                        });
                        active = true
                    } else {
                        warnings.push(format!("缺少模型 {x}"))
                    }
                }
            }
            "[light_enh_2]" => {
                let mut p = coord(&a, i + 1);
                for k in 0..3 {
                    p[k] += offset[k]
                }
                lights.push(json!({"p":p,"color":[val(12),val(13),val(14)],"size":val(15),"key":arg(18).to_lowercase(),"part":idx,"dir":coord(&a,i+4)}));
            }
            _ if active => {
                let m = all.last_mut().unwrap();
                match tag.as_str() {
                    "[viewpoint]" => m.vp = val(1) as i32,
                    "[illumination_interior]" => {
                        let vals: Vec<i32> = (1..=4)
                            .filter_map(|k| arg(k).parse::<f64>().ok().map(|v| v.round() as i32))
                            .collect();
                        if !vals.is_empty() {
                            m.ext_illum = Some(vals.iter().all(|&v| v < 0));
                        }
                    }
                    "[isshadow]" => m.shadow = true,
                    "[mesh_ident]" => m.ident = x.to_lowercase(),
                    "[animparent]" => m.parent = x.to_lowercase(),
                    "[newanim]" => {
                        let tail = &a[i + 1..];
                        let end = tail
                            .iter()
                            .position(|l| l.starts_with('['))
                            .unwrap_or(tail.len());
                        if let Some(anim) = animation(&tail[..end]) {
                            m.motions.push(anim);
                        }
                    }
                    "||" => or = true,
                    "[visible]" | "[visible_range]" => {
                        let c = Condition {
                            var: x.trim_end_matches('!').trim().to_lowercase(),
                            lo: val(2),
                            hi: (tag == "[visible_range]").then(|| val(3)),
                            neg: x.ends_with('!'),
                        };
                        if or || m.visible.is_empty() {
                            m.visible.push(vec![]);
                            or = false
                        } else if c.hi.is_none()
                            && !c.neg
                            && m.visible.len() == 1
                            && m.visible[0].iter().all(|c| c.hi.is_none() && !c.neg)
                        {
                            m.visible[0].clear()
                        }
                        m.visible.last_mut().unwrap().push(c);
                    }
                    "[matl]" | "[matl_change]" => {
                        let occ = val(2).max(0.) as usize;
                        let key = (basename(x), occ);
                        after_envmap = false;
                        let h = m.hints.entry(key.clone()).or_default();
                        h.change = if tag == "[matl_change]" {
                            z.to_lowercase()
                        } else {
                            String::new()
                        };
                        mat_key = Some(key);
                    }
                    _ if mat_key.is_some() && tag.starts_with('[') => {
                        let key = mat_key.as_ref().unwrap();
                        let h = m.hints.get_mut(key).unwrap();
                        match tag.as_str() {
                            "[matl_envmap]" => after_envmap = true,
                            "[matl_item]" => after_envmap = false,
                            "[matl_alpha]" => {
                                after_envmap = false;
                                h.alpha = val(1) as i32;
                            }
                            "[matl_nocull]" | "[matl_twosided]" => h.two_sided = true,
                            "[matl_nozwrite]" => h.no_z = true,
                            "[matl_texadress_clamp]" | "[matl_texaddress_clamp]" => h.clamp = true,
                            "[usetexttexture]" => h.text = Some(val(1) as usize),
                            "[alphascale]" => {
                                // [alphascale] right after [matl_envmap] (e.g. Envir_Brightness) scales
                                // reflection intensity, NOT mesh opacity.
                                let v = x.to_lowercase();
                                if !after_envmap
                                    && !v.is_empty()
                                    && !v.starts_with('[')
                                    && !has(&v, "envir_brightness|envmap")
                                {
                                    h.scale = v;
                                }
                                after_envmap = false;
                            }
                            "[matl_allcolor]" => {
                                h.color = Some([
                                    val(1) as f32,
                                    val(2) as f32,
                                    val(3) as f32,
                                    val(4) as f32,
                                ])
                            }
                            "[matl_transmap]" if x.to_lowercase().starts_with("\\s:") => {
                                h.script = Some(num(&x[3..]) as usize)
                            }
                            // Stock MAN bodies leave this argument blank or put a divider
                            // directly below it. A bogus mask disables depth writes on the hull.
                            "[matl_transmap]"
                                if !x.is_empty()
                                    && !x.starts_with('[')
                                    && (matches!(
                                        x.rsplit_once('.')
                                            .map(|(_, ext)| ext.to_ascii_lowercase())
                                            .as_deref(),
                                        Some("dds" | "tga" | "bmp" | "png" | "jpg" | "jpeg")
                                    ) || (x.chars().any(char::is_alphanumeric)
                                        && part
                                            .lookup
                                            .roots
                                            .iter()
                                            .any(|dir| texture::find(dir, x).is_some()))) =>
                            {
                                h.trans = x.into()
                            }
                            "[usescripttexture]" => {
                                h.script = Some(val(1) as usize);
                                h.direct = true
                            }
                            "[matl_lightmap]" => h.lights.push((y.to_lowercase(), x.into())),
                            "[matl_nightmap]" => h.lights.push((h.change.clone(), x.into())),
                            "[matl_texchange]" => h.swaps.push((h.change.clone(), x.into())),
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    finish_part(bus, part, catalog, all, meshes, max_lod)
}

fn finish_part(
    bus: &Bus,
    mut part: Part,
    catalog: &mut Catalog,
    all: Vec<Mesh>,
    meshes: &mut Vec<Mesh>,
    max_lod: f64,
) -> Result<Part> {
    for (kind, file) in &bus.refs {
        if let Ok(text) = read(file) {
            match kind.as_str() {
                "[script]" => part.program.compile(&text),
                "[constfile]" => part.program.constants(&text),
                _ => {
                    for s in text.lines().map(str::trim) {
                        let k = s.to_lowercase();
                        if !k.contains(char::is_whitespace) && cti::candidate(&k) {
                            catalog.var(s);
                        }
                    }
                }
            }
        }
    }
    for mut m in all
        .into_iter()
        .filter(|m| !m.shadow && m.vp != 4 && m.lod.is_none_or(|l| l == max_lod))
    {
        for hint in m.hints.values_mut() {
            if let Some(i) = hint.text
                && part.text_displays.get(i).is_some_and(Option::is_some)
            {
                hint.script = Some(part.sizes.len() + i);
                hint.direct = true;
            }
        }
        m.motions.retain(|a| {
            has(&a.variable, "door|tuer|tür")
                && a.variable.chars().any(|c| c.is_ascii_digit())
                && !has(
                    &a.variable,
                    "taster|heiz|heater|nothahn|button|indicator|sw_|_sw|sperre",
                )
                || a.variable == "door_all"
        });
        for a in &mut m.motions {
            if let Some(c) = part
                .program
                .drivers
                .get(&a.variable)
                .and_then(|name| part.program.curves.get(name))
            {
                a.curve = c.clone()
            }
        }
        meshes.push(m)
    }
    Ok(part)
}
