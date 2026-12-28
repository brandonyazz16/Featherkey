//! Turns an osu! skin into one for Quaver. Quaver hangs receptors by their size, so everything is drawn again to fit.
//! It measures nearly everything in a skin on a screen of 1366 by 768, but draws on one of 1920 by 1080.
use crate::{
    flat::{join, rows, sheet, Board, Cut, Files, Flat},
    skin::{Skin, Slot},
    store::Look,
};
use image::RgbaImage;
use std::fs;

/// How high Quaver's screen is in the units of its skins, and how wide.
const HIGH: f32 = 1080. / BIGGER;
const WIDE: f32 = 1366.;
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
pub fn skin(skin: &Skin, colors: &[Skin], look: &Look) -> Result<Files, String> {
    let mut files = Files::default();
    let mut ini = format!(
        "[General]\nName = {}\nAuthor = Made in Featherkey\nVersion = 1.0\n",
        skin.name.replace(['\r', '\n'], " ")
    );
    let four = Flat::new(skin, 4);
    let mut shared = hit_names(&four, &mut files)?;
    shared.push(format!("JudgementBurstPosY = {:.0}", (look.judge.y - 0.5) * HIGH));
    shared.extend(numbers(&four, look, &mut files)?);
    shared.extend(places(look));
    sounds(&four, &mut files);
    for keys in [4, 5, 6, 7] {
        ini += &format!("\n[{keys}K]\n");
        for line in lanes(skin, colors, keys, &mut files)?.iter().chain(&shared) {
            ini += line;
            ini += "\n"
        }
    }
    files.text("skin.ini".into(), &ini);
    Ok(files)
}

/// A lane of the new skin: which key count it comes from, and which lane that is there.
struct Lane {
    from: usize,
    lane: usize,
    /// How much bigger it gets.
    scale: f32,
}

