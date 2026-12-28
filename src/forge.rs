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
                .map(|&k| st.set.look_of(&format!("{}:{k}", s.id), s.look(k)))
                .collect(),
        }
    }
}

struct Side {
    src: Source,
    slots: Slots,
    set: Setup,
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

    /// Puts pictures in and returns the name to use in skin.ini. The same ones are only kept once.
    fn pictures(
        &mut self,
        src: &Source,
        l: &[Spec],
        how: &str,
        every: usize,
        change: Option<&dyn Fn(RgbaImage, f32, f32) -> RgbaImage>,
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
        .ok_or("Pick a skin for at least one part.")?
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
                    set,
                    look,
                    src: s.clone(),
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
        let cw = whole * m.0.w / (m.0.w + m.0.sp);
        let gap = whole - cw;
        let tall = |s: &Side| {
            s.slots
                .iter()
                .filter(|x| x.0.starts_with("note") && !x.0.contains(':'))
                .find_map(|x| x.1.has())
                .and_then(|l| skin::cut_out(&s.src.skin, &l[0]))
                .map_or(cw, |(_, w, h)| {
                    if s.set.kind == Kind::Sm {
                        h * cw / 64.
                    } else {
                        h * s.set.high / w * cw / s.set.w
                    }
                })
        };
        let notes = side("notes");
        let nh = notes.as_ref().map_or(cw, &tall);
        let line = 480. * (1. - m.1.line / 100.);
        let hp = if sm { line + nh / 2. } else { line }.min(480.);
        let mut l = vec![
            "[Mania]".to_string(),
            format!("Keys: {k}"),
            format!("ColumnStart: {:.0}", ((854. - whole * k as f32) / 2.).max(0.)),
            format!("ColumnWidth: {}", vec![format!("{cw:.2}"); k].join(",")),
            format!("ColumnSpacing: {}", vec![format!("{gap:.2}"); k - 1].join(",")),
            format!("WidthForNoteHeightScale: {cw:.2}"),
            format!("ColumnLineWidth: {}", vec!["0"; k + 1].join(",")),
            "BarlineHeight: 0".into(),
            "JudgementLine: 0".into(),
            format!("HitPosition: {hp:.1}"),
            format!("KeysUnderNotes: {}", m.0.under as u8),
            format!("UpsideDown: {}", m.1.up as u8),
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
                    let n = o.pictures(&s.src, v, how, every, f)?;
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
            let ratio = if s.set.kind == Kind::Sm {
                1.
            } else {
                s.set.high / s.set.w
            };
            for (slot, end, grp) in jobs {
                let g = s.look.group(grp);
                let z = g.s / 100.;
                let stretch = if slot == "body" { 1. } else { ratio };
                let head = s
                    .slots
                    .get("head0")
                    .and_then(|v| v.has())
                    .and_then(|l| skin::cut_out(&s.src.skin, &l[0]))
                    .map_or(32., |x| x.2 / 2.); // a hold's body ends at the middle of its tail
                for c in 0..k {
                    let to = format!("NoteImage{c}{end}");
                    if g.off {
                        l.push(format!("{to}: fk\\none"));
                        continue;
                    }
                    if s.set.kind == Kind::Sm {
                        let f = |im: RgbaImage, w: f32, _h: f32| {
                            let q = im.width() as f32 / w;
                            let cv = (64. * q).round() as u32;
                            let (iw, ih) = (
                                (im.width() as f32 * z).round() as u32,
                                (im.height() as f32 * if slot == "body" { 1. } else { z }).round() as u32,
                            );
                            if slot == "tail" {
                                let more = (head * q) as i64 - (q * 1.5).ceil() as i64;
                                return onto(
                                    &im,
                                    cv,
                                    ih + more.max(0) as u32,
                                    iw,
                                    ih,
                                    (cv as i64 - iw as i64) / 2,
                                    if s.set.flip { more.max(0) } else { 0 },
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
                l.push(format!("NoteBodyStyle: {}", s.set.body));
                l.push(format!("NoteFlipWhenUpsideDownT: {}", s.set.flip as u8))
            }
        }
        // receptors: osu! hangs them from the bottom of the screen
        if let Some(s) = side("keys") {
            let g = s.look.group("keys");
            let u = cw / s.set.w.max(1.);
            let osu = s.set.kind == Kind::Osu;
            let raw =
                osu && g.s == 100. && g.h == 100. && g.dy == 0. && s.set.hp == s.line && (cw - s.set.w).abs() < 0.01;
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
                        let q = match s.set.kind {
                            Kind::Sm => (w * u, h * u),
                            Kind::Osu => (cw, h * 0.625 * u),
                            Kind::Quaver => (cw, h / w * cw),
                        };
                        let mid0 = hp - nh / 2.;
                        let own = match s.set.kind {
                            Kind::Sm => mid0 - q.1 / 2.,
                            Kind::Osu => hp + (480. - s.set.hp) * u - q.1,
                            Kind::Quaver => hp - s.set.hpo * u,
                        };
                        let v = g.s * g.h / 1e4;
                        let (rh, top) = if let Some((t, m)) = fix {
                            (q.1 * t * v, m - q.1 * t * v * key_mid(&im))
                        } else {
                            (q.1 * v, mid0 + (own - mid0) * v)
                        };
                        let top = top + g.dy * u;
                        let rw = q.0 * g.s / 100.;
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
                        &format!("key{cw}{hp}{nh}{}{}{}{fix:?}", g.s, g.h, g.dy),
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
                    if slot != "bottom" {
                        l.push(format!("{to}: fk\\none"))
                    }
                    continue;
                }
                if s.set.kind == Kind::Osu {
                    put(&mut o, &mut l, &s, slot, to, "raw", 1, None)?;
                    continue;
                }
                let qv = s.set.kind == Kind::Quaver;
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
                            let ih = if qv { h / w * cw * s.set.ls } else { h * 0.625 };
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
                if s.set.kind == Kind::Quaver {
                    hp - s.set.hpo - s.set.lo
                } else {
                    hp + s.set.lp - s.set.hp
                }
                .clamp(1., 480.)
            ));
            for c in 0..k {
                let t = s.set.tint[c].map(|v| (v * 255.).round() as u8);
                l.push(format!("ColourLight{}: {},{},{}", c + 1, t[0], t[1], t[2]))
            }
        }
        {
            let (bg, a) = side("stage").map_or((m.1.bg, m.0.bga), |s| (s.look.bg, s.set.bga));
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
                let z = s.look.group("flash").s / 100.;
                let fw = match s.set.kind {
                    Kind::Osu => (if s.set.fw > 0. { s.set.fw } else { s.set.w }) * cw / s.set.w.max(1.) * z,
                    _ => 30.,
                };
                for (slot, to) in [("flashn", "LightingN"), ("flashl", "LightingL")] {
                    l.push(format!("{to}Width: {}", vec![format!("{fw:.1}"); k].join(",")));
                    if off || !matches!(s.slots.get(slot), Some(Slot::Has(_))) {
                        l.push(format!("{to}: fk\\none"));
                        continue;
                    }
                    if s.set.kind == Kind::Osu {
                        put(&mut o, &mut l, &s, slot, to, "raw", 1, None)?;
                        continue;
                    }
                    let qv = s.set.kind == Kind::Quaver;
                    let f = |im: RgbaImage, w: f32, h: f32| {
                        let v = z * if qv {
                            s.set.hls[(slot == "flashl") as usize] * 480. / 1080.
                        } else {
                            cw / 64.
                        };
                        let (iw, ih) = (
                            ((w * v / 0.625 * 2.).round() as u32).max(1),
                            ((h * v / 0.625 * 2.).round() as u32).max(1),
                        );
                        let down = if qv {
                            ((cw / 2. - s.set.hpo) / 0.625 * 2.).round() as i64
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
                if s.set.jh > 0. {
                    let f = |im: RgbaImage, w: f32, h: f32| {
                        let ih = (s.set.jh * 480. / 0.625 * 2.).max(2.);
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
                            let small = s.set.kind == Kind::Osu;
                            let (b, e, sharp) = if small && x.rows == 0 {
                                (
                                    s.src
                                        .skin
                                        .path(&x.file)
                                        .and_then(|p| fs::read(p).ok())
                                        .unwrap_or_default(),
                                    x.file.rsplit('.').next().unwrap_or("png").to_string(),
                                    x.file.contains("@2x."),
                                )
                            } else {
                                let Some((im, w, h)) = skin::cut_out(&s.src.skin, x) else {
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
                        fonts.push(format!("{tag}Overlap: {}", s.set.over[(n == "score") as usize]))
                    }
                }
            }
        }
        if k == 4 {
            if let Some(s) = side("snd") {
                if !s.look.group("snd").off {
                    for (slot, to) in [("sndhit", "normal-hitnormal"), ("sndbreak", "combobreak")] {
                        if let Some(Slot::Has(v)) = s.slots.get(slot) {
                            if let Some(b) = s.src.skin.path(&v[0].file).and_then(|p| fs::read(p).ok()) {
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
    fs::write(dir.join("skin.json"), json!({ "v": 2, "meta": { "id": id, "name": name, "kind": "", "ini": ini, "texts": {}, "dims": o.dims, "total": files.len() }, "files": files }).to_string()).map_err(|e| e.to_string())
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
            .and_then(|l| skin::cut_out(&x.src.skin, &l[0]))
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
    let size = |x: &Side, w: f32, h: f32, key: bool| match (x.set.kind, key) {
        (Kind::Sm, _) => (w * cw / 64., h * cw / 64.),
        (Kind::Osu, true) => (cw, h * 0.625 * cw / x.set.w),
        (Kind::Quaver, true) => (cw, h / w * cw),
        _ => (cw, h * x.set.high / x.set.w / w * cw),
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

/// One skin for osu!, whatever game it came from, with your changes in it.
pub fn for_osu(st: &Store, s: &Arc<Skin>, to: &Path) -> Result<(), String> {
    let d = st.dir.join("making").join("export");
    let one = Source::new(st, s);
    let pick: HashMap<_, _> = PARTS.iter().map(|p| (p.0, one.clone())).collect();
    build(&d, "skin:export", &s.name, &pick, st.set.fit)?;
    let k = Skin::open(d.clone()).ok_or("The skin could not be built.")?;
    let r = pack(&k, to);
    let _ = fs::remove_dir_all(&d);
    r
}
