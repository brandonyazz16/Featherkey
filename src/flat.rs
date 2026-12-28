//! What the exports for Quaver and Etterna start from: an osu! skin, measured out piece by piece, and a board to
//! put the pieces back together on.
use crate::{
    forge::soft,
    skin::{self, Setup, Skin, Slots},
    store::Look,
};
use image::{imageops, RgbaImage};

/// An osu! skin laid out in its own 480 units. The bottom of a note touches `hit_line`.
pub struct Flat<'a> {
    pub skin: &'a Skin,
    pub slots: Slots,
    pub set: Setup,
    pub look: Look,
    pub keys: usize,
    pub column: f32,
    /// The column and the space beside it.
    pub whole: f32,
    pub hit_line: f32,
    pub note_height: f32,
}

/// A picture, how wide it is and how high.
pub type Cut = (RgbaImage, f32, f32);

impl<'a> Flat<'a> {
    pub fn new(skin: &'a Skin, keys: usize) -> Flat<'a> {
        let (slots, set, look) = (skin.slots(keys), skin.setup(keys), skin.look(keys));
        let mut flat = Flat {
            skin,
            keys,
            column: set.column,
            whole: set.column + set.spacing,
            hit_line: 480. * (1. - look.line / 100.),
            note_height: set.column,
            slots,
            set,
            look,
        };
        let high = flat.first("note0").map(|note| flat.high(&note));
        flat.note_height = high.unwrap_or(flat.column).clamp(2., 480.);
        flat
    }

    /// Every frame a slot has.
    pub fn all(&self, slot: &str) -> Vec<Cut> {
        self.slots.get(slot).and_then(|x| x.has()).map_or(vec![], |frames| {
            frames
                .iter()
                .filter_map(|x| skin::cut_out(self.skin, x))
                .filter(|cut| cut.0.width() * cut.0.height() > 4)
                .collect()
        })
    }

    pub fn first(&self, slot: &str) -> Option<Cut> {
        let frame = self.slots.get(slot)?.has()?.first()?;
        skin::cut_out(self.skin, frame).filter(|cut| cut.0.width() * cut.0.height() > 4)
    }

    /// How high a note, head or tail is once it is as wide as the column.
    pub fn high(&self, cut: &Cut) -> f32 {
        cut.2 * self.set.note_scale_width / cut.1
    }

    /// The piece of a hold's body that repeats, one column wide and one high, for each of its frames.
    pub fn bodies(&self, lane: usize) -> Vec<RgbaImage> {
        self.all(&format!("body{lane}"))
            .into_iter()
            .map(|(picture, w, h)| {
                let (pw, ph) = picture.dimensions();
                if h <= w * 1.5 {
                    return picture;
                }
                let side = pw.clamp(1, ph);
                imageops::crop_imm(&picture, 0, (ph - side) / 2, pw, side).to_image()
            })
            .collect()
    }

    /// The end of a hold, pointing up, with its bottom where a note's would be, and how high it is. The body stops
    /// half a note above that. Some skins draw the end into a very long body; then it is cut out of there.
    pub fn end(&self, lane: usize) -> Option<(RgbaImage, f32)> {
        if let Some(mut tail) = self.first(&format!("tail{lane}")) {
            if self.set.flip {
                imageops::flip_vertical_in_place(&mut tail.0)
            }
            if rows(&tail.0).is_some() {
                let high = self.high(&tail);
                return Some((tail.0, high));
            }
        }
        let (body, w, h) = self.first(&format!("body{lane}"))?;
        if h < w * 3. {
            return None;
        }
        let (pw, ph) = body.dimensions();
        let seen = |x: u32, y: u32| body.get_pixel(x, y)[3] > 30;
        let top = (0..ph).find(|&y| (0..pw).any(|x| seen(x, y)))?;
        let part = (pw / 2).max(1);
        if top + part * 2 > ph {
            return None;
        }
        let wide = |y: u32| (0..pw).filter(|&x| seen(x, y)).count() as f32;
        if wide(top) > wide(top + part) * 0.9 {
            return None;
        }
        let below = (self.note_height / 2. * pw as f32 / self.column).round() as u32;
        let mut end = RgbaImage::new(pw, below + part);
        imageops::replace(&mut end, &imageops::crop_imm(&body, 0, top, pw, part).to_image(), 0, 0);
        Some((end, self.note_height / 2. + self.column / 2.))
    }

    /// A receptor, where its top is and how high it is.
    pub fn receptor(&self, slot: &str) -> Option<Cut> {
        let (picture, _, h) = self.all(slot).pop()?;
        let high = h * 0.625;
        Some((picture, 480. - high, high))
    }

    /// The part of the screen all receptors fit in, from top to bottom.
    pub fn receptors(&self) -> Option<(f32, f32)> {
        let mut all: Option<(f32, f32)> = None;
        for lane in 0..self.keys {
            for slot in ["key", "keyd"] {
                if let Some((picture, top, high)) = self.receptor(&format!("{slot}{lane}")) {
                    let seen = rows(&picture)?;
                    let (a, b) = (top + seen.0 * high, top + seen.1 * high);
                    all = Some(all.map_or((a, b), |x| (x.0.min(a), x.1.max(b))))
                }
            }
        }
        all
    }

    /// How much bigger osu! draws the flash of a hit than its picture is.
    pub fn flash_scale(&self) -> f32 {
        let wide = if self.set.flash_width > 0. {
            self.set.flash_width
        } else {
            self.set.column
        };
        wide / 30. * 0.625
    }
}

/// The part of a picture that has something in it, from top to bottom, from 0 to 1.
pub fn rows(picture: &RgbaImage) -> Option<(f32, f32)> {
    let high = picture.height();
    let seen = |y: &u32| (0..picture.width()).any(|x| picture.get_pixel(x, *y)[3] > 4);
    let top = (0..high).find(seen)?;
    let bottom = (0..high).rev().find(seen)?;
    Some((top as f32 / high as f32, (bottom + 1) as f32 / high as f32))
}

pub fn png(picture: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut bytes = std::io::Cursor::new(vec![]);
    picture
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(bytes.into_inner())
}

/// An empty picture to put others on, measured in units with `sharp` pixels each.
pub struct Board {
    pub picture: RgbaImage,
    sharp: f32,
}

impl Board {
    pub fn new(w: f32, h: f32, sharp: f32) -> Board {
        let pixels = |units: f32| ((units * sharp).round() as u32).clamp(1, 4096);
        Board {
            picture: RgbaImage::new(pixels(w), pixels(h)),
            sharp,
        }
    }