/// Everything that belongs to one key count. osu! skins here have 4, 5 and 6 keys, so 7 keys are the 6 with the
/// middle one of the 5 between them.
fn lanes(skin: &Skin, colors: &[Skin], keys: usize, files: &mut Files) -> Result<Vec<String>, String> {
    let sources: Vec<usize> = if keys == 7 { vec![6, 5] } else { vec![keys] };
    let flats: Vec<Flat> = sources.iter().map(|&k| Flat::new(skin, k)).collect();
    let main = &flats[0];
    let same = |lane| Lane {
        from: 0,
        lane,
        scale: 1.,
    };
    let mut lanes: Vec<Lane> = (0..main.keys).map(same).collect();
    if keys == 7 {
        lanes.insert(
            3,
            Lane {
                from: 1,
                lane: 2,
                scale: main.column / flats[1].column,
            },
        )
    }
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
    let colored: Vec<Vec<Flat>> = colors
        .iter()
        .map(|c| sources.iter().map(|&k| Flat::new(c, k)).collect())
        .collect();
    for (i, lane) in lanes.iter().enumerate() {
        for (slot, name) in [("note", "note-hitobject"), ("head", "note-holdhitobject")] {
            let draw = |flat: &Flat| match flat.first(&format!("{slot}{}", lane.lane)) {
                Some(cut) => {
                    let high = flat.high(&cut);
                    Board::new(flat.column, high, SHARP)
                        .put(&cut.0, 0., 0., flat.column, high)
                        .picture
                }
                None => nothing(),
            };
            let name = format!("HitObjects/{name}-{}", i + 1);
            files.picture(place(name.clone()), &draw(&flats[lane.from]))?;
            if !colored.is_empty() {
                for (snap, row) in SNAPS {
                    files.picture(place(format!("{name}-{snap}")), &draw(&colored[row][lane.from]))?
                }
            }
        }
    }

    // holds: Quaver ends the body in the middle of the end's picture, osu! in the middle of the head
    let mut ends = false;
    for (i, lane) in lanes.iter().enumerate() {
        let flat = &flats[lane.from];
        let mut end = match flat.end(lane.lane) {
            Some((picture, high)) => {
                ends = true;
                let empty = rows(&picture).map_or(0., |x| x.0) * high;
                let whole = (high - empty + 0.5).max(flat.note_height);
                // twice as sharp, so the edge where the body starts stays thinner than a pixel on the screen
                Board::new(flat.column, whole, SHARP * 2.)
                    .put(&picture, 0., whole - high, flat.column, high)
                    .picture
            }
            None => nothing(),
        };
        let seam = end.height() / 2;
        let bodies = flat.bodies(lane.lane);
        let step = bodies.len().div_ceil(16).max(2); // Quaver shows 30 a second, osu! 60
        let sharp = if bodies.len() > 1 { SHARP / 2. } else { SHARP };
        let frames: Vec<RgbaImage> = bodies
            .iter()
            .step_by(step)
            .map(|body| {
                let mut body = Board::new(flat.column, flat.column, sharp)
                    .put(body, 0., 0., flat.column, flat.column)
                    .picture;
                join(&mut body, &mut end, seam);
                body
            })
            .collect();
        let name = format!("HitObjects/note-holdbody-{}", i + 1);
        match frames.len() {
            0 => files.picture(place(name), &nothing())?,
            1 => files.picture(place(name), &frames[0])?,
            n => files.picture(place(format!("{name}@1x{n}")), &sheet(&[frames]))?,
        }
        files.picture(place(format!("HitObjects/note-holdend-{}", i + 1)), &end)?
    }
    ini.push(format!("DrawLongNoteEnd = {}", yes(ends)));

    // receptors, all cut to the same part of the screen
    let (top, bottom) = main
        .receptors()
        .unwrap_or((main.hit_line - main.note_height, main.hit_line));
    let bottom = bottom.max(top + 1.);
    for (i, lane) in lanes.iter().enumerate() {
        let flat = &flats[lane.from];
        for (slot, name) in [("key", "up"), ("keyd", "down")] {
            let picture = match flat.receptor(&format!("{slot}{}", lane.lane)) {
                Some((picture, y, high)) => {
                    let y = main.hit_line + (y - flat.hit_line) * lane.scale - top;
                    Board::new(main.column, bottom - top, SHARP)
                        .put(&picture, 0., y, main.column, high * lane.scale)
                        .picture
                }
                None => nothing(),
            };
            files.picture(place(format!("Receptors/receptor-{name}-{}", i + 1)), &picture)?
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
    ini.push(format!("BgMaskAlpha = {}", crate::forge::short(main.set.back_alpha)));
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
    for (i, lane) in lanes.iter().enumerate() {
        let color = flats[lane.from].set.tint[lane.lane].map(|v| (v * 255.).round());
        ini.push(format!("ColumnColor{} = {},{},{}", i + 1, color[0], color[1], color[2]))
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

/// osu! lets numbers overlap, Quaver doesn't, so what overlaps is cut off.
fn numbers(flat: &Flat, look: &Look, files: &mut Files) -> Result<Vec<String>, String> {
    let mut ini = vec![];
    for (font, overlap, keys, place, signs) in [
        (
            "combo",
            flat.set.number_overlap[0],
            &["Combo"][..],
            &look.combo,
            &[][..],
        ),
        (
            "score",
            flat.set.number_overlap[1],
            // Quaver writes all of these with the same pictures
            &["Accuracy", "Score", "Rating", "Kps"][..],
            &look.score,
            &[(".", "decimal"), ("%", "percent")][..],
        ),
    ] {
        let mut names: Vec<(String, String)> = (0..10).map(|i| (i.to_string(), i.to_string())).collect();
        names.extend(signs.iter().map(|x| (x.0.to_string(), x.1.to_string())));
        let all: Vec<(String, Cut)> = names
            .into_iter()
            .filter_map(|(sign, name)| flat.first(&format!("{font}{sign}")).map(|cut| (name, cut)))
            .collect();
        if all.is_empty() {
            continue;
        }
        let sharp = all
            .iter()
            .map(|(_, cut)| cut.0.width() as f32 / cut.1)
            .fold(1f32, f32::max)
            .min(4.);
        // empty pictures don't count, and neither does a lot of empty space above or below
        let seen: Vec<&Cut> = all.iter().map(|x| &x.1).filter(|cut| rows(&cut.0).is_some()).collect();
        let tall = seen.iter().map(|cut| cut.2).fold(1f32, f32::max);
        let part = |cut: &Cut| {
            let part = rows(&cut.0).unwrap_or((0., 1.));
            let air = (tall - cut.2) / 2.;
            (air + part.0 * cut.2, air + part.1 * cut.2)
        };
        let top = seen.iter().map(|cut| part(cut).0).fold(tall, f32::min);
        let bottom = seen.iter().map(|cut| part(cut).1).fold(0., f32::max);
        let (top, high) = if bottom > top && bottom - top < tall / 2. {
            let air = (bottom - top) * 0.1;
            (top - air, bottom - top + 2. * air)
        } else {
            (0., tall)
        };
        // the empty space every number has on its left
        let air = all
            .iter()
            .filter_map(|(_, (picture, w, _))| {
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
        for (name, (picture, w, h)) in &all {
            let board = if rows(picture).is_none() {
                Board::new(1. / sharp, high, sharp)
            } else {
                Board::new((w - overlap).max(1.), high, sharp).put(picture, -left, (tall - h) / 2. - top, *w, *h)
            };
            files.picture(format!("Numbers/{font}-{name}.png"), &board.picture)?
        }
        // as big as they are here, where the size is for a window 700 lines high
        let scale = if place.on {
            (100. * place.size / 0.65 / BIGGER / (high * sharp)).round()
        } else {
            0.
        };
        ini.extend(keys.iter().map(|key| format!("{key}DisplayScale = {scale}")))
    }
    Ok(ini)
}

/// Where everything around the lanes goes. What you turned off here, or what isn't there here, is off in Quaver too.
fn places(look: &Look) -> Vec<String> {
    let on = |on: bool, size: i32| if on { size } else { 0 };
    vec![
        format!("ColumnAlignment = {:.0}", (look.x - 0.5) * WIDE),
        format!("ComboPosX = {:.0}", (look.combo.x - look.x) * WIDE),
        format!("ComboPosY = {:.0}", (look.combo.y - 0.5) * HIGH),
        format!("HitErrorPosX = {:.0}", (look.error.x - look.x) * WIDE),
        format!("HitErrorPosY = {:.0}", (look.error.y - 0.5) * HIGH),
        format!("HitErrorHeight = {}", on(look.error.on, 10)),
        format!("HitErrorChevronSize = {}", on(look.error.on, 8)),
        format!("HealthBarScale = {}", on(look.health.on, 100)),
        format!("JudgementCounterAlpha = {}", on(look.counts.on, 1)),
        "HitBubblesScale = 0".into(),
    ]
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
