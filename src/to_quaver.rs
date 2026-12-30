//! Turns an osu! skin into one for Quaver. Quaver hangs receptors by their size, so everything is drawn again to fit.
//! It measures nearly everything in a skin on a screen of 1366 by 768, but draws on one of 1920 by 1080.
use crate::{
    flat::{join, rows, sheet, Board, Cut, Files, Flat},
    skin::{Skin, Slot},
    store::Look,
};
use image::{imageops, RgbaImage};
use std::fs;

/// How high Quaver's screen is in the units of its skins.
const HIGH: f32 = 1080. / BIGGER;
/// What Quaver multiplies those units with before it draws.
const BIGGER: f32 = 1920. / 1366.;
/// Those units for each of osu!'s.
const LINES: f32 = HIGH / 480.;
/// The pixels it draws for each of osu!'s units.
const PIXELS: f32 = 1080. / 480.;
/// How many pixels a unit gets in notes and receptors.
const SHARP: f32 = 4.;
/// What Quaver calls the beat colors and which of ours each one gets. A note on the beat has no name.
const SNAPS: [(&str, usize); 8] = [
    ("2nd", 0),
    ("3rd", 1),
    ("4th", 2),
    ("6th", 3),
    ("8th", 4),
    ("12th", 5),
    ("16th", 6),
    ("48th", 6),
];

fn lines(units: f32) -> f32 {
    (units * LINES).round()
}

fn nothing() -> RgbaImage {
    RgbaImage::new(1, 1)
}

/// At most 16 frames out of an animation of 60 a second, and how many of those are shown a second.
fn fewer(count: usize) -> (usize, usize) {
    let step = count.div_ceil(16).max(1);
    (step, (60 / step).max(1))
}

/// `colors` is the skin once more for each beat color after the first, or nothing if it has none.
pub fn skin(skin: &Skin, colors: &[Skin], looks: &[Look]) -> Result<Files, String> {
    let mut files = Files::default();
    let mut ini = format!(
        "[General]\nName = {}\nAuthor = Made in Featherkey\nVersion = 1.0\n",
        skin.name.replace(['\r', '\n'], " ")
    );
    let four = Flat::new(skin, 4);
    let mut shared = hit_names(&four, &mut files)?;
    shared.extend(health_bar(&looks[0], &mut files)?);
    let fonts = [
        numbers(&four, "combo", &[], &mut files)?,
        numbers(&four, "score", &[(".", "decimal"), ("%", "percent")], &mut files)?,
    ];
    sounds(&four, &mut files);
    for keys in [4, 5, 6, 7] {
        ini += &format!("\n[{keys}K]\n");
        let look = &looks[keys - 4];
        let own = lanes(skin, colors, keys, &mut files)?;
        for line in own
            .iter()
            .chain(&shared)
            .chain(&places(look, &fonts, looks[0].health.size))
        {
            ini += line;
            ini += "\n"
        }
    }
    files.text("skin.ini".into(), &ini);
    Ok(files)
}

