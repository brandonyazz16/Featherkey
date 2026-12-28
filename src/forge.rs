//! Makes skins: puts parts of several skins together, and writes them so osu! can use them too.
use crate::{
    skin::{self, Kind, Setup, Skin, Slot, Slots, Spec},
    store::{Look, Store},
};
use image::{imageops, RgbaImage};
use serde_json::json;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

/// The parts you can pick a skin for.
pub const PARTS: [(&str, &str); 8] = [
    ("notes", "Notes"),
    ("holds", "Holds"),
    ("keys", "Receptors"),
    ("flash", "Hit flash"),
    ("judge", "Hit names"),
    ("digits", "Numbers"),
    ("stage", "Stage"),
    ("snd", "Sounds"),
];
/// A skin and the way you set it up, per key count.
#[derive(Clone)]
pub struct Source {
    pub skin: Arc<Skin>,
    pub looks: Vec<Look>,
}

impl Source {
    pub fn new(st: &Store, s: &Arc<Skin>) -> Source {
        Source {
            skin: s.clone(),
            looks: [4, 5, 6]
                .iter()
                .map(|&k| st.settings.look_of(&format!("{}:{k}", s.id), s.look(k)))
                .collect(),
        }
    }
}

struct Side {
    source: Source,
    slots: Slots,
    setup: Setup,
    look: Look,
    line: f32,
}

struct Out {
    dir: PathBuf,
    files: Vec<(String, String)>,
    done: HashMap<String, String>,
    dims: serde_json::Map<String, serde_json::Value>,
}

impl Out {
    fn add(&mut self, name: &str, b: &[u8]) -> Result<(), String> {
        let n = format!("{:04}", self.files.len());
        fs::write(self.dir.join(&n), b).map_err(|e| e.to_string())?;
        self.files.push((name.into(), n));
        Ok(())
    }

    /// Puts pictures in and returns the name to use in skin.ini. The same ones are only kept once. osu! never
    /// animates receptors and most of the stage and looks for a picture without a number there, so those get one
    /// too.
    fn pictures(
        &mut self,
        src: &Source,
        l: &[Spec],
        how: &str,
        every: usize,
        change: Option<&dyn Fn(RgbaImage, f32, f32) -> RgbaImage>,
        still: bool,
    ) -> Result<String, String> {
        let key = format!(
            "{}|{how}|{}",
            src.skin.id,
            l.iter().map(|x| x.key()).collect::<Vec<_>>().join("|")
        );
        if let Some(n) = self.done.get(&key) {
            return Ok(n.clone());
        }
        let n = format!("fk/{}p", self.done.len()); // never ends in a number: osu! would take it for a frame of an animation
        let many = l.len() > 1 || every > 1;
        for (i, x) in l.iter().enumerate() {
            let (sharp, ext, b) = if change.is_none() && x.rows == 0 {
                let e = x.file.rsplit('.').next().unwrap_or("png");
                let b = src
                    .skin
                    .path(&x.file)
                    .and_then(|p| fs::read(p).ok())
                    .ok_or(format!("{} is missing.", x.file))?;
                (x.file.contains("@2x."), e.to_string(), b)
            } else {
                let Some((im, w, h)) = skin::cut_out(&src.skin, x) else {
                    continue;
                };
                let im = match change {
                    Some(f) => f(im, w, h),
                    None => im,
                };
                let mut b = std::io::Cursor::new(vec![]);
                im.write_to(&mut b, image::ImageFormat::Png)
                    .map_err(|e| e.to_string())?;
                (change.is_some(), "png".into(), b.into_inner())
            };
            for q in 0..every {
                let name = format!(
                    "{n}{}{}.{ext}",
                    if many {
                        format!("-{}", i * every + q)
                    } else {
                        String::new()
                    },
                    if sharp { "@2x" } else { "" }
                );
                if let Some((_, old)) = self.files.iter().rev().take(q).last().cloned().filter(|_| q > 0) {
                    self.files.push((name, old))
                } else {
                    self.add(&name, &b)?
                }
            }
        }
        if still && l.len() > 1 {
            if let Some((e, id)) = self.files.last().cloned() {
                let tail = e.rsplit_once('-').map_or(".png", |x| x.1);
                let end = tail.trim_start_matches(|c: char| c.is_ascii_digit()).to_string();
                self.files.push((format!("{n}{end}"), id))
            }
        }
        self.done.insert(key, n.clone());
        Ok(n)
    }
}

/// Puts a picture on an empty one. Sizes are in pixels.
fn onto(im: &RgbaImage, w: u32, h: u32, iw: u32, ih: u32, x: i64, y: i64) -> RgbaImage {
    let (w, h) = (w.clamp(1, 8192), h.clamp(1, 16000));
    let mut o = RgbaImage::new(w, h);
    let (iw, ih) = (iw.clamp(1, 8192), ih.clamp(1, 16000));
    if im.dimensions() == (iw, ih) {
        imageops::replace(&mut o, im, x, y)
    } else {
        imageops::replace(&mut o, &soft(im, iw, ih), x, y)
    }
    o
}

/// Resizes without dark edges around see-through parts.
fn soft(im: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let mut f = image::Rgba32FImage::new(im.width(), im.height());
    for (a, b) in im.pixels().zip(f.pixels_mut()) {
        let q = a[3] as f32 / 255.;
        *b = image::Rgba([
            a[0] as f32 / 255. * q,
            a[1] as f32 / 255. * q,
            a[2] as f32 / 255. * q,
            q,
        ])
    }
    let f = imageops::resize(
        &f,
        w,
        h,
        if w < im.width() {
            imageops::FilterType::Triangle
        } else {
            imageops::FilterType::CatmullRom
        },
    );
    let mut o = RgbaImage::new(w, h);
    for (a, b) in f.pixels().zip(o.pixels_mut()) {
        let q = a[3].max(1e-4);
        *b = image::Rgba([a[0] / q, a[1] / q, a[2] / q, a[3]].map(|v| (v * 255.).round().clamp(0., 255.) as u8))
    }
    o
}

/// A number the way osu! reads it without complaints.
fn short(v: f32) -> String {
    let v = (v * 100.).round() / 100.;
    if v.fract() == 0. {
        format!("{v:.0}")
    } else {
        format!("{v}")
    }
}

