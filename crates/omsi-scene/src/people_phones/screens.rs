//! What is on people's phones: a chat, a map with the way on it, a feed of pictures, a video
//! and an article. Drawn here from a few boxes, small: nobody reads them.

use omsi_texture::Image;

const W: usize = 72;
const H: usize = 150;

type Rgb = [u8; 3];

const WHITE: Rgb = [246, 247, 249];
const GREY: Rgb = [176, 181, 189];
const INK: Rgb = [52, 56, 64];

struct Screen(Vec<u8>);

impl Screen {
    fn new(c: Rgb) -> Screen {
        Screen([c[0], c[1], c[2], 255].repeat(W * H))
    }

    fn dot(&mut self, x: i32, y: i32, c: Rgb) {
        if (0..W as i32).contains(&x) && (0..H as i32).contains(&y) {
            let k = (y as usize * W + x as usize) * 4;
            self.0[k..k + 3].copy_from_slice(&c);
        }
    }

    /// A box from (x, y), its corners rounded by `r`.
    fn boxy(&mut self, [x, y, w, h]: [i32; 4], r: i32, c: Rgb) {
        for j in 0..h {
            for i in 0..w {
                let out = |v: i32, len: i32| (r - v).max(v - (len - 1 - r)).max(0);
                let (dx, dy) = (out(i, w), out(j, h));
                if dx * dx + dy * dy < r * r + r.max(1) {
                    self.dot(x + i, y + j, c);
                }
            }
        }
    }

    /// Lines of writing, as wide as `widths`.
    fn lines(&mut self, x: i32, mut y: i32, widths: &[i32], c: Rgb) {
        for w in widths {
            self.boxy([x, y, *w, 2], 0, c);
            y += 5;
        }
    }

    fn line(&mut self, a: (i32, i32), b: (i32, i32), wide: i32, c: Rgb) {
        let n = (b.0 - a.0).abs().max((b.1 - a.1).abs()).max(1);
        for k in 0..=n {
            let at = |p: i32, q: i32| p + (q - p) * k / n;
            let (x, y) = (at(a.0, b.0), at(a.1, b.1));
            self.boxy([x - wide / 2, y - wide / 2, wide, wide], 0, c);
        }
    }

    /// The clock and the battery on top, and the camera in the glass.
    fn done(mut self, c: Rgb) -> Image {
        self.boxy([6, 4, 11, 3], 0, c);
        self.boxy([57, 4, 8, 3], 0, c);
        self.boxy([33, 2, 6, 6], 3, [0, 0, 0]);
        Image {
            width: W as u32,
            height: H as u32,
            rgba: self.0,
            has_alpha: false,
        }
    }
}

fn chat() -> Image {
    let mut s = Screen::new([233, 229, 222]);
    s.boxy([0, 0, 72, 22], 0, [18, 120, 104]);
    s.boxy([6, 11, 8, 8], 4, [222, 196, 170]);
    s.boxy([18, 12, 26, 3], 0, WHITE);
    let lines: [(i32, i32, i32, Rgb); 5] = [
        (4, 28, 40, WHITE),
        (22, 45, 46, [212, 246, 200]),
        (36, 62, 32, [212, 246, 200]),
        (4, 79, 50, WHITE),
        (28, 103, 40, [212, 246, 200]),
    ];
    for (k, (x, y, w, c)) in lines.into_iter().enumerate() {
        let tall = if k == 3 { 20 } else { 13 };
        s.boxy([x, y, w, tall], 3, c);
        s.lines(
            x + 4,
            y + 4,
            &[w - 12, w - 20, w - 16][..1 + tall as usize / 9],
            GREY,
        );
    }
    s.boxy([4, 134, 52, 11], 5, WHITE);
    s.boxy([58, 134, 11, 11], 5, [18, 140, 120]);
    s.done(WHITE)
}