/// Everything that belongs to one key count.
fn lanes(skin: &Skin, colors: &[Skin], keys: usize, files: &mut Files) -> Result<Vec<String>, String> {
    let main = Flat::new(skin, keys);
    let column = lines(main.column).max(1.);
    let yes = |on: bool| if on { "True" } else { "False" };
    let mut ini = vec![
        format!("ColumnSize = {column}"),
        format!("NotePadding = {}", lines(main.whole - main.column)),
        "StageReceptorPadding = 0".into(),
        "WidthForNoteHeightScale = 0".into(),
        format!("ColorObjectsBySnapDistance = {}", yes(!colors.is_empty())),
        "UseHitObjectSheet = False".into(),
        "RotateHitObjectsByColumn = False".into(),
        "RotateReceptorsByColumn = False".into(),
        "FlipNoteImagesOnUpscroll = False".into(),
        "FlipNoteEndImagesOnUpscroll = True".into(),
        format!("ReceptorsOverHitObjects = {}", yes(!main.set.keys_under_notes)),
    ];
    if !colors.is_empty() {
        // Quaver's own skin has no beat colors to fall back on, and stops when it looks for them
        ini.push("UseFallback = False".into())
    }
    let place = |name: String| format!("{keys}k/{name}.png");

    // notes and the heads of holds, in every beat color
    let colored: Vec<Flat> = colors.iter().map(|c| Flat::new(c, keys)).collect();
    for lane in 0..keys {
        for (slot, name) in [("note", "note-hitobject"), ("head", "note-holdhitobject")] {
            let draw = |flat: &Flat| match flat.first(&format!("{slot}{}", lane)) {
                Some(cut) => {
                    let high = flat.high(&cut);
                    Board::new(flat.column, high, SHARP)
                        .put(&cut.0, 0., 0., flat.column, high)
                        .picture
                }
                None => nothing(),
            };
            let name = format!("HitObjects/{name}-{}", lane + 1);
            files.picture(place(name.clone()), &draw(&main))?;
            if !colored.is_empty() {
                for (snap, row) in SNAPS {
                    files.picture(place(format!("{name}-{snap}")), &draw(&colored[row]))?
                }
            }
        }
    }

    // holds: Quaver ends the body in the middle of the end's picture, osu! in the middle of the head
    let mut ends = false;
    for lane in 0..keys {
        let mut end = match main.end(lane) {
            Some((picture, high)) => {
                ends = true;
                let empty = rows(&picture).map_or(0., |x| x.0) * high;
                let whole = (high - empty + 0.5).max(main.note_height);
                // twice as sharp, so the edge where the body starts stays thinner than a pixel on the screen
                Board::new(main.column, whole, SHARP * 2.)
                    .put(&picture, 0., whole - high, main.column, high)
                    .picture
            }
            None => nothing(),
        };
        let seam = end.height() / 2;
        let bodies = main.bodies(lane);
        let step = bodies.len().div_ceil(16).max(2); // Quaver shows 30 a second, osu! 60
        let sharp = if bodies.len() > 1 { SHARP / 2. } else { SHARP };
        let frames: Vec<RgbaImage> = bodies
            .iter()
            .step_by(step)
            .map(|body| {
                let mut body = Board::new(main.column, main.column, sharp)
                    .put(body, 0., 0., main.column, main.column)
                    .picture;
                join(&mut body, &mut end, seam);
                body
            })
            .collect();
        // with see-through lanes there is no color to hide the body with, so the end stays as it is
        if let Some(body) = frames
            .first()
            .filter(|_| ends && main.set.back_alpha * main.look.lane_solid > 99.)
        {
            let half = (main.note_height / 2. * SHARP * 2.).round() as u32;
            end = tucked(&end, body, seam, half, main.look.lane_color)
        }
        let name = format!("HitObjects/note-holdbody-{}", lane + 1);
        match frames.len() {
            0 => files.picture(place(name), &nothing())?,
            1 => files.picture(place(name), &frames[0])?,
            n => files.picture(place(format!("{name}@1x{n}")), &sheet(&[frames]))?,
        }
        files.picture(place(format!("HitObjects/note-holdend-{}", lane + 1)), &end)?
    }
    ini.push(format!("DrawLongNoteEnd = {}", yes(ends)));

    // receptors, all cut to the same part of the screen
    let (top, bottom) = main
        .receptors()
        .unwrap_or((main.hit_line - main.note_height, main.hit_line));
    let bottom = bottom.max(top + 1.);
    for lane in 0..keys {
        for (slot, name) in [("key", "up"), ("keyd", "down")] {
            let picture = match main.receptor(&format!("{slot}{}", lane)) {
                Some((picture, y, high)) => {
                    let y = y - top;
                    Board::new(main.column, bottom - top, SHARP)
                        .put(&picture, 0., y, main.column, high)
                        .picture
                }
                None => nothing(),
            };
            files.picture(place(format!("Receptors/receptor-{name}-{}", lane + 1)), &picture)?
        }
    }
    let pixels = |units: f32| (units * SHARP).round().max(1.);
    let receptor_high = column * pixels(bottom - top) / pixels(main.column);
    let below = (HIGH - lines(bottom)).round();
    // how far the hit line is under the top of the receptors
    let hit_offset = (main.hit_line * LINES - (HIGH - below - receptor_high)).round();
    ini.push(format!("ReceptorPosOffsetY = {below}"));
    ini.push(format!("HitPosOffsetY = {hit_offset}"));

    // the stage around them
    for (slot, name) in [("left", "left-border"), ("right", "right-border")] {
        let picture = match main.first(slot) {
            Some((picture, w, _)) => {
                let wide = (w * 0.625 * PIXELS).round().clamp(1., 1920.);
                Board::new(wide, 1080., 1.).put(&picture, 0., 0., wide, 1080.).picture
            }
            None => nothing(),
        };
        files.picture(place(format!("Stage/stage-{name}")), &picture)?
    }
    let hint = match main.first("hint") {
        Some((picture, _, h)) => {
            let (w, h) = (main.whole * keys as f32, h * 0.625);
            Board::new(w, (h / 2.).max(1.), PIXELS)
                .put(&picture, 0., 0., w, h)
                .picture
        }
        None => nothing(),
    };
    files.picture(place("Stage/stage-hitposition-overlay".into()), &hint)?;
    files.picture(place("Stage/stage-distant-overlay".into()), &nothing())?;
    let back = main.look.lane_color;
    let back = RgbaImage::from_pixel(32, 32, image::Rgba([back[0], back[1], back[2], 255]));
    files.picture(place("Stage/stage-bgmask".into()), &back)?;
    ini.push(format!(
        "BgMaskAlpha = {}",
        crate::forge::short(main.set.back_alpha * main.look.lane_solid / 100.)
    ));
    ini.push("BgMaskPadding = 0".into());

    // the light in a lane you press
    let light = match main.first("light") {
        Some((picture, _, h)) => {
            let h = (h * 0.625).min(480.);
            Board::new(main.column, h, 2.)
                .put(&picture, 0., 0., main.column, h)
                .picture
        }
        None => nothing(),
    };
    files.picture(place("Lighting/column-lighting".into()), &light)?;
    ini.push("ColumnLightingScale = 1".into());
    ini.push(format!(
        "ColumnLightingOffsetY = {}",
        (lines(main.hit_line - main.set.light_line) - hit_offset).round()
    ));
    for lane in 0..keys {
        let color = main.set.tint[lane].map(|v| (v * 255.).round());
        ini.push(format!(
            "ColumnColor{} = {},{},{}",
            lane + 1,
            color[0],
            color[1],
            color[2]
        ))
    }

    // flashes: osu! puts their middle on the hit line, Quaver on the middle of the receptor
    ini.extend(["HitLightingX = 0", "HitLightingY = 0"].map(String::from));
    let down = (hit_offset - receptor_high / 2.) / LINES;
    for (slot, name, key) in [
        ("flashn", "hitlighting", "HitLighting"),
        ("flashl", "holdlighting", "HoldLighting"),
    ] {
        ini.push(format!("{key}ColumnRotation = False"));
        let frames = main.all(slot);
        if !frames.iter().any(|x| rows(&x.0).is_some()) {
            files.picture(place(format!("Lighting/{name}")), &nothing())?;
            ini.push(format!("{key}Scale = 0"));
            continue;
        }
        let big = main.flash_scale();
        let size = frames.iter().fold((1f32, 1f32), |a, x| (a.0.max(x.1), a.1.max(x.2)));
        let (w, h) = (size.0 * big, size.1 * big + 2. * down.abs());
        let (step, fps) = fewer(frames.len());
        let count = frames.len().div_ceil(step);
        let sharp = (6000. / (w * count as f32)).min(PIXELS);
        let frames: Vec<RgbaImage> = frames
            .iter()
            .step_by(step)
            .map(|(picture, pw, ph)| {
                let (pw, ph) = (pw * big, ph * big);
                Board::new(w, h, sharp)
                    .put(picture, (w - pw) / 2., (h - ph) / 2. + down, pw, ph)
                    .picture
            })
            .collect();
        files.picture(place(format!("Lighting/{name}@1x{count}")), &sheet(&[frames]))?;
        ini.push(format!("{key}Scale = {:.0}", 100. * PIXELS / sharp));
        ini.push(format!("{key}Fps = {fps}"))
    }
    Ok(ini)
}

