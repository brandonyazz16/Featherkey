//! The pictures that come with a song: the background, and the banner that works as its title card.
use crate::{field, gfx::*, skin::Image};
use std::path::Path;

/// Reads a picture and makes it ready for the graphics card. Nothing bigger than a big screen needs is kept.
pub fn load(b: &[u8], widest: u32) -> Option<Image> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(b))
        .with_guessed_format()
        .ok()?;
    let mut l = image::Limits::default();
    l.max_image_width = Some(16000);
    l.max_image_height = Some(16000);
    l.max_alloc = Some(1 << 30);
    r.limits(l);
    let i = r.decode().ok()?;
    let i = if i.width() > widest {
        let h = (i.height() as f64 * widest as f64 / i.width() as f64).round().max(1.) as u32;
        i.resize_exact(widest, h, image::imageops::FilterType::Triangle)
    } else {
        i
    };
    let mut i = i.into_rgba8();
    let (w, h) = i.dimensions();
    if w < 2 || h < 2 {
        return None;
    }
    if h > 8192 {
        return None;
    }
    for p in i.as_mut().chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a < 255 {
            for c in 0..3 {
                p[c] = ((p[c] as u32 * a + 127) / 255) as u8
            }
        }
    }
    Some(Image::with_copies(i.into_raw(), w as usize, h as usize))
}

/// Whether we can read this at all, checked before it is kept.
pub fn fine(b: &[u8]) -> bool {
    b.len() < 60_000_000
        && image::ImageReader::new(std::io::Cursor::new(b))
            .with_guessed_format()
            .ok()
            .and_then(|r| r.into_dimensions().ok())
            .map_or(false, |(w, h)| w > 1 && h > 1)
}

/// Both pictures of a song, from its folder.
pub fn open(d: &Path) -> [Option<Image>; 2] {
    let f = |n: &str, w| std::fs::read(d.join(n)).ok().and_then(|b| load(&b, w));
    [f("back", 2560), f("card", 1024)]
}

/// What to call the picture in another game.
pub fn ext(b: &[u8]) -> &'static str {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        "png"
    } else if b.starts_with(b"BM") {
        "bmp"
    } else {
        "jpg"
    }
}

#[derive(Clone, Copy)]
pub struct Shown {
    pub tex: u32,
    pub width: f32,
    pub height: f32,
}

impl Shown {
    /// Fills a box, cutting off what sticks out. `v` is how bright, from 0 to 1.
    pub fn cover(&self, p: &mut Pen, x: f32, y: f32, w: f32, h: f32, v: f32) {
        self.cover_at(p, x, y, w, h, v, 0.5)
    }

    /// The same, but `mid` says which height of the picture to keep, from 0 to 1.
    pub fn cover_at(&self, p: &mut Pen, x: f32, y: f32, w: f32, h: f32, v: f32, mid: f32) {
        if v <= 0. {
            return;
        }
        let z = (w / self.width).max(h / self.height);
        let (a, b) = (w / z / self.width / 2., h / z / self.height / 2.);
        p.picture(
            self.tex,
            x,
            y,
            w,
            h,
            Put {
                texture_area: {
                    let m = mid.clamp(b, 1. - b);
                    [0.5 - a, m - b, 0.5 + a, m + b]
                },
                color: [v, v, v, 1.],
                ..field::PLAIN
            },
        )
    }
}