    pub fn put(mut self, picture: &RgbaImage, x: f32, y: f32, w: f32, h: f32) -> Board {
        let s = self.sharp;
        let size = (
            ((w * s).round() as u32).clamp(1, 4096),
            ((h * s).round() as u32).clamp(1, 16000),
        );
        let at = ((x * s).round() as i64, (y * s).round() as i64);
        if picture.dimensions() == size {
            imageops::overlay(&mut self.picture, picture, at.0, at.1)
        } else {
            imageops::overlay(&mut self.picture, &soft(picture, size.0, size.1), at.0, at.1)
        }
        self
    }
}

/// Makes the body of a hold and its end meet without a seam at the row `seam` of the end's picture, which points up.
/// Most are see-through, so a few rows drawn twice show as a line, and a faint glow only the body has stops in a flat
/// edge.
pub fn join(body: &mut RgbaImage, end: &mut RgbaImage, seam: u32) {
    let (w, h) = end.dimensions();
    let seen = |end: &RgbaImage, x: u32, from: u32, to: u32| (from..to.min(h)).any(|y| end.get_pixel(x, y)[3] > 8);
    if seam < 4 || seam >= h || !(0..w).any(|x| seen(end, x, seam - 4, seam)) {
        return;
    }
    // more than a little below the seam is a shape of its own, like a full circle
    if !(0..w).any(|x| seen(end, x, seam + w / 8, h)) {
        for y in seam..h {
            (0..w).for_each(|x| end.put_pixel(x, y, image::Rgba([0; 4])))
        }
    }
    let (bw, bh) = body.dimensions();
    for x in 0..bw {
        let there = x * w / bw;
        let faint = (0..bh).all(|y| body.get_pixel(x, y)[3] < 64);
        if faint && !seen(end, there, seam - 4, seam) {
            (0..bh).for_each(|y| body.put_pixel(x, y, image::Rgba([0; 4])))
        }
    }
}

/// Pictures of one size put beside each other: `sheet[row][column]`.
pub fn sheet(cells: &[Vec<RgbaImage>]) -> RgbaImage {
    let (w, h) = cells[0][0].dimensions();
    let mut all = RgbaImage::new(w * cells[0].len() as u32, h * cells.len() as u32);
    for (y, row) in cells.iter().enumerate() {
        for (x, cell) in row.iter().enumerate() {
            imageops::replace(&mut all, cell, x as i64 * w as i64, y as i64 * h as i64)
        }
    }
    all
}

/// The files of a skin, by the path they get inside the zip.
#[derive(Default)]
pub struct Files(pub Vec<(String, Vec<u8>)>);

impl Files {
    pub fn picture(&mut self, path: String, picture: &RgbaImage) -> Result<(), String> {
        self.0.push((path, png(picture)?));
        Ok(())
    }

    pub fn text(&mut self, path: String, text: &str) {
        self.0
            .push((path, text.replace("\r\n", "\n").replace('\n', "\r\n").into_bytes()))
    }
}