fn map() -> Image {
    let mut s = Screen::new([236, 234, 226]);
    s.boxy([0, 58, 30, 34], 0, [196, 226, 184]);
    s.boxy([48, 96, 24, 30], 0, [170, 210, 236]);
    let roads = [
        ((0, 48), (72, 36)),
        ((0, 104), (72, 84)),
        ((20, 0), (34, 150)),
        ((58, 0), (50, 150)),
        ((0, 134), (72, 128)),
    ];
    for (a, b) in roads {
        s.line(a, b, 5, [255, 255, 255]);
    }
    let way = [(30, 116), (28, 97), (54, 89), (56, 38), (60, 30)];
    for w in way.windows(2) {
        s.line(w[0], w[1], 3, [38, 110, 240]);
    }
    s.boxy([56, 24, 9, 9], 4, [226, 52, 44]);
    s.boxy([26, 112, 9, 9], 4, [38, 110, 240]);
    s.boxy([4, 10, 64, 11], 4, WHITE);
    s.lines(9, 14, &[34], GREY);
    s.boxy([0, 128, 72, 22], 0, WHITE);
    s.lines(6, 134, &[30, 44], INK);
    s.done(INK)
}

fn feed() -> Image {
    let mut s = Screen::new([20, 21, 24]);
    for (y, sky, ground) in [
        (22, [120, 176, 226], [70, 120, 70]),
        (92, [240, 156, 92], [92, 48, 74]),
    ] {
        s.boxy([4, y - 9, 7, 7], 3, [214, 120, 150]);
        s.lines(14, y - 7, &[24], GREY);
        s.boxy([0, y, 72, 44], 0, sky);
        for x in 0..72 {
            let hill = 14 + ((x as f32 * 0.11 + y as f32).sin() * 7.0) as i32;
            s.boxy([x, y + 44 - hill, 1, hill], 0, ground);
        }
        s.boxy([50, y + 6, 10, 10], 5, [252, 240, 200]);
        s.boxy([5, y + 48, 6, 5], 2, [232, 62, 82]);
        s.boxy([15, y + 48, 6, 5], 2, GREY);
    }
    s.done(WHITE)
}

fn video() -> Image {
    let mut s = Screen::new([10, 10, 12]);
    for y in 0..46 {
        let t = y as f32 / 46.0;
        let c = [
            (28.0 + 190.0 * t) as u8,
            (44.0 + 70.0 * t) as u8,
            (110.0 - 40.0 * t) as u8,
        ];
        s.boxy([0, 12 + y, 72, 1], 0, c);
    }
    s.boxy([28, 27, 16, 31], 6, [24, 20, 34]);
    s.boxy([0, 58, 72, 2], 0, [90, 90, 96]);
    s.boxy([0, 58, 31, 2], 0, [226, 40, 40]);
    s.lines(5, 66, &[56, 38], WHITE);
    for (k, c) in [[86, 130, 180], [170, 110, 70], [90, 150, 100]]
        .into_iter()
        .enumerate()
    {
        let y = 82 + k as i32 * 22;
        s.boxy([4, y, 30, 17], 2, c);
        s.lines(38, y + 3, &[28, 20, 14], GREY);
    }
    s.done(WHITE)
}

fn article() -> Image {
    let mut s = Screen::new(WHITE);
    s.boxy([0, 0, 72, 10], 0, [170, 30, 36]);
    s.boxy([5, 15, 58, 4], 0, INK);
    s.boxy([5, 22, 42, 4], 0, INK);
    s.boxy([5, 31, 62, 34], 0, [132, 158, 178]);
    s.boxy([5, 52, 62, 13], 0, [92, 100, 96]);
    s.boxy([18, 44, 34, 14], 2, [232, 196, 40]);
    s.boxy([21, 47, 28, 5], 0, [40, 48, 60]);
    let widths = [60, 57, 61, 40, 0, 58, 61, 55, 60, 47, 0, 61, 56, 59, 30];
    s.lines(5, 72, &widths, GREY);
    s.done(WHITE)
}

/// Every picture.
pub(super) fn all() -> Vec<Image> {
    vec![chat(), map(), feed(), video(), article()]
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_picture_is_whole_and_none_is_like_another() {
        let all = super::all();
        for (k, img) in all.iter().enumerate() {
            let size = (img.width * img.height * 4) as usize;
            assert_eq!(img.rgba.len(), size);
            assert!(img.rgba.chunks(4).all(|p| p[3] == 255));
            assert!(all[..k].iter().all(|o| o.rgba != img.rgba));
        }
    }
}