/// Builds a skin in `dir` out of a source for each part. A part without one is left to the game.
pub fn build(
    dir: &Path,
    id: &str,
    name: &str,
    pick: &HashMap<&'static str, Source>,
    line_up: bool,
) -> Result<(), String> {
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut o = Out {
        dir: dir.into(),
        files: vec![],
        done: HashMap::new(),
        dims: Default::default(),
    };
    let main = pick
        .get("keys")
        .or(pick.get("notes"))
        .or(pick.values().next())
        .ok_or("One asset is required.")?
        .clone();
    // an empty picture, for jobs a skin leaves empty on purpose
    let mut b = std::io::Cursor::new(vec![]);
    RgbaImage::new(1, 1)
        .write_to(&mut b, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    o.add("fk/none.png", b.get_ref())?;
    let mut ini = vec![
        "[General]".to_string(),
        format!("Name: {}", name.replace(['\r', '\n'], " ")),
        "Author: Made in Featherkey".into(),
        "Version: 2.5".into(),
        String::new(),
    ];
    let mut fonts = vec![];
    for (ki, k) in [4usize, 5, 6].into_iter().enumerate() {
        let side = |p: &str| {
            pick.get(p).map(|s| {
                let look = s.looks[ki].clone();
                let set = s.skin.setup(k);
                Side {
                    slots: skin::dressed(&s.skin, k, &look),
                    line: 480. * (1. - look.line / 100.),
                    setup: set,
                    look,
                    source: s.clone(),
                }
            })
        };
        let m = {
            let s = &main;
            let look = s.looks[ki].clone();
            (s.skin.setup(k), look)
        };
        // the column, in osu!'s 480 units, and where a note touches down
        let sm = m.0.kind == Kind::Sm;
        let whole = m.1.lane;
        let cw = whole * m.0.column / (m.0.column + m.0.spacing);
        let gap = whole - cw;
        let tall = |s: &Side| {
            s.slots
                .iter()
                .filter(|x| x.0.starts_with("note") && !x.0.contains(':'))
                .find_map(|x| x.1.has())
                .and_then(|l| skin::cut_out(&s.source.skin, &l[0]))
                .map_or(cw, |(_, w, h)| {
                    if s.setup.kind == Kind::Sm {
                        h * cw / 64.
                    } else {
                        h * s.setup.note_scale_width / w * cw / s.setup.column
                    }
                })
        };
        let notes = side("notes");
        let nh = notes.as_ref().map_or(cw, &tall);
        let line = 480. * (1. - m.1.line / 100.);
        let hp = if sm { line + nh / 2. } else { line }.min(480.).round();
        let mut l = vec![
            "[Mania]".to_string(),
            format!("Keys: {k}"),
            format!("ColumnStart: {:.0}", ((854. - whole * k as f32) / 2.).max(0.)),
            format!("ColumnWidth: {}", vec![short(cw); k].join(",")),
            format!("ColumnSpacing: {}", vec![short(gap); k - 1].join(",")),
            format!("WidthForNoteHeightScale: {}", short(cw)),
            format!("ColumnLineWidth: {}", vec!["0"; k + 1].join(",")),
            "BarlineHeight: 0".into(),
            "JudgementLine: 0".into(),
            format!("HitPosition: {hp:.0}"),
            format!("KeysUnderNotes: {}", m.0.keys_under_notes as u8),
            format!("UpsideDown: {}", m.1.upscroll as u8),
        ];
        let put = |o: &mut Out,
                   l: &mut Vec<String>,
                   s: &Side,
                   slot: &str,
                   to: &str,
                   how: &str,
                   every: usize,
                   f: Option<&dyn Fn(RgbaImage, f32, f32) -> RgbaImage>|
         -> Result<(), String> {
            match s.slots.get(slot) {
                Some(Slot::Has(v)) => {
                    let still = slot.starts_with("key") || matches!(slot, "left" | "right" | "hint");
                    let n = o.pictures(&s.source, v, how, every, f, still)?;
                    l.push(format!("{to}: {}", n.replace('/', "\\")))
                }
                Some(Slot::Empty) => l.push(format!("{to}: fk\\none")),
                _ => {}
            }
            Ok(())
        };
        // notes and holds: as wide as the column
        for (part, jobs) in [
            ("notes", vec![("note", "", "notes")]),
            (
                "holds",
                vec![("head", "H", "heads"), ("body", "L", "bodies"), ("tail", "T", "tails")],
            ),
        ] {
            let Some(s) = side(part) else { continue };
            let ratio = if s.setup.kind == Kind::Sm {
                1.
            } else {
                s.setup.note_scale_width / s.setup.column
            };
            for (slot, end, grp) in jobs {
                let g = s.look.group(grp);
                let z = g.size / 100.;
                let stretch = if slot == "body" { 1. } else { ratio };
                let head = s
                    .slots
                    .get("head0")
                    .and_then(|v| v.has())
                    .and_then(|l| skin::cut_out(&s.source.skin, &l[0]))
                    .map_or(32., |x| x.2 / 2.); // a hold's body ends at the middle of its tail
                for c in 0..k {
                    let to = format!("NoteImage{c}{end}");
                    if g.off {
                        l.push(format!("{to}: fk\\none"));
                        continue;
                    }
                    if s.setup.kind == Kind::Sm {
                        let f = |im: RgbaImage, w: f32, _h: f32| {
                            let q = im.width() as f32 / w;
                            let cv = (64. * q).round() as u32;
                            let (iw, ih) = (
                                (im.width() as f32 * z).round() as u32,
                                (im.height() as f32 * if slot == "body" { 1. } else { z }).round() as u32,
                            );
                            if slot == "tail" {
                                let edge = if s.setup.flip { 0 } else { im.height() - 1 };
                                let solid = (0..im.width())
                                    .filter(|&x| im.get_pixel(x, edge)[3] > 0)
                                    .all(|x| im.get_pixel(x, edge)[3] > 235);
                                let more = (head * q).round() as i64 - if solid { (q * 1.5).ceil() as i64 } else { 0 }; /* where you can see through it, the body and the end must not overlap */
                                return onto(
                                    &im,
                                    cv,
                                    ih + more.max(0) as u32,
                                    iw,
                                    ih,
                                    (cv as i64 - iw as i64) / 2,
                                    if s.setup.flip { more.max(0) } else { 0 },
                                );
                            }
                            let ch = if slot == "note" || slot == "head" {
                                im.height()
                            } else {
                                ih
                            };
                            onto(
                                &im,
                                cv,
                                ch,
                                iw,
                                ih,
                                (cv as i64 - iw as i64) / 2,
                                (ch as i64 - ih as i64) / 2,
                            )
                        };
                        put(
                            &mut o,
                            &mut l,
                            &s,
                            &format!("{slot}{c}"),
                            &to,
                            &format!("lane{z}{}", slot == "tail"),
                            1,
                            Some(&f),
                        )?
                    } else if (stretch - 1.).abs() > 0.02 || (z - 1.).abs() > 0.004 {
                        let f = |im: RgbaImage, _w: f32, _h: f32| {
                            let (w, h) = im.dimensions();
                            let hh = h as f32 * stretch;
                            let (iw, ih) = (
                                (w as f32 * z).round() as u32,
                                (hh * if slot == "body" { 1. } else { z }).round() as u32,
                            );
                            let ch = if slot == "note" || slot == "head" {
                                hh.round() as u32
                            } else {
                                ih
                            };
                            onto(
                                &im,
                                w,
                                ch,
                                iw,
                                ih,
                                (w as i64 - iw as i64) / 2,
                                (ch as i64 - ih as i64) / 2,
                            )
                        };
                        put(
                            &mut o,
                            &mut l,
                            &s,
                            &format!("{slot}{c}"),
                            &to,
                            &format!("lane{z}{stretch}"),
                            1,
                            Some(&f),
                        )?
                    } else {
                        put(&mut o, &mut l, &s, &format!("{slot}{c}"), &to, "raw", 1, None)?
                    }
                }
            }
            if part == "holds" {
                l.push(format!("NoteBodyStyle: {}", s.setup.body));
                l.push(format!("NoteFlipWhenUpsideDownT: {}", s.setup.flip as u8))
            }
        }
        // receptors: osu! hangs them from the bottom of the screen
        if let Some(s) = side("keys") {
            let g = s.look.group("keys");
            let u = cw / s.setup.column.max(1.);
            let osu = s.setup.kind == Kind::Osu;
            let raw = osu
                && g.size == 100.
                && g.height == 100.
                && g.dy == 0.
                && s.setup.hit_line == s.line
                && (cw - s.setup.column).abs() < 0.01;
            let fix = if line_up {
                aligned(&s, notes.as_ref(), k, cw, nh, hp)
            } else {
                None
            };
            for c in 0..k {
                for (slot, end) in [("key", ""), ("keyd", "D")] {
                    let to = format!("KeyImage{c}{end}");
                    if g.off {
                        l.push(format!("{to}: fk\\none"));
                        continue;
                    }
                    if raw && fix.is_none() {
                        put(&mut o, &mut l, &s, &format!("{slot}{c}"), &to, "raw", 1, None)?;
                        continue;
                    }
                    let f = |im: RgbaImage, w: f32, h: f32| {
                        let q = match s.setup.kind {
                            Kind::Sm => (w * u, h * u),
                            Kind::Osu => (cw, h * 0.625 * u),
                            Kind::Quaver => (cw, h / w * cw),
                        };
                        let mid0 = hp - nh / 2.;
                        let own = match s.setup.kind {
                            Kind::Sm => mid0 - q.1 / 2.,
                            Kind::Osu => hp + (480. - s.setup.hit_line) * u - q.1,
                            Kind::Quaver => hp - s.setup.hit_offset * u,
                        };
                        let v = g.size * g.height / 1e4;
                        let (rh, top) = if let Some((t, m)) = fix {
                            (q.1 * t * v, m - q.1 * t * v * key_mid(&im))
                        } else {
                            (q.1 * v, mid0 + (own - mid0) * v)
                        };
                        let top = top + g.dy * u;
                        let rw = q.0 * g.size / 100.;
                        let px = im.width() as f32 / q.0.max(1.);
                        let py = 3.2;
                        let ch = ((480. - top) * py).round().max(1.);
                        let cvw = (cw * px).round().max(1.);
                        onto(
                            &im,
                            cvw as u32,
                            ch as u32,
                            (rw * px).round() as u32,
                            (rh * py).round() as u32,
                            ((cvw - rw * px) / 2.).round() as i64,
                            0,
                        )
                    };
                    put(
                        &mut o,
                        &mut l,
                        &s,
                        &format!("{slot}{c}"),
                        &to,
                        &format!("key{cw}{hp}{nh}{}{}{}{fix:?}", g.size, g.height, g.dy),
                        1,
                        Some(&f),
                    )?
                }
            }
        }
        if let Some(s) = side("stage") {
            let off = |n: &str| s.look.group(n).off;
            for (slot, to) in [
                ("left", "StageLeft"),
                ("right", "StageRight"),
                ("bottom", "StageBottom"),
                ("hint", "StageHint"),
                ("light", "StageLight"),
            ] {
                if off(slot) {
                    l.push(format!("{to}: fk\\none"));
                    continue;
                }
                if !matches!(s.slots.get(slot), Some(Slot::Has(_)) | Some(Slot::Empty)) {
                    l.push(format!("{to}: fk\\none"));
                    continue;
                }
                if s.setup.kind == Kind::Osu {
                    put(&mut o, &mut l, &s, slot, to, "raw", 1, None)?;
                    continue;
                }
                let qv = s.setup.kind == Kind::Quaver;
                let wide = whole * k as f32;
                let f = |im: RgbaImage, w: f32, h: f32| {
                    let px = 3.2;
                    match slot {
                        "left" | "right" => {
                            let uw = if qv {
                                w / h * 480.
                            } else if w <= 20. {
                                (w * 0.23).max(1.2)
                            } else {
                                w * 480. / 1080.
                            };
                            onto(&im, (uw * px).ceil() as u32, 1536, (uw * px).ceil() as u32, 1536, 0, 0)
                        }
                        "hint" => {
                            let ih = if qv { h / w * wide } else { h * 0.625 };
                            let (iw, ih) = ((wide * px) as u32, (ih * px).max(1.) as u32);
                            onto(&im, iw, if qv { ih * 2 } else { ih }, iw, ih, 0, 0)
                        }
                        "light" => {
                            let ih = if qv {
                                h / w * cw * s.setup.light_scale
                            } else {
                                h * 0.625
                            };
                            let (iw, ih) = ((cw * px) as u32, (ih * px).max(1.) as u32);
                            onto(&im, iw, ih, iw, ih, 0, 0)
                        }
                        _ => im,
                    }
                };
                put(&mut o, &mut l, &s, slot, to, &format!("stage{slot}{cw}"), 1, Some(&f))?
            }
            l.push(format!(
                "LightPosition: {:.0}",
                if s.setup.kind == Kind::Quaver {
                    hp - s.setup.hit_offset - s.setup.light_offset
                } else {
                    hp + s.setup.light_line - s.setup.hit_line
                }
                .clamp(1., 480.)
            ));
            for c in 0..k {
                let t = s.setup.tint[c].map(|v| (v * 255.).round() as u8);
                l.push(format!("ColourLight{}: {},{},{}", c + 1, t[0], t[1], t[2]))
            }
        }
        {
            let (bg, a) = side("stage").map_or((m.1.lane_color, m.0.back_alpha), |s| {
                (s.look.lane_color, s.setup.back_alpha)
            });
            for c in 0..k {
                l.push(format!(
                    "Colour{}: {},{},{},{}",
                    c + 1,
                    bg[0],
                    bg[1],
                    bg[2],
                    (a * 255.).round() as u8
                ))
            }
        }
        match side("flash") {
            Some(s) => {
                let off = s.look.group("flash").off;
                let z = s.look.group("flash").size / 100.;
                let fw = match s.setup.kind {
                    Kind::Osu => {
                        (if s.setup.flash_width > 0. {
                            s.setup.flash_width
                        } else {
                            s.setup.column
                        }) * cw
                            / s.setup.column.max(1.)
                            * z
                    }
                    _ => 30.,
                };
                for (slot, to) in [("flashn", "LightingN"), ("flashl", "LightingL")] {
                    l.push(format!("{to}Width: {}", vec![short(fw); k].join(",")));
                    if off || !matches!(s.slots.get(slot), Some(Slot::Has(_))) {
                        l.push(format!("{to}: fk\\none"));
                        continue;
                    }
                    if s.setup.kind == Kind::Osu {
                        put(&mut o, &mut l, &s, slot, to, "raw", 1, None)?;
                        continue;
                    }
                    let qv = s.setup.kind == Kind::Quaver;
                    let f = |im: RgbaImage, w: f32, h: f32| {
                        let v = z * if qv {
                            s.setup.flash_scale[(slot == "flashl") as usize] * 480. / 1080.
                        } else {
                            cw / 64.
                        };
                        let (iw, ih) = (
                            ((w * v / 0.625 * 2.).round() as u32).max(1),
                            ((h * v / 0.625 * 2.).round() as u32).max(1),
                        );
                        let down = if qv {
                            ((cw / 2. - s.setup.hit_offset) / 0.625 * 2.).round() as i64
                        } else {
                            (-(nh / 2.) / 0.625 * 2.).round() as i64
                        };
                        onto(
                            &im,
                            iw,
                            ih + 2 * down.unsigned_abs() as u32,
                            iw,
                            ih,
                            0,
                            if down > 0 { 2 * down } else { 0 },
                        )
                    };
                    put(
                        &mut o,
                        &mut l,
                        &s,
                        slot,
                        to,
                        &format!("flash{cw}{nh}{z}"),
                        if qv { 1 } else { 3 },
                        Some(&f),
                    )?
                }
            }
            None => {
                l.push("LightingN: fk\\none".into());
                l.push("LightingL: fk\\none".into())
            }
        }
        if let Some(s) = side("judge") {
            for (h, j) in [
                ("300g", "Hit300g"),
                ("300", "Hit300"),
                ("200", "Hit200"),
                ("100", "Hit100"),
                ("50", "Hit50"),
                ("0", "Hit0"),
            ] {
                if s.setup.judge_height > 0. {
                    let f = |im: RgbaImage, w: f32, h: f32| {
                        let ih = (s.setup.judge_height * 480. / 0.625 * 2.).max(2.);
                        let iw = (w / h * ih).round() as u32;
                        soft(&im, iw.clamp(1, 4096), (ih as u32).min(4096))
                    };
                    put(&mut o, &mut l, &s, &format!("hit{h}"), j, "judge", 1, Some(&f))?
                } else {
                    put(&mut o, &mut l, &s, &format!("hit{h}"), j, "raw", 1, None)?
                }
            }
            l.push(format!("ScorePosition: {:.0}", s.look.judge.y * 480.));
        }
        if let Some(s) = side("digits") {
            l.push(format!(
                "ComboPosition: {:.0}",
                if s.look.combo.on { s.look.combo.y * 480. } else { 999. }
            ));
            if k == 4 {
                for (n, tag, ends) in [
                    ("combo", "Combo", vec![]),
                    ("score", "Score", vec![(".", "dot"), ("%", "percent")]),
                ] {
                    let mut any = false;
                    let mut all: Vec<(String, String)> = (0..10).map(|i| (i.to_string(), i.to_string())).collect();
                    all.extend(ends.iter().map(|x| (x.0.to_string(), x.1.to_string())));
                    for (i, end) in all {
                        if let Some(Slot::Has(v)) = s.slots.get(&format!("{n}{i}")) {
                            let x = &v[0];
                            let small = s.setup.kind == Kind::Osu;
                            let (b, e, sharp) = if small && x.rows == 0 {
                                (
                                    s.source
                                        .skin
                                        .path(&x.file)
                                        .and_then(|p| fs::read(p).ok())
                                        .unwrap_or_default(),
                                    x.file.rsplit('.').next().unwrap_or("png").to_string(),
                                    x.file.contains("@2x."),
                                )
                            } else {
                                let Some((im, w, h)) = skin::cut_out(&s.source.skin, x) else {
                                    continue;
                                };
                                let im = soft(&im, ((w / h * 88.).round() as u32).clamp(1, 1024), 88);
                                let mut b = std::io::Cursor::new(vec![]);
                                im.write_to(&mut b, image::ImageFormat::Png)
                                    .map_err(|e| e.to_string())?;
                                (b.into_inner(), "png".into(), true)
                            };
                            if b.is_empty() {
                                continue;
                            }
                            o.add(&format!("fk/{n}-{end}{}.{e}", if sharp { "@2x" } else { "" }), &b)?;
                            any = true
                        }
                    }
                    if any {
                        fonts.push(format!("{tag}Prefix: fk\\{n}"));
                        fonts.push(format!(
                            "{tag}Overlap: {:.0}",
                            s.setup.number_overlap[(n == "score") as usize]
                        ))
                    }
                }
            }
        }
        if k == 4 {
            if let Some(s) = side("snd") {
                if !s.look.group("snd").off {
                    for (slot, to) in [("sndhit", "normal-hitnormal"), ("sndbreak", "combobreak")] {
                        if let Some(Slot::Has(v)) = s.slots.get(slot) {
                            if let Some(b) = s.source.skin.path(&v[0].file).and_then(|p| fs::read(p).ok()) {
                                o.add(&format!("{to}.{}", v[0].file.rsplit('.').next().unwrap_or("wav")), &b)?
                            }
                        }
                    }
                }
            }
        }
        l.push(String::new());
        ini.extend(l);
    }
    if !fonts.is_empty() {
        ini.push("[Fonts]".into());
        ini.extend(fonts)
    }
    let ini = ini.join("\r\n") + "\r\n";
    let files: Vec<_> = o.files.iter().map(|f| json!([f.0, f.1])).collect();
    fs::write(
        dir.join("skin.json"),
        json!({
            "v": 2,
            "meta": { "id": id, "name": name, "kind": "", "ini": ini, "texts": {}, "dims": o.dims, "total": files.len() },
            "files": files,
        }).to_string(),
    ).map_err(|e| e.to_string())
}

/// The middle of what you can see of a picture, from 0 to 1.
fn key_mid(im: &RgbaImage) -> f32 {
    let h = im.height();
    let on = |y: &u32| (0..im.width()).any(|x| im.get_pixel(x, *y)[3] > 0);
    match ((0..h).find(on), (0..h).rev().find(on)) {
        (Some(a), Some(b)) => (a + b + 1) as f32 / 2. / h as f32,
        _ => 0.5,
    }
}

/// How much taller the receptors must be, and where their middle goes, to sit around the notes.
fn aligned(s: &Side, notes: Option<&Side>, k: usize, cw: f32, nh: f32, hp: f32) -> Option<(f32, f32)> {
    let n = notes?;
    let first = |x: &Side, j: &str| {
        x.slots
            .get(j)
            .and_then(|v| v.has())
            .and_then(|l| skin::cut_out(&x.source.skin, &l[0]))
    };
    let _ = k;
    let (ni, nw, nhh) = first(n, "note0")?;
    let (ki, kw, khh) = first(s, "key0")?;
    let edge = |im: &RgbaImage| -> Option<[f32; 4]> {
        let (w, h) = im.dimensions();
        let mut b = [w, h, 0, 0];
        for (x, y, p) in im.enumerate_pixels() {
            if p[3] > 0 {
                b[0] = b[0].min(x);
                b[1] = b[1].min(y);
                b[2] = b[2].max(x + 1);
                b[3] = b[3].max(y + 1)
            }
        }
        (b[2] > b[0]).then(|| {
            [
                b[0] as f32 / w as f32,
                b[1] as f32 / h as f32,
                b[2] as f32 / w as f32,
                b[3] as f32 / h as f32,
            ]
        })
    };
    let (a, b) = (edge(&ni)?, edge(&ki)?);
    let size = |x: &Side, w: f32, h: f32, key: bool| match (x.setup.kind, key) {
        (Kind::Sm, _) => (w * cw / 64., h * cw / 64.),
        (Kind::Osu, true) => (cw, h * 0.625 * cw / x.setup.column),
        (Kind::Quaver, true) => (cw, h / w * cw),
        _ => (cw, h * x.setup.note_scale_width / x.setup.column / w * cw),
    };
    let (ns, ks) = (size(n, nw, nhh, false), size(s, kw, khh, true));
    let vis = |e: &[f32; 4], s: (f32, f32)| ((e[2] - e[0]) * s.0, (e[3] - e[1]) * s.1);
    let ((nx, ny), (kx, ky)) = (vis(&a, ns), vis(&b, ks));
    if nx < cw * 0.5 || kx < cw * 0.5 || !(0.6..1.67).contains(&(ny / nx)) || !(0.6..1.67).contains(&(ky / kx)) {
        return None;
    }
    let mid = hp - nh + (a[1] + a[3]) / 2. * nh;
    Some((kx * ny / nx / ky, mid))
}

// ---- writing a skin to a file
/// Packs a built skin, or one just as it came in, into a file other games open.
pub fn pack(s: &Skin, to: &Path) -> Result<(), String> {
    use std::io::Write;
    let v: serde_json::Value = serde_json::from_slice(&fs::read(s.dir.join("skin.json")).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let part = to.with_extension("part");
    let mut z = zip::ZipWriter::new(std::io::BufWriter::new(
        fs::File::create(&part).map_err(|e| e.to_string())?,
    ));
    let o = zip::write::SimpleFileOptions::default();
    let mut put = |n: &str, b: &[u8]| -> Result<(), String> {
        z.start_file(n, o).map_err(|e| e.to_string())?;
        z.write_all(b).map_err(|e| e.to_string())
    };
    let top = if s.kind == Kind::Sm {
        format!("{}/", crate::export::file_safe(&s.name))
    } else {
        String::new()
    };
    if let Some(i) = v["meta"]["ini"].as_str().filter(|i| !i.is_empty()) {
        put(&format!("{top}skin.ini"), i.as_bytes())?
    }
    if let Some(t) = v["meta"]["texts"].as_object() {
        for (n, x) in t {
            if n != "skin.ini" {
                put(&format!("{top}{n}"), x.as_str().unwrap_or("").as_bytes())?
            }
        }
    }
    let mut seen = std::collections::HashSet::new();
    for f in v["files"].as_array().map_or(&[][..], |x| x) {
        let (Some(p), Some(n)) = (f[0].as_str(), f[1].as_str()) else {
            continue;
        };
        if !seen.insert(p.to_string()) {
            continue;
        }
        put(
            &format!("{top}{p}"),
            &fs::read(s.dir.join(n)).map_err(|e| e.to_string())?,
        )?
    }
    drop(put);
    z.finish().map_err(|e| e.to_string())?;
    fs::rename(&part, to).map_err(|e| e.to_string())
}

/// The file ending each kind of skin uses.
pub fn ext(s: &Skin) -> &'static str {
    match s.kind {
        Kind::Osu => "osk",
        Kind::Quaver => "qs",
        Kind::Sm => "zip",
    }
}

/// The game a skin file is for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum To {
    Osu,
    Quaver,
    Etterna,
    AsItWas,
}