/// The end of a hold in a picture half as high as a note, solid, with the color of the lane around it.
///
/// Quaver stops drawing a hold once its body is only half as long as the end's picture is high. In a lower picture the
/// end is behind the note by then, instead of vanishing above it. But the body also runs up to the middle of that
/// picture, so it has to cover the body's corners.
pub(crate) fn tucked(end: &RgbaImage, body: &RgbaImage, seam: u32, half: u32, lane: [u8; 3]) -> RgbaImage {
    let top = rows(end).map_or(0, |x| (x.0 * end.height() as f32).round() as u32);
    let above = seam.saturating_sub(top); // how much of the end is over the body
    let high = half.max(above).max(1);
    let mut picture = RgbaImage::from_pixel(end.width(), high, image::Rgba([lane[0], lane[1], lane[2], 255]));
    let body = imageops::resize(body, end.width(), end.width(), imageops::FilterType::Triangle);
    // some ends stop a little early, and then the color of the lane would show as a line in between
    let low = rows(end)
        .map_or(0, |x| (x.1 * end.height() as f32).round() as u32)
        .saturating_sub(top);
    let mut y = if low + end.width() / 12 > above {
        above.min(low)
    } else {
        above
    };
    let last = (0..end.width()).filter_map(|x| {
        let row = (top + y).checked_sub(3)?;
        Some(end.get_pixel(x, row.min(end.height() - 1))[3])
    });
    if last.max().unwrap_or(0) > 235 {
        y = y.saturating_sub(2)
    }
    while y < high {
        imageops::overlay(&mut picture, &body, 0, y as i64);
        y += body.height().max(1)
    }
    imageops::overlay(&mut picture, end, 0, -(top as i64));
    picture
}

