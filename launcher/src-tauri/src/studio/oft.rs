use super::*;
use image::{Rgba, RgbaImage};
#[derive(Default)]
pub struct Registry {
    fonts: Vec<Font>,
    ids: HashMap<String, usize>,
    paths: HashMap<String, PathBuf>,
    scanned: bool,
    dir: PathBuf,
}
#[derive(Default)]
pub struct Font {
    height: i32,
    gap: i32,
    chars: HashMap<char, [i32; 3]>,
    color: RgbaImage,
    alpha: RgbaImage,
    use_alpha: bool,
}
impl Registry {
    pub fn new(root: &Path, local: &Path) -> Self {
        let mut r = Self {
            dir: vfs::without_links(|| omsi_cfg::resolve_path(root, "Fonts")),
            ..Default::default()
        };
        for dir in [
            &r.dir,
            &vfs::without_links(|| omsi_cfg::resolve_path(local, "Fonts")),
        ] {
            walk(dir, 4, &mut |p| {
                if ext(&p) == "oft" {
                    r.paths
                        .insert(p.file_stem().unwrap().to_string_lossy().to_lowercase(), p);
                }
            });
        }
        r
    }
    pub fn get(&self, id: usize) -> Option<&Font> {
        self.fonts.get(id.checked_sub(1)?)
    }
    pub fn id(&mut self, name: &str) -> i32 {
        let key = name.trim().to_lowercase();
        if key.is_empty() {
            return -1;
        }
        if let Some(i) = self.ids.get(&key) {
            return *i as i32;
        }
        if !self.paths.contains_key(&key) && !self.scanned {
            self.scanned = true;
            for p in self.paths.values().cloned().collect::<Vec<_>>() {
                if let Ok(txt) = read(&p) {
                    let mut it = txt.lines();
                    while let Some(line) = it.next() {
                        if line.trim().eq_ignore_ascii_case("[newfont]") {
                            self.paths
                                .insert(it.next().unwrap_or("").trim().to_lowercase(), p.clone());
                        }
                    }
                }
            }
        }
        let Some(p) = self.paths.get(&key) else {
            return -1;
        };
        let Ok(txt) = read(p) else { return -1 };
        let lines: Vec<_> = txt.lines().collect();
        let mut current = None;
        for (i, tag) in lines.iter().enumerate() {
            let arg = |n: usize| at(&lines, i + n);
            let int = |n| num(arg(n)) as i32;
            if tag.trim().eq_ignore_ascii_case("[newfont]") {
                let find = |s: &str| {
                    texture::find(p.parent()?, s)
                        .or_else(|| texture::find(&self.dir, s))
                        .and_then(|p| texture::load(&p))
                };
                let c = find(arg(2));
                let a = if arg(3) == arg(2) { None } else { find(arg(3)) };
                let Some(color) = c.or_else(|| a.clone()) else {
                    continue;
                };
                let alpha = a.unwrap_or_else(|| color.clone());
                let use_alpha = alpha.pixels().any(|p| p[3] < 250);
                self.fonts.push(Font {
                    height: int(4).clamp(1, 512),
                    gap: int(5),
                    color,
                    alpha,
                    use_alpha,
                    ..Default::default()
                });
                self.ids.insert(arg(1).to_lowercase(), self.fonts.len());
                current = Some(self.fonts.len() - 1);
            } else if tag.trim().eq_ignore_ascii_case("[char]")
                && let Some(k) = current
            {
                self.fonts[k].chars.insert(
                    arg(1).chars().next().unwrap_or(' '),
                    [int(2), int(3), int(4)],
                );
            }
        }
        if let Some(k) = current {
            *self.ids.entry(key).or_insert(k + 1) as i32
        } else {
            -1
        }
    }
}
impl Font {
    pub fn draw_centered(&self, img: &mut RgbaImage, text: &str, ink: [u8; 4]) {
        let x = (img.width() as i32 - self.len(text)) / 2;
        let y = (img.height() as i32 - self.height) / 2;
        self.draw(img, (x, y), text, ink, 2, 0);
    }
    fn glyph(&self, c: char) -> [i32; 3] {
        [c, c.to_ascii_uppercase(), c.to_ascii_lowercase(), ' ']
            .iter()
            .find_map(|x| self.chars.get(x))
            .copied()
            .unwrap_or([0, self.height / 3, -1024])
    }
    pub fn len(&self, s: &str) -> i32 {
        (s.chars()
            .map(|c| {
                let [a, b, _] = self.glyph(c);
                b - a + self.gap
            })
            .sum::<i32>()
            - self.gap)
            .max(0)
    }
    pub fn draw(
        &self,
        canvas: &mut RgbaImage,
        (mut x, y): (i32, i32),
        s: &str,
        ink: [u8; 4],
        mode: i32,
        gap: i32,
    ) {
        for ch in s.chars() {
            let [l, r, t] = self.glyph(ch);
            for j in 0..self.height {
                for i in 0..(r - l).min(1024) {
                    let Some(dst) = canvas.get_pixel_mut_checked((x + i) as u32, (y + j) as u32)
                    else {
                        continue;
                    };
                    let (u, v) = ((l + i) as u32, (t + j) as u32);
                    let Some(mask) = self.alpha.get_pixel_checked(u, v) else {
                        continue;
                    };
                    let a = if self.use_alpha {
                        mask[3]
                    } else {
                        mask[0].min(mask[1]).min(mask[2])
                    };
                    if a <= 24 {
                        continue;
                    }
                    let rgb = self.color.get_pixel_checked(u, v).unwrap_or(mask);
                    *dst = Rgba(match mode {
                        0 => [rgb[0], rgb[1], rgb[2], a],
                        1 => {
                            let mut c = ink;
                            for k in 0..3 {
                                c[k] = (rgb[k] as u16 * ink[k] as u16 / 255) as u8
                            }
                            c[3] = a;
                            c
                        }
                        _ => [ink[0], ink[1], ink[2], if ink[3] == 0 { a } else { ink[3] }],
                    });
                }
            }
            x += r - l + self.gap + gap;
        }
    }
}
#[test]
fn guides() {
    let mut f = Font {
        height: 1,
        alpha: RgbaImage::from_raw(2, 1, vec![0, 0, 255, 255, 255, 255, 255, 255]).unwrap(),
        ..Default::default()
    };
    f.chars.insert('a', [0, 2, 0]);
    assert_eq!(f.len("aa"), 4);
    let mut img = RgbaImage::new(2, 1);
    f.draw(&mut img, (0, 0), "a", [255; 4], 2, 0);
    assert_eq!(img[(0, 0)][3], 0);
    assert_eq!(img[(1, 0)][3], 255);
}