impl To {
    pub fn ext(self, s: &Skin) -> &'static str {
        match self {
            To::Osu => "osk",
            To::Quaver => "qs",
            To::Etterna => "zip",
            To::AsItWas => ext(s),
        }
    }
}

/// One skin for any of the games, whatever game it came from, with your changes in it. It becomes an osu! skin
/// first, so the other two only have one kind of skin to start from.
pub fn export(st: &Store, s: &Arc<Skin>, game: To, to: &Path) -> Result<(), String> {
    if game == To::AsItWas && !(s.kind == Kind::Osu && s.made_here()) {
        return pack(s, to);
    }
    let d = st.dir.join("making").join("export");
    let one = Source::new(st, s);
    let pick: HashMap<_, _> = PARTS.iter().map(|p| (p.0, one.clone())).collect();
    build(&d, "skin:export", &s.name, &pick, st.settings.line_up)?;
    let k = Skin::open(d.clone()).ok_or("The skin could not be built.")?;
    let r = match game {
        To::Quaver => for_quaver(&k, &one.looks[0], to),
        To::Etterna => for_etterna(&k, to),
        _ => pack(&k, to),
    };
    let _ = fs::remove_dir_all(&d);
    r
}

fn write_zip(to: &Path, files: &[(String, Vec<u8>)]) -> Result<(), String> {
    use std::io::Write;
    let part = to.with_extension("part");
    let mut z = zip::ZipWriter::new(std::io::BufWriter::new(
        fs::File::create(&part).map_err(|e| e.to_string())?,
    ));
    for (n, b) in files {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default())
            .map_err(|e| e.to_string())?;
        z.write_all(b).map_err(|e| e.to_string())?
    }
    z.finish().map_err(|e| e.to_string())?;
    fs::rename(&part, to).map_err(|e| e.to_string())
}