/// Quaver makes all of them the same height, so they get as much air as the highest one needs.
fn hit_names(flat: &Flat, files: &mut Files) -> Result<Vec<String>, String> {
    let hits: Vec<(&str, Vec<Cut>)> = [
        ("300g", "marv"),
        ("300", "perf"),
        ("200", "great"),
        ("100", "good"),
        ("50", "okay"),
        ("0", "miss"),
    ]
    .iter()
    .map(|(slot, name)| (*name, flat.all(&format!("hit{slot}"))))
    .collect();
    // twice as far as anything reaches from the middle
    let high = hits
        .iter()
        .flat_map(|x| &x.1)
        .filter_map(|(picture, _, h)| rows(picture).map(|r| (0.5 - r.0).max(r.1 - 0.5) * 2. * h))
        .fold(0f32, f32::max);
    if high == 0. {
        // left empty on purpose; without any files Quaver would show its own
        if matches!(flat.slots.get("hit300g"), Some(Slot::Has(_) | Slot::Empty)) {
            for (name, _) in &hits {
                files.picture(format!("Judgements/judge-{name}.png"), &nothing())?
            }
        }
        return Ok(vec![]);
    }
    let longest = hits.iter().map(|x| x.1.len()).max().unwrap_or(1);
    let (step, fps) = fewer(longest);
    for (name, frames) in &hits {
        let Some(wide) = frames.iter().map(|x| x.1).reduce(f32::max) else {
            files.picture(format!("Judgements/judge-{name}.png"), &nothing())?;
            continue;
        };
        let moves = frames.len() > 1;
        // an animation goes back to its first frame and stays there, so that one is empty; and the last one is held
        // for a moment
        let mut order: Vec<Option<usize>> = vec![];
        if moves {
            order.push(None);
            let count = frames.len().max(24).div_ceil(step);
            order.extend((0..count).map(|i| Some((i * step).min(frames.len() - 1))))
        } else {
            order.push(Some(0))
        }
        let sharp = (frames[0].0.width() as f32 / frames[0].1)
            .clamp(1., 4.)
            .min(8000. / (wide * order.len() as f32))
            .min(4000. / wide);
        let cells: Vec<RgbaImage> = order
            .iter()
            .map(|at| {
                let board = Board::new(wide, high, sharp);
                match at.map(|i| &frames[i]) {
                    Some((picture, w, h)) => board.put(picture, (wide - w) / 2., (high - h) / 2., *w, *h).picture,
                    None => board.picture,
                }
            })
            .collect();
        let sheet_name = if moves {
            format!("@1x{}", cells.len())
        } else {
            String::new()
        };
        files.picture(format!("Judgements/judge-{name}{sheet_name}.png"), &sheet(&[cells]))?
    }
    Ok(vec![
        // Quaver keeps this in a byte
        format!("JudgementHitBurstScale = {}", lines(high * 0.625).clamp(1., 255.)),
        format!("JudgementHitBurstFps = {fps}"),
    ])
}

/// The pictures of numbers, in pixels: how high they are and how wide each one is.
struct Font {
    high: f32,
    wide: Vec<(char, f32)>,
}

impl Font {
    /// Quaver's percentage for a size here.
    fn scale(&self, size: f32) -> f32 {
        (100. * size * REAL / BIGGER / self.high).round()
    }

