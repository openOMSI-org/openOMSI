//! Decode the vertex layout used by the v1 importer. 0x79 is an animation
//! origin in model space. Applying it to the geometry would move it twice.
use super::*;
#[derive(Default, Clone)]
pub struct Material {
    pub tex: String,
    pub diffuse: [f32; 4],
}
#[derive(Default)]
pub struct Geometry {
    pub vertices: Vec<[f32; 8]>,
    pub indices: BTreeMap<u16, Vec<u32>>,
    pub materials: Vec<Material>,
    pub pivot: Point,
    pub axis: Point,
    pub mirrored: bool,
    pub bounds: [Point; 2],
}
struct Bytes<'a>(&'a [u8]);
impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).ok_or("O3D 数据不完整")?;
        self.0 = b;
        Ok(a)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn word(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn int(&mut self, wide: bool) -> Result<u32> {
        if wide {
            Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
        } else {
            Ok(self.word()? as u32)
        }
    }
    fn float(&mut self) -> Result<f32> {
        let x = f32::from_le_bytes(self.take(4)?.try_into().unwrap());
        Ok(if x.is_finite() { x } else { 0. })
    }
}
fn vertex_layout(v: &mut [f32; 8], s: u64) {
    if s < 1000 {
        v.swap(0, 1)
    } else if s < 3000 {
        v.swap(0, 2)
    } else if s > 7000 {
        v.swap(1, 2)
    }
    for (i, d) in [4, 6, 7].into_iter().enumerate() {
        if s.is_multiple_of(d) {
            v[i + 3] *= -1.
        }
    }
    if s < 600 {
        v.swap(4, 5)
    } else if s > 4500 {
        v.swap(3, 4)
    }
    if s.is_multiple_of(5) {
        v[6] = (v[6] as f64 - ((s % 100).pow(2) as f64 / 10000.)) as f32
    }
    if s.is_multiple_of(3) {
        v[7] = (v[7] as f64 - ((s % 50).pow(2) as f64 / 2500.)) as f32
    }
}
pub fn parse(data: &[u8]) -> Result<Geometry> {
    let mut r = Bytes(data);
    if r.word()? != 0x1984 {
        return Err("无效的 O3D 文件".into());
    }
    let version = r.byte()?;
    let wide = version >= 3;
    let flags = if wide { r.byte()? } else { 0 };
    let long = flags & 1 != 0;
    let alt = flags & 2 != 0;
    let key = if version >= 4 { r.int(true)? } else { u32::MAX };
    let mut state =
        (key as u64 + version.saturating_sub(4) as u64 + if alt { 381 } else { 0 }) % 65000;
    let mut g = Geometry {
        axis: [0., 1., 0.],
        bounds: [[f32::MAX; 3], [f32::MIN; 3]],
        ..Default::default()
    };
    while !r.0.is_empty() {
        match r.byte()? {
            0x17 => {
                let n = r.int(wide)? as usize;
                let mut raw = Bytes(r.take(n * 32)?);
                g.vertices.reserve(n);
                let mut fb = 0;
                for _ in 0..n {
                    let mut v = [0.; 8];
                    for a in &mut v {
                        *a = raw.float()?
                    }
                    if key != u32::MAX {
                        if key == 0 {
                            state = if alt { 304 } else { 0 }
                        }
                        state = ((state + fb) * (n as u64 % 65000)) % 8000;
                        fb = ((v[0] as f64).fract()
                            * (v[1] as f64).fract()
                            * (v[2] as f64).fract()
                            * 600.)
                            .abs() as u64
                            % 256;
                        vertex_layout(&mut v, state);
                    }
                    v[2] *= -1.;
                    v[5] *= -1.;
                    v[7] = 1. - v[7];
                    for (i, &value) in v[..3].iter().enumerate() {
                        g.bounds[0][i] = g.bounds[0][i].min(value);
                        g.bounds[1][i] = g.bounds[1][i].max(value);
                    }
                    g.vertices.push(v)
                }
            }
            0x49 => {
                for _ in 0..r.int(wide)? {
                    let (a, b, c, m) = (r.int(long)?, r.int(long)?, r.int(long)?, r.word()?);
                    if a != b && b != c && c != a && (a.max(b).max(c) as usize) < g.vertices.len() {
                        g.indices.entry(m).or_default().extend([a, c, b]);
                    }
                }
            }
            0x26 => {
                for _ in 0..r.word()? {
                    let mut d = [0.; 4];
                    for a in &mut d {
                        *a = r.float()?
                    }
                    r.take(28)?;
                    let n = r.byte()? as usize;
                    let tex = decode(r.take(n)?).trim_matches(['\0', ' ']).to_owned();
                    if !tex.is_empty() && d.iter().all(|a| a.abs() < 0.001) {
                        d = [1.; 4]
                    }
                    g.materials.push(Material { tex, diffuse: d })
                }
            }
            0x79 => {
                let mut m = [0.; 16];
                for a in &mut m {
                    *a = r.float()?
                }
                g.pivot = [m[12], m[13], -m[14]];
                g.axis = [m[0], m[1], -m[2]];
                // Preserve the handedness of the complete exported basis.
                // Mirrored linkages can have identical local X vectors.
                let det = m[0] * (m[5] * m[10] - m[6] * m[9]) - m[1] * (m[4] * m[10] - m[6] * m[8])
                    + m[2] * (m[4] * m[9] - m[5] * m[8]);
                g.mirrored = det < 0.;
            }
            0x54 => {
                for _ in 0..r.word()? {
                    let n = r.byte()? as usize;
                    r.take(n)?;
                    let n = r.word()? as usize;
                    r.take(n * if long { 8 } else { 6 })?;
                }
            }
            _ => continue,
        }
    }
    Ok(g)
}
#[test]
fn coordinates() {
    let mut raw = vec![132, 25, 1, 23, 3, 0];
    for x in 0..3 {
        raw.extend_from_slice(bytemuck::cast_slice(&[
            x as f32, 1., 2., 0., 0., 1., 0., 0.25,
        ]))
    }
    raw.extend([73, 1, 0, 0, 0, 1, 0, 2, 0, 0, 0]);
    let g = parse(&raw).unwrap();
    assert_eq!(g.indices[&0], [0, 2, 1]);
    assert_eq!(g.vertices[0], [0., 1., -2., 0., 0., -1., 0., 0.75]);
    assert!(parse(&raw[..raw.len() - 1]).is_err());
}