fn png(im: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut b = std::io::Cursor::new(vec![]);
    im.write_to(&mut b, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(b.into_inner())
}

/// An osu! skin laid out in its own 480 units, for turning into another game's. The bottom of a note touches `hp`.
struct Flat<'a> {
    skin: &'a Skin,
    slots: Slots,
    set: Setup,
    look: Look,
    column: f32,
    whole: f32,
    hit_line: f32,
    note_height: f32,
}

type Cut = (RgbaImage, f32, f32);

impl<'a> Flat<'a> {
    fn new(s: &'a Skin, k: usize) -> Flat<'a> {
        let (slots, set, look) = (s.slots(k), s.setup(k), s.look(k));
        let (w, whole, hp) = (set.column, set.column + set.spacing, 480. * (1. - look.line / 100.));
        let mut f = Flat {
            skin: s,
            slots,
            set,
            look,
            column: w,
            whole,
            hit_line: hp,
            note_height: w,
        };
        f.note_height = f.tall("note0").unwrap_or(w).clamp(2., 480.);
        f
    }

    fn all(&self, slot: &str) -> Vec<Cut> {
        self.slots.get(slot).and_then(|x| x.has()).map_or(vec![], |l| {
            l.iter()
                .filter_map(|x| skin::cut_out(self.skin, x))
                .filter(|c| c.0.width() * c.0.height() > 4)
                .collect()
        })
    }

    fn first(&self, slot: &str) -> Option<Cut> {
        self.all(slot).into_iter().next()
    }

    /// How high a note, head or tail is.
    fn tall(&self, slot: &str) -> Option<f32> {
        self.first(slot).map(|c| c.2 * self.set.note_scale_width / c.1)
    }

    /// The piece of a hold's body that repeats, one column wide and one high.
    fn body(&self, c: usize) -> Option<RgbaImage> {
        let (im, w, h) = self.first(&format!("body{c}"))?;
        let (iw, ih) = im.dimensions();
        if h <= w * 1.5 {
            return Some(im);
        }
        let q = (iw as f32 * w / w) as u32;
        let q = q.clamp(1, ih);
        Some(imageops::crop_imm(&im, 0, (ih - q) / 2, iw, q).to_image())
    }

    /// The end of a hold, pointing up, with its bottom where a note's would be, and how high it is. The body stops
    /// half a note above that. Some skins draw the end into a very long body; then it is cut out of there.
    fn end(&self, c: usize) -> Option<(RgbaImage, f32)> {
        if let Some((mut im, w, h)) = self.first(&format!("tail{c}")) {
            if self.set.flip {
                imageops::flip_vertical_in_place(&mut im)
            }
            if rows(&im).is_some() {
                return Some((im, h * self.set.note_scale_width / w));
            }
        }
        let (im, w, h) = self.first(&format!("body{c}"))?;
        if h < w * 3. {
            return None;
        }
        let (iw, ih) = im.dimensions();
        let top = (0..ih).find(|&y| (0..iw).any(|x| im.get_pixel(x, y)[3] > 30))?;
        let part = (iw / 2).max(1);
        if top + part * 2 > ih {
            return None;
        }
        let wide = |y: u32| (0..iw).filter(|&x| im.get_pixel(x, y)[3] > 30).count() as f32;
        if wide(top) > wide(top + part) * 0.9 {
            return None;
        }
        let q = iw as f32 / self.column;
        let below = (self.note_height / 2. * q).round() as u32;
        let mut o = RgbaImage::new(iw, below + part);
        imageops::replace(&mut o, &imageops::crop_imm(&im, 0, top, iw, part).to_image(), 0, 0);
        Some((o, self.note_height / 2. + self.column / 2.))
    }

    /// A receptor and where its top is.
    fn key(&self, slot: &str) -> Option<(RgbaImage, f32, f32)> {
        let (im, _, h) = self.all(slot).pop()?;
        let full = h * 0.625;
        Some((im, 480. - full, full))
    }

    /// The part of the screen all receptors fit in.
    fn keys(&self, k: usize) -> Option<(f32, f32)> {
        let mut o: Option<(f32, f32)> = None;
        for c in 0..k {
            for j in ["key", "keyd"] {
                if let Some((im, top, full)) = self.key(&format!("{j}{c}")) {
                    let r = rows(&im)?;
                    let (a, b) = (top + r.0 * full, top + r.1 * full);
                    o = Some(o.map_or((a, b), |x| (x.0.min(a), x.1.max(b))))
                }
            }
        }
        o
    }
}

/// The rows of a picture that have something in them, from 0 to 1.
fn rows(im: &RgbaImage) -> Option<(f32, f32)> {
    let h = im.height();
    let on = |y: &u32| (0..im.width()).any(|x| im.get_pixel(x, *y)[3] > 4);
    let a = (0..h).find(on)?;
    let b = (0..h).rev().find(on)?;
    Some((a as f32 / h as f32, (b + 1) as f32 / h as f32))
}

/// An empty picture to put others on, measured in units with `q` pixels each.
struct Board {
    picture: RgbaImage,
    pixels_per_unit: f32,
}

impl Board {
    fn new(w: f32, h: f32, q: f32) -> Board {
        Board {
            picture: RgbaImage::new(
                ((w * q).round() as u32).clamp(1, 4096),
                ((h * q).round() as u32).clamp(1, 4096),
            ),
            pixels_per_unit: q,
        }
    }