    /// How wide a text is on Quaver's screen.
    fn width(&self, text: &str, size: f32) -> f32 {
        let one = |c| self.wide.iter().find(|x| x.0 == c).map_or(0., |x| x.1);
        text.chars().map(one).sum::<f32>() * size * REAL / self.high
    }
}

/// Lines on Quaver's screen of 1080 for each one a size here is measured in.
const REAL: f32 = 1080. / crate::forge::HUD_LINES;

/// osu! lets numbers overlap, Quaver doesn't, so what overlaps is cut off. A skin without numbers gets Quaver's.
fn numbers(flat: &Flat, font: &str, signs: &[(&str, &str)], files: &mut Files) -> Result<Font, String> {
    let overlap = flat.set.number_overlap[(font == "score") as usize];
    let mut names: Vec<(String, String)> = (0..10).map(|i| (i.to_string(), i.to_string())).collect();
    names.extend(signs.iter().map(|x| (x.0.to_string(), x.1.to_string())));
    let all: Vec<(String, String, Cut)> = names
        .into_iter()
        .filter_map(|(sign, name)| Some((sign.clone(), name, flat.first(&format!("{font}{sign}"))?)))
        .collect();
    if all.is_empty() {
        let (high, digit) = if font == "combo" { (86., 64.) } else { (132., 100.) };
        let mut wide: Vec<(char, f32)> = ('0'..='9').map(|c| (c, digit)).collect();
        wide.extend([('.', 46.), ('%', 142.)]);
        return Ok(Font { high, wide });
    }
    let sharp = all
        .iter()
        .map(|(_, _, cut)| cut.0.width() as f32 / cut.1)
        .fold(1f32, f32::max)
        .min(4.);
    let cuts: Vec<Cut> = all.iter().map(|x| x.2.clone()).collect();
    let (top, high, tall) = crate::forge::numbers_in(&cuts);
    // the empty space every number has on its left
    let air = all
        .iter()
        .filter_map(|(_, _, (picture, w, _))| {
            (0..picture.width())
                .find(|&x| (0..picture.height()).any(|y| picture.get_pixel(x, y)[3] > 4))
                .map(|x| x as f32 / picture.width() as f32 * w)
        })
        .fold(f32::MAX, f32::min);
    let left = if overlap < 0. {
        overlap / 2.
    } else if air < f32::MAX {
        air.min(overlap)
    } else {
        0.
    };
    let mut wide = vec![];
    for (sign, name, (picture, w, h)) in &all {
        let board = if rows(picture).is_none() {
            Board::new(1. / sharp, high, sharp)
        } else {
            Board::new((w - overlap).max(1.), high, sharp).put(picture, -left, (tall - h) / 2. - top, *w, *h)
        };
        wide.push((sign.chars().next().unwrap_or(' '), board.picture.width() as f32));
        files.picture(format!("Numbers/{font}-{name}.png"), &board.picture)?
    }
    Ok(Font {
        high: high * sharp,
        wide,
    })
}