    fn put(mut self, im: &RgbaImage, x: f32, y: f32, w: f32, h: f32, flip: bool) -> Board {
        let q = self.pixels_per_unit;
        let (a, b) = (
            ((w * q).round() as u32).clamp(1, 4096),
            ((h * q).round() as u32).clamp(1, 16000),
        );
        let mut i = if im.dimensions() == (a, b) {
            im.clone()
        } else {
            soft(im, a, b)
        };
        if flip {
            imageops::flip_vertical_in_place(&mut i)
        }
        imageops::overlay(&mut self.picture, &i, (x * q).round() as i64, (y * q).round() as i64);
        self
    }
}

/// Quaver measures in 1080 lines and hangs receptors by their size, so everything is drawn again to fit.
fn for_quaver(s: &Skin, look: &Look, to: &Path) -> Result<(), String> {
    let f = Flat::new(s, 4);
    let q = 4.;
    let px = 1080. / 480.;
    let mut o: Vec<(String, Vec<u8>)> = vec![];
    let one = png(&RgbaImage::new(1, 1))?;
    let n = |v: f32| (v * px).round();
    let col = n(f.column).max(1.);
    let mut ini = vec![
        format!("ColumnSize = {col}"),
        format!("NotePadding = {}", n(f.whole - f.column)),
        "WidthForNoteHeightScale = 0".into(),
        "DefaultSkin = Circles".into(),
        "ColorObjectsBySnapDistance = False".into(),
        "UseHitObjectSheet = False".into(),
        "FlipNoteImagesOnUpscroll = False".into(),
        "FlipNoteEndImagesOnUpscroll = True".into(),
        format!(
            "ReceptorsOverHitObjects = {}",
            if f.set.keys_under_notes { "False" } else { "True" }
        ),
    ];
    let mut ends = false;
    for c in 0..4 {
        let l = c + 1;
        let mut put = |n: String, b: Vec<u8>| o.push((format!("4k/{n}.png"), b));
        for (j, name) in [("note", "note-hitobject"), ("head", "note-holdhitobject")] {
            let b = match f.first(&format!("{j}{c}")) {
                Some((im, w, h)) => {
                    let t = h * f.set.note_scale_width / w;
                    png(&Board::new(f.column, t, q).put(&im, 0., 0., f.column, t, false).picture)?
                }
                None => one.clone(),
            };
            put(format!("HitObjects/{name}-{l}"), b)
        }
        put(
            format!("HitObjects/note-holdbody-{l}"),
            match f.body(c) {
                Some(im) => png(&Board::new(f.column, f.column, q)
                    .put(&im, 0., 0., f.column, f.column, false)
                    .picture)?,
                None => one.clone(),
            },
        );
        // Quaver ends the body in the middle of this picture, osu! in the middle of the head
        let end = match f.end(c) {
            Some((im, t)) => {
                let a = rows(&im).map_or(0., |x| x.0) * t;
                let high = (t - a + 0.5).max(f.note_height);
                ends = true;
                png(&Board::new(f.column, high, q)
                    .put(&im, 0., high - t, f.column, t, false)
                    .picture)?
            }
            None => one.clone(),
        };
        put(format!("HitObjects/note-holdend-{l}"), end);
    }
    ini.push(format!("DrawLongNoteEnd = {}", if ends { "True" } else { "False" }));
    let (a, b) = f.keys(4).unwrap_or((f.hit_line - f.note_height, f.hit_line));
    let b = b.max(a + 1.);
    for c in 0..4 {
        for (j, name) in [("key", "up"), ("keyd", "down")] {
            let im = f.key(&format!("{j}{c}"));
            let b = match im {
                Some((im, top, full)) => png(&Board::new(f.column, b - a, q)
                    .put(&im, 0., top - a, f.column, full, false)
                    .picture)?,
                None => one.clone(),
            };
            o.push((format!("4k/Receptors/receptor-{name}-{}.png", c + 1), b))
        }
    }
    let drawn = col * (((b - a) * q).round().max(1.) / (f.column * q).round().max(1.));
    let below = (1080. - n(b)).round();
    let hit = f.hit_line * px;
    ini.push(format!("ReceptorPosOffsetY = {below}"));
    let hpo = (hit - (1080. - below - drawn)).round();
    ini.push(format!("HitPosOffsetY = {hpo}"));
    let hpo = hpo / px;
    for (j, name) in [("left", "left-border"), ("right", "right-border")] {
        o.push((
            format!("4k/Stage/stage-{name}.png"),
            match f.first(j) {
                Some((im, w, _)) => png(&soft(&im, ((w * 0.625 * px).round() as u32).clamp(1, 1920), 1080))?,
                None => one.clone(),
            },
        ))
    }
    o.push((
        "4k/Stage/stage-hitposition-overlay.png".into(),
        match f.first("hint") {
            Some((im, _, h)) => {
                let (w, h) = (f.whole * 4., h * 0.625);
                png(&Board::new(w, (h / 2.).max(1.), px)
                    .put(&im, 0., 0., w, h, false)
                    .picture)?
            }
            None => one.clone(),
        },
    ));
    o.push(("4k/Stage/stage-distant-overlay.png".into(), one.clone()));
    {
        let g = f.look.lane_color;
        o.push((
            "4k/Stage/stage-bgmask.png".into(),
            png(&RgbaImage::from_pixel(32, 32, image::Rgba([g[0], g[1], g[2], 255])))?,
        ));
        ini.push(format!("BgMaskAlpha = {}", short(f.set.back_alpha)));
        ini.push("BgMaskPadding = 0".into())
    }
    o.push((
        "4k/Lighting/column-lighting.png".into(),
        match f.first("light") {
            Some((im, _, h)) => {
                let h = (h * 0.625).min(480.);
                png(&Board::new(f.column, h, 2.).put(&im, 0., 0., f.column, h, false).picture)?
            }
            None => one.clone(),
        },
    ));
    ini.push("ColumnLightingScale = 1".into());
    ini.push(format!(
        "ColumnLightingOffsetY = {}",
        n(f.hit_line - f.set.light_line - hpo)
    ));
    for c in 0..4 {
        let t = f.set.tint[c].map(|v| (v * 255.).round());
        ini.push(format!("ColumnColor{} = {},{},{}", c + 1, t[0], t[1], t[2]))
    }
    // hit flashes: osu! puts them on the hit line, Quaver on the middle of the receptor
    for (j, name, key) in [
        ("flashn", "hitlighting", "HitLighting"),
        ("flashl", "holdlighting", "HoldLighting"),
    ] {
        let l = f.all(j);
        let shown = l.iter().any(|x| rows(&x.0).is_some());
        if !shown {
            o.push((format!("4k/Lighting/{name}.png"), one.clone()));
            ini.push(format!("{key}Scale = 0"));
            continue;
        }
        let v = if f.set.flash_width > 0. {
            f.set.flash_width
        } else {
            f.set.column
        } / 30.
            * 0.625;
        let (mw, mh) = l.iter().fold((1f32, 1f32), |a, x| (a.0.max(x.1), a.1.max(x.2)));
        let down = hpo - f.column / 2.;
        let (w, h) = (mw * v, mh * v + 2. * down.abs());
        let step = l.len().div_ceil(16);
        let l: Vec<&Cut> = l.iter().step_by(step).collect();
        let q = (6000. / (w * l.len() as f32)).min(2.25);
        let (cw, ch) = (((w * q).round() as u32).max(1), ((h * q).round() as u32).max(1));
        let mut sheet = RgbaImage::new(cw * l.len() as u32, ch);
        for (i, (im, iw, ih)) in l.iter().enumerate() {
            let b = Board::new(w, h, q).put(im, (w - iw * v) / 2., (h - ih * v) / 2. + down, iw * v, ih * v, false);
            imageops::replace(&mut sheet, &b.picture, (cw * i as u32) as i64, 0)
        }
        o.push((format!("4k/Lighting/{name}@1x{}.png", l.len()), png(&sheet)?));
        ini.push(format!("{key}Scale = {:.0}", 100. * px / q));
        ini.push(format!("{key}Fps = {}", (60 / step).max(1)));
    }
    let hits: Vec<(&str, Option<Cut>)> = [
        ("300g", "marv"),
        ("300", "perf"),
        ("200", "great"),
        ("100", "good"),
        ("50", "okay"),
        ("0", "miss"),
    ]
    .map(|(a, b)| (b, f.first(&format!("hit{a}"))))
    .into_iter()
    .collect();
    let high = hits.iter().filter_map(|x| x.1.as_ref()).fold(0f32, |a, x| a.max(x.2));
    for (name, c) in &hits {
        match c {
            Some((im, w, h)) => {
                let q = (im.width() as f32 / w).clamp(1., 4.);
                o.push((
                    format!("Judgements/judge-{name}.png"),
                    png(&Board::new(*w, high, q)
                        .put(im, 0., (high - h) / 2., *w, *h, false)
                        .picture)?,
                ))
            }
            None if high > 0. => o.push((format!("Judgements/judge-{name}.png"), one.clone())),
            _ => {}
        }
    }
    if high > 0. {
        ini.push(format!("JudgementHitBurstScale = {}", n(high * 0.625)))
    }
    ini.push(format!("JudgementBurstPosY = {:.0}", (look.judge.y - 0.5) * 1080.));
    for (j, over, key, on, ends) in [
        (
            "combo",
            f.set.number_overlap[0],
            "ComboDisplayScale",
            look.combo.on,
            vec![],
        ),
        (
            "score",
            f.set.number_overlap[1],
            "AccuracyDisplayScale",
            look.score.on,
            vec![(".", "decimal"), ("%", "percent")],
        ),
    ] {
        let mut all: Vec<(String, String)> = (0..10).map(|i| (i.to_string(), i.to_string())).collect();
        all.extend(ends.iter().map(|x| (x.0.to_string(), x.1.to_string())));
        let l: Vec<(String, Cut)> = all
            .into_iter()
            .filter_map(|(a, b)| f.first(&format!("{j}{a}")).map(|c| (b, c)))
            .collect();
        if l.is_empty() {
            continue;
        }
        let q = l
            .iter()
            .map(|x| x.1 .0.width() as f32 / x.1 .1)
            .fold(1f32, f32::max)
            .min(4.);
        let high = l.iter().map(|x| x.1 .2).fold(1f32, f32::max);
        // osu! lets numbers overlap, Quaver doesn't, so what overlaps is cut off
        let left = l
            .iter()
            .filter_map(|x| {
                let im = &x.1 .0;
                (0..im.width())
                    .find(|&a| (0..im.height()).any(|b| im.get_pixel(a, b)[3] > 4))
                    .map(|a| a as f32 / im.width() as f32 * x.1 .1)
            })
            .fold(f32::MAX, f32::min);
        let left = if over > 0. && left < f32::MAX {
            left.min(over)
        } else {
            0.
        };
        for (name, (im, w, h)) in &l {
            let w2 = (w - over).max(1.);
            if rows(im).is_none() {
                o.push((
                    format!("Numbers/{j}-{name}.png"),
                    png(&RgbaImage::new(1, ((high * q).round() as u32).max(1)))?,
                ));
                continue;
            }
            o.push((
                format!("Numbers/{j}-{name}.png"),
                png(&Board::new(w2, high, q)
                    .put(
                        im,
                        if over < 0. { -over / 2. } else { -left },
                        (high - h) / 2.,
                        *w,
                        *h,
                        false,
                    )
                    .picture)?,
            ))
        }
        ini.push(format!(
            "{key} = {}",
            if on { (100. * 0.625 * px / q).round() } else { 0. }
        ));
    }
    ini.push(format!("ComboPosY = {:.0}", (look.combo.y - 0.5) * 1080.));
    for (j, name) in [("sndhit", "sound-hit"), ("sndbreak", "sound-combobreak")] {
        if let Some(Slot::Has(v)) = f.slots.get(j) {
            if let Some(b) = s.path(&v[0].file).and_then(|p| fs::read(p).ok()) {
                o.push((
                    format!("SFX/{name}.{}", v[0].file.rsplit('.').next().unwrap_or("wav")),
                    b,
                ))
            }
        }
    }
    o.insert(
        0,
        (
            "skin.ini".into(),
            format!(
                "[General]\r\nName = {}\r\nAuthor = Made in Featherkey\r\nVersion = 1.0\r\n\r\n[4K]\r\n{}\r\n",
                s.name.replace(['\r', '\n'], " "),
                ini.join("\r\n")
            )
            .into_bytes(),
        ),
    );
    write_zip(to, &o)
}

/// Etterna's lanes are 64 wide and everything sits on the middle of the receptor. Its skins are small programs; this
/// one only says which picture goes where.
fn for_etterna(s: &Skin, to: &Path) -> Result<(), String> {
    let top = crate::export::file_safe(&s.name);
    let mut o: Vec<(String, Vec<u8>)> = vec![];
    let q = 4.;
    let (four, six) = (Flat::new(s, 4), Flat::new(s, 6));
    let mut flash = false;
    let mut hold = false;
    for (f, c, dir) in [
        (&four, 0, "Left"),
        (&four, 1, "Down"),
        (&four, 2, "Up"),
        (&four, 3, "Right"),
        (&six, 1, "UpLeft"),
        (&six, 4, "UpRight"),
    ] {
        let e = 64. / f.whole;
        let (w, x) = (f.column * e, (64. - f.column * e) / 2.);
        let mut put = |n: String, h: f32, b: &RgbaImage| -> Result<(), String> {
            o.push((format!("{top}/{n} 1x1 (res 64x{h:.0}).png"), png(b)?));
            Ok(())
        };
        for (j, name) in [("note", "Tap Note"), ("head", "Hold Head")] {
            let c = f.first(&format!("{j}{c}"));
            let t = c.as_ref().map_or(1., |(_, w, h)| h * f.set.note_scale_width / w * e);
            let high = (t.max(64.) / 2.).ceil() * 2.;
            let b = Board::new(64., high, q);
            put(
                format!("{dir} {name}"),
                high,
                &match &c {
                    Some((im, _, _)) => b.put(im, x, (high - t) / 2., w, t, false),
                    None => b,
                }
                .picture,
            )?
        }
        // a hold runs down: the body, then an end that reaches from half a lane before its middle to half a lane
        // past it
        let body = f.body(c);
        let b = Board::new(64., 64., q);
        put(
            format!("{dir} Hold Body Active"),
            64.,
            &match &body {
                Some(im) => b.put(im, x, 0., w, 64., false),
                None => b,
            }
            .picture,
        )?;
        let mut b = Board::new(64., 64., q);
        let half = f.note_height * e / 2.;
        if let Some((im, t)) = f.end(c) {
            let t = t * e;
            if let Some(im) = &body {
                let cut = imageops::crop_imm(im, 0, 0, im.width(), (im.height() / 2).max(1)).to_image();
                b = b.put(&cut, x, 0., w, 32., false)
            }
            b = b.put(&im, x, 32. - half, w, t, true)
        } else if let Some(im) = &body {
            b = b.put(
                &imageops::crop_imm(im, 0, 0, im.width(), (im.height() / 2).max(1)).to_image(),
                x,
                0.,
                w,
                32.,
                false,
            )
        }
        put(format!("{dir} Hold BottomCap Active"), 64., &b.picture)?;
        let mid = f.hit_line - f.note_height / 2.;
        let reach = f
            .keys(if f.whole == four.whole && std::ptr::eq(f, &four) {
                4
            } else {
                6
            })
            .map_or(32., |(a, b)| (mid - a).max(b - mid))
            * e;
        let high = (reach.clamp(32., 256.)).ceil() * 2.;
        for (j, name) in [("key", "Go Receptor"), ("keyd", "Press Receptor")] {
            let b = Board::new(64., high, q);
            put(
                format!("_{} {name}", dir),
                high,
                &match f.key(&format!("{j}{c}")) {
                    Some((im, top, full)) => b.put(&im, x, high / 2. + (top - mid) * e, w, full * e, false),
                    None => b,
                }
                .picture,
            )?
        }
        o.push((
            format!("{top}/{dir} Receptor.lua"),
            format!("return Def.ActorFrame {{\r\n\tDef.Sprite {{\r\n\t\tTexture = NOTESKIN:GetPath(\"_{dir}\", \"Go Receptor\"),\r\n\t\tInitCommand = function(self) self:visible(true) end,\r\n\t\tPressCommand = function(self) self:visible(false) end,\r\n\t\tLiftCommand = function(self) self:visible(true) end\r\n\t}},\r\n\tDef.Sprite {{\r\n\t\tTexture = NOTESKIN:GetPath(\"_{dir}\", \"Press Receptor\"),\r\n\t\tInitCommand = function(self) self:visible(false) end,\r\n\t\tPressCommand = function(self) self:visible(true) end,\r\n\t\tLiftCommand = function(self) self:visible(false) end\r\n\t}}\r\n}}\r\n").into_bytes(),
        ));
    }
    for (j, name) in [("flashn", "Tap Explosion Bright"), ("flashl", "Hold Explosion")] {
        let l = four.all(j);
        let bright = |c: &Cut| {
            c.0.pixels()
                .map(|p| p[3] as u64 * (p[0] as u64 + p[1] as u64 + p[2] as u64))
                .sum::<u64>()
        };
        let Some((im, w, h)) = l.iter().filter(|c| rows(&c.0).is_some()).max_by_key(|c| bright(c)) else {
            continue;
        };
        let v = if four.set.flash_width > 0. {
            four.set.flash_width
        } else {
            four.set.column
        } / 30.
            * 0.625
            * 64.
            / four.whole;
        let (w, h) = ((w * v).ceil().clamp(2., 512.), (h * v).ceil().clamp(2., 512.));
        let low = (four.note_height * 64. / four.whole).round(); /* osu! has its middle on the hit line, half a note further down */
        if j == "flashn" {
            flash = true
        } else {
            hold = true
        }
        o.push((
            format!("{top}/Down {name} 1x1 (res {w:.0}x{:.0}).png", h + low),
            png(&Board::new(w, h + low, 2.).put(im, 0., low, w, h, false).picture)?,
        ))
    }
    o.push((
        format!("{top}/NoteSkin.lua"),
        ETTERNA_LUA
            .replace("FLASH", if flash { "false" } else { "true" })
            .replace("HOLDING", if hold { "false" } else { "true" })
            .replace('\n', "\r\n")
            .into_bytes(),
    ));
    o.push((format!("{top}/metrics.ini"), etterna_metrics().into_bytes()));
    write_zip(to, &o)
}

const ETTERNA_LUA: &str = r#"-- Made in Featherkey. Every lane has its own pictures, so nothing is turned or shared.
local skin = {}

skin.ButtonRedir = {
	Center = "Down"
}

skin.ElementRedir = {
	["Tap Fake"] = "Tap Note",
	["Tap Explosion Dim"] = "Tap Explosion Bright",
	["Roll Explosion"] = "Hold Explosion",
	["Hold Body Inactive"] = "Hold Body Active",
	["Hold BottomCap Inactive"] = "Hold BottomCap Active",
	["Roll Body Active"] = "Hold Body Active",
	["Roll Body Inactive"] = "Hold Body Active",
	["Roll BottomCap Active"] = "Hold BottomCap Active",
	["Roll BottomCap Inactive"] = "Hold BottomCap Active"
}

skin.Blank = {
	["Tap Explosion Bright"] = FLASH,
	["Tap Explosion Dim"] = FLASH,
	["Hold Explosion"] = HOLDING,
	["Roll Explosion"] = HOLDING,
	["Hold TopCap Active"] = true,
	["Hold TopCap Inactive"] = true,
	["Roll TopCap Active"] = true,
	["Roll TopCap Inactive"] = true,
	["Hold Tail Active"] = true,
	["Hold Tail Inactive"] = true,
	["Roll Tail Active"] = true,
	["Roll Tail Inactive"] = true
}

function skin.Load()
	local sButton = Var "Button"
	local sElement = Var "Element"

	if skin.Blank[sElement] then
		if Var "SpriteOnly" then
			return LoadActor(NOTESKIN:GetPath("", "_blank"))
		end
		return Def.Actor {}
	end

	local Button = skin.ButtonRedir[sButton] or sButton
	local Element = skin.ElementRedir[sElement] or sElement
	if string.find(sElement, "Head") then
		Element = "Hold Head"
	end
	if string.find(sElement, "Explosion") and sElement ~= "Explosion" then
		Button = "Down"
	end

	return LoadActor(NOTESKIN:GetPath(Button, Element))
end

return skin
"#;
/// Nothing here colors notes by beat or animates them, and a hold's body stops half a lane before its end, where the
/// end picture starts.
fn etterna_metrics() -> String {
    let mut l: Vec<String> = [
        "[Global]",
        "FallbackNoteSkin=common",
        "",
        "[NoteDisplay]",
        "AnimationIsBeatBased=1",
    ]
    .map(String::from)
    .to_vec();
    for t in [
        "TapNote",
        "HoldHead",
        "HoldTopCap",
        "HoldBody",
        "HoldBottomCap",
        "HoldTail",
        "RollHead",
        "RollTopCap",
        "RollBody",
        "RollBottomCap",
        "RollTail",
        "TapFake",
    ] {
        l.push(format!("{t}AnimationLength=1"));
        l.push(format!("{t}AnimationIsVivid=0"));
        for x in ["AdditionTextureCoordOffset", "NoteColorTextureCoordSpacing"] {
            for a in ["X", "Y"] {
                l.push(format!("{t}{x}{a}=0"))
            }
        }
    }
    l.extend(
        [
            "DrawHoldHeadForTapsOnSameRow=1",
            "DrawRollHeadForTapsOnSameRow=1",
            "TapHoldRollOnRowMeansHold=1",
            "StartDrawingHoldBodyOffsetFromHead=0",
            "StopDrawingHoldBodyOffsetFromTail=-32",
            "HoldLetGoGrayPercent=0.25",
            "UseLighting=0",
            "HoldHeadIsAboveWavyParts=1",
            "HoldTailIsAboveWavyParts=1",
            "HoldActiveIsAddLayer=0",
            "FlipHoldBodyWhenReverse=1",
            "FlipHeadAndTailWhenReverse=0",
            "TopHoldAnchorWhenReverse=1",
            "",
        ]
        .map(String::from),
    );
    for g in ["GhostArrowDim", "GhostArrowBright"] {
        l.push(format!("[{g}]"));
        for (n, v) in [
            ("None", ""),
            ("HitMine", ""),
            ("AvoidMine", ""),
            ("Miss", ""),
            ("LetGo", ""),
        ] {
            l.push(format!("{n}Command={v}"))
        }
        for n in ["W5", "W4", "W3", "W2", "W1", "Held"] {
            l.push(format!(
                "{n}Command=stoptweening;blend,'BlendMode_Add';diffuse,1,1,1,1;zoom,1;linear,0.2;diffusealpha,0"
            ))
        }
        l.push(String::new())
    }
    l.push("[ReceptorArrow]".into());
    for n in ["None", "Press", "Lift", "W5", "W4", "W3", "W2", "W1"] {
        l.push(format!("{n}Command="))
    }
    l.extend(
        [
            "",
            "[HoldGhostArrow]",
            "HoldingOnCommand=visible,true",
            "HoldingOffCommand=visible,false",
            "RollOnCommand=visible,true",
            "RollOffCommand=visible,false",
            "",
        ]
        .map(String::from),
    );
    l.join("\r\n")
}