/// Where everything around the lanes goes. What you turned off here, or what isn't there here, is off in Quaver too.
fn places(look: &Look, fonts: &[Font; 2], bar: f32) -> Vec<String> {
    let [combo, score] = fonts;
    let on = |on: bool, size: f32| if on { size } else { 0. };
    let units = |pixels: f32| (pixels / BIGGER).round();
    let x_from_lanes = |x: f32| units((x - look.x) * 1920.);
    let y_from_middle = |y: f32| units((y - 0.5) * 1080.);
    let mut ini = vec![
        format!("ColumnAlignment = {}", units((look.x - 0.5) * 1920.)),
        format!("JudgementBurstPosY = {}", y_from_middle(look.judge.y)),
        format!("ComboPosX = {}", x_from_lanes(look.combo.x)),
        format!("ComboPosY = {}", y_from_middle(look.combo.y)),
        format!(
            "ComboDisplayScale = {}",
            on(look.combo.on, combo.scale(look.combo.size))
        ),
        format!("HitErrorPosX = {}", x_from_lanes(look.error.x)),
        format!("HitErrorPosY = {}", y_from_middle(look.error.y)),
        format!("HitErrorHeight = {}", on(look.error.on, 10.)),
        format!("HitErrorChevronSize = {}", on(look.error.on, 8.)),
        // it reaches 164 ms to both sides
        format!(
            "HitErrorWidthScale = {:.2}",
            look.error.size * REAL / (2. * 164.) / BIGGER
        ),
        "HitBubblesScale = 0".into(),
    ];
    // the health bar's picture is as wide as the one for 4 keys
    let (w, h) = (look.health.size * REAL, BAR * REAL * look.health.size / bar);
    ini.push(format!(
        "HealthBarScale = {}",
        on(look.health.on, (50. * look.health.size / bar).round())
    ));
    ini.push(format!(
        "HealthBarPosOffsetX = {}",
        units(look.health.x * 1920. - w / 2.)
    ));
    ini.push(format!(
        "HealthBarPosOffsetY = {}",
        units(look.health.y * 1080. - h / 2.)
    ));
    // six boxes with 5 pixels between them, hanging from the right edge
    let block = 8.6 * look.counts.size * REAL;
    let side = ((block - 25.) / 6.).max(10.);
    ini.push(format!("JudgementCounterSize = {}", units(side)));
    ini.push(format!("JudgementCounterAlpha = {}", on(look.counts.on, 1.)));
    ini.push(format!(
        "JudgementCounterPosX = {}",
        units(look.counts.x * 1920. + side / 2. - 1920.)
    ));
    ini.push(format!(
        "JudgementCounterPosY = {}",
        units((look.counts.y - 0.5) * 1080. + side / 2. - 12.5)
    ));
    // Quaver hangs these from the corners, and two of them 40 pixels lower
    let extra = |id: &str| look.extras.get(id);
    for (key, place, text, right, lower) in [
        ("Accuracy", Some(&look.score), "98.76%", true, 0.),
        ("Kps", extra("kps"), "12", true, 40.),
        ("Score", extra("points"), "0987654", false, 0.),
        ("Rating", extra("rating"), "25.42", false, 40.),
    ] {
        let Some(place) = place else { continue };
        let (w, h) = (score.width(text, place.size), place.size * REAL);
        let x = if right {
            place.x * 1920. + w / 2. - 1920.
        } else {
            place.x * 1920. - w / 2.
        };
        ini.push(format!("{key}DisplayPosX = {}", units(x)));
        ini.push(format!(
            "{key}DisplayPosY = {}",
            units(place.y * 1080. - h / 2. - lower)
        ));
        ini.push(format!("{key}DisplayScale = {}", on(place.on, score.scale(place.size))))
    }
    if let Some(time) = extra("time") {
        // its pictures are 33 high
        let scale = 100. * time.size * REAL / BIGGER / 33.;
        ini.push(format!("SongTimeProgressScale = {}", on(time.on, scale.round())))
    }
    ini
}

/// How high the health bar is, in the lines sizes here are measured in.
const BAR: f32 = 12.;

/// Our own plain bar instead of Quaver's, so it can go where you put it.
fn health_bar(look: &Look, files: &mut Files) -> Result<Vec<String>, String> {
    // drawn at half its size, and Quaver makes everything bigger
    let pixels = |lines: f32| ((lines * REAL / BIGGER * 2.).round() as u32).max(1);
    let (w, h) = (pixels(look.health.size), pixels(BAR));
    let edge = pixels(2.);
    let inside = |x: u32, y: u32| x >= edge && y >= edge && x + edge < w && y + edge < h;
    let grey = |v: u8, a: u8| image::Rgba([v, v, v, a]);
    let back = RgbaImage::from_fn(w, h, |x, y| if inside(x, y) { grey(58, 255) } else { grey(0, 255) });
    let front = RgbaImage::from_fn(w, h, |x, y| if inside(x, y) { grey(255, 255) } else { grey(0, 0) });
    files.picture("Health/health-background.png".into(), &back)?;
    files.picture("Health/health-foreground.png".into(), &front)?;
    Ok(["HealthBarType = Horizontal", "HealthBarKeysAlignment = TopLeft"]
        .map(String::from)
        .to_vec())
}

/// Quaver only plays .wav files.
fn sounds(flat: &Flat, files: &mut Files) {
    for (slot, name) in [("sndhit", "sound-hit"), ("sndbreak", "sound-combobreak")] {
        let Some(Slot::Has(sound)) = flat.slots.get(slot) else {
            continue;
        };
        let bytes = flat.skin.path(&sound[0].file).and_then(|p| fs::read(p).ok());
        if let Some(wav) = bytes.and_then(|b| crate::export::wav(b).ok()) {
            files.0.push((format!("SFX/{name}.wav"), wav))
        }
    }
}
