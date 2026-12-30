//! Makes skins: puts parts of several skins together, and writes them so osu! can use them too.
use crate::{
    flat::{png, rows, Flat},
    skin::{self, Kind, Setup, Skin, Slot, Slots, Spec},
    store::{Look, Place, Store},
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
    /// The game it is for, once the looks are the ones you made for that game.
    pub game: Option<To>,
}

impl Source {
    pub fn new(st: &Store, s: &Arc<Skin>) -> Source {
        Source::for_game(st, s, None)
    }

    /// With the looks you made for a game, or what the skin looks like in it if you didn't.
    pub fn for_game(st: &Store, s: &Arc<Skin>, game: Option<To>) -> Source {
        Source {
            skin: s.clone(),
            looks: (4..=7).map(|k| look_for(st, s, k, game)).collect(),
            game,
        }
    }
}

/// The name a skin's look is saved under. Every game a skin is exported for has its own.
pub fn look_key(id: &str, keys: usize, game: Option<To>) -> String {
    match game {
        Some(game) => format!("{id}:{keys}@{}", game.tag()),
        None => format!("{id}:{keys}"),
    }
}

/// The look you saved for a skin, in a game or here.
pub fn look_for(st: &Store, s: &Skin, keys: usize, game: Option<To>) -> Look {
    st.settings
        .look_of(&look_key(&s.id, keys, game), first_look(st, s, keys, game))
}

/// The look a skin has before you change anything. In another game it starts from your own.
pub fn first_look(st: &Store, s: &Skin, keys: usize, game: Option<To>) -> Look {
    match game {
        Some(to) => in_game(&look_for(st, s, keys, None), s, keys, to),
        None => s.look(keys),
    }
}

/// How a look here comes out in another game before you change anything: what that game always puts in the same place
/// goes there.
pub fn in_game(look: &Look, s: &Skin, keys: usize, game: To) -> Look {
    let mut l = look.clone();
    let place = |x, y, size| Place {
        x,
        y,
        size,
        on: true,
        turn: 0.,
    };
    let slots = skin::dressed(s, keys, look);
    for part in [&mut l.combo, &mut l.score, &mut l.error, &mut l.health, &mut l.counts] {
        part.turn = 0.
    }
    match game {
        To::Quaver => {
            let size = l.score.size;
            l.score = Place {
                x: 0.93,
                y: 0.035,
                ..l.score
            };
            l.counts = Place {
                x: 0.985,
                y: 0.5,
                size: 25.,
                ..l.counts
            };
            let small = (size * 0.8).round().max(10.);
            l.extras.insert("points".into(), place(0.075, 0.035, size));
            l.extras.insert("rating".into(), place(0.05, 0.085, small));
            l.extras.insert("kps".into(), place(0.98, 0.085, small));
            l.extras.insert("time".into(), place(0.5, 0.97, 20.));
            if !l.score.on {
                l.extras.values_mut().for_each(|x| x.on = false)
            }
        }
        To::Osu => {
            l.combo.x = l.x;
            l.judge.x = l.x;
            l.combo.size = number_size(s, &slots, "combo");
            l.score = Place {
                x: 0.93,
                y: 0.04,
                size: number_size(s, &slots, "score"),
                ..l.score
            }
        }
        To::Etterna => {
            l.lane = 64.;
            l.x = 0.5;
            l.line = 20.;
            l.upscroll = false;
            l.judge.x = 0.5;
            l.judge.y = 0.45
        }
        To::AsItWas => {}
    }
    l
}

/// How big osu! shows the numbers of a skin. It uses their pictures as they are.
fn number_size(s: &Skin, slots: &Slots, font: &str) -> f32 {
    let cut = |i: usize| {
        let spec = slots.get(&format!("{font}{i}"))?.has()?.first()?;
        skin::cut_out(s, spec)
    };
    let all: Vec<_> = (0..10).filter_map(cut).collect();
    let tall = all.iter().map(|cut| cut.2).fold(0f32, f32::max);
    if tall == 0. {
        return 46.;
    }
    let units = match s.kind {
        Kind::Osu => tall,
        _ => NUMBER_LINES as f32 / 2.,
    };
    // a size here is about the numbers themselves, not the empty space some pictures have around them
    let part = numbers_in(&all).1 / tall;
    (units * part * 0.625 * HUD_LINES / 480.).round().max(1.)
}

/// Where the numbers start in their pictures, how high they are and how high the pictures are. Only a lot of empty space counts as empty.
pub fn numbers_in(all: &[crate::flat::Cut]) -> (f32, f32, f32) {
    let seen: Vec<_> = all
        .iter()
        .filter_map(|cut| Some((cut.2, crate::flat::rows(&cut.0)?)))
        .collect();
    let tall = seen.iter().map(|x| x.0).fold(1f32, f32::max);
    let edge = |high: f32, at: f32| (tall - high) / 2. + at * high;
    let top = seen.iter().map(|x| edge(x.0, x.1 .0)).fold(tall, f32::min);
    let bottom = seen.iter().map(|x| edge(x.0, x.1 .1)).fold(0., f32::max);
    if bottom > top && bottom - top < tall / 2. {
        let air = (bottom - top) * 0.1;
        (top - air, bottom - top + 2. * air, tall)
    } else {
        (0., tall, tall)
    }
}

/// How many lines numbers from other games get in an osu! skin, twice as sharp as they are shown.
const NUMBER_LINES: u32 = 88;

/// How high the window is that the sizes of numbers and words are for.
pub const HUD_LINES: f32 = 702.;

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
pub fn soft(im: &RgbaImage, w: u32, h: u32) -> RgbaImage {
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
/// A picture turned around its middle, clockwise in degrees, with room for its corners.
fn turned(im: &RgbaImage, deg: f32) -> RgbaImage {
    if deg == 0. {
        return im.clone();
    }
    let (w, h) = (im.width() as f32, im.height() as f32);
    let (sin, cos) = deg.to_radians().sin_cos();
    let wide = (w * cos.abs() + h * sin.abs()).ceil().min(4096.);
    let high = (w * sin.abs() + h * cos.abs()).ceil().min(4096.);
    RgbaImage::from_fn(wide as u32, high as u32, |x, y| {
        let (dx, dy) = (x as f32 + 0.5 - wide / 2., y as f32 + 0.5 - high / 2.);
        let (sx, sy) = (dx * cos + dy * sin + w / 2. - 0.5, dy * cos - dx * sin + h / 2. - 0.5);
        // a mix of the four pixels around that spot, weighted by how solid they are
        let mut sum = [0f32; 4];
        for (px, py) in [(0., 0.), (1., 0.), (0., 1.), (1., 1.)] {
            let (qx, qy) = (sx.floor() + px, sy.floor() + py);
            let part = (1. - (sx - qx).abs()) * (1. - (sy - qy).abs());
            if qx >= 0. && qy >= 0. && qx < w && qy < h {
                let p = im.get_pixel(qx as u32, qy as u32);
                let solid = p[3] as f32 * part;
                (0..3).for_each(|i| sum[i] += p[i] as f32 * solid);
                sum[3] += solid
            }
        }
        let c = |i: usize| {
            if sum[3] > 0. {
                (sum[i] / sum[3]).round() as u8
            } else {
                0
            }
        };
        image::Rgba([c(0), c(1), c(2), sum[3].round() as u8])
    })
}

pub fn short(v: f32) -> String {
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
    build_color(dir, id, name, pick, line_up, 0)
}

/// The same with notes in the color for one part of the beat, for skins that color them that way; 0 is on the beat.
fn build_color(
    dir: &Path,
    id: &str,
    name: &str,
    pick: &HashMap<&'static str, Source>,
    line_up: bool,
    color: usize,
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
    for (ki, k) in (4..=7usize).enumerate() {
        let side = |p: &str| {
            pick.get(p).map(|s| {
                let look = s.looks[ki].clone();
                let set = s.skin.setup(k);
                let mut slots = skin::dressed(&s.skin, k, &look);
                for lane in 0..k {
                    for slot in ["note", "head"] {
                        if let Some(Slot::Has(l)) = slots.get(&format!("{slot}{lane}:{color}")).cloned() {
                            slots.insert(format!("{slot}{lane}"), Slot::Has(l));
                        }
                    }
                }
                Side {
                    slots,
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
            format!("ColumnStart: {:.0}", {
                let middle = if main.game.is_some() { m.1.x } else { 0.5 };
                (854. * middle - whole * k as f32 / 2.).max(0.)
            }),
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
            let (bg, a) = side("stage").map_or((m.1.lane_color, m.0.back_alpha * m.1.lane_solid / 100.), |s| {
                (s.look.lane_color, s.setup.back_alpha * s.look.lane_solid / 100.)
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
                    let key = s.slots.get("key0").and_then(|x| x.has());
                    let key_high = key
                        .and_then(|l| skin::cut_out(&s.source.skin, &l[0]))
                        .map_or(cw, |(_, w, h)| h / w * cw);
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
                            ((key_high / 2. - s.setup.hit_offset) / 0.625 * 2.).round() as i64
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
                let (size, turn) = match s.source.game {
                    Some(_) => (s.look.judge.size / 26., s.look.judge.turn),
                    None => (1., 0.),
                };
                let high = s.setup.judge_height;
                if high == 0. && size == 1. && turn == 0. {
                    put(&mut o, &mut l, &s, &format!("hit{h}"), j, "raw", 1, None)?;
                    continue;
                }
                let f = |im: RgbaImage, w: f32, h: f32| {
                    let units = if high > 0. { high * 480. / 0.625 } else { h };
                    let ih = (units * size * 2.).max(2.);
                    let iw = (w / h * ih).round() as u32;
                    turned(&soft(&im, iw.clamp(1, 4096), (ih as u32).clamp(1, 4096)), turn)
                };
                let how = format!("judge{size}|{turn}");
                put(&mut o, &mut l, &s, &format!("hit{h}"), j, &how, 1, Some(&f))?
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
                            let osu = s.setup.kind == Kind::Osu;
                            // osu! has no size for numbers, so the pictures change
                            let size = if s.source.game == Some(To::Osu) {
                                let set = if n == "combo" { &s.look.combo } else { &s.look.score };
                                set.size / number_size(&s.source.skin, &s.slots, n)
                            } else {
                                1.
                            };
                            let same = (size - 1.).abs() < 0.03;
                            let (b, e, sharp) = if osu && same && x.rows == 0 {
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
                                let high = if osu { h * 2. } else { NUMBER_LINES as f32 };
                                let high = (high * size).round().clamp(2., 1024.);
                                let im = soft(&im, ((w / h * high).round() as u32).clamp(1, 1024), high as u32);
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

/// The files of a skin the way they came, with the changes the builder made written into them.
fn unpacked(s: &Skin) -> Result<Vec<(String, Vec<u8>)>, String> {
    let read = |p: PathBuf| fs::read(p).map_err(|e| e.to_string());
    let v: serde_json::Value = serde_json::from_slice(&read(s.dir.join("skin.json"))?).map_err(|e| e.to_string())?;
    let top = if s.kind == Kind::Sm {
        format!("{}/", crate::export::file_safe(&s.name))
    } else {
        String::new()
    };
    let mut files = vec![];
    if let Some(ini) = v["meta"]["ini"].as_str().filter(|i| !i.is_empty()) {
        files.push((format!("{top}skin.ini"), ini.as_bytes().to_vec()))
    }
    for (name, text) in v["meta"]["texts"].as_object().into_iter().flatten() {
        if name != "skin.ini" {
            files.push((format!("{top}{name}"), text.as_str().unwrap_or("").as_bytes().to_vec()))
        }
    }
    let mut seen = std::collections::HashSet::new();
    for f in v["files"].as_array().map_or(&[][..], |x| x) {
        let (Some(path), Some(stored)) = (f[0].as_str(), f[1].as_str()) else {
            continue;
        };
        if seen.insert(path.to_string()) {
            files.push((format!("{top}{path}"), read(s.dir.join(stored))?))
        }
    }
    Ok(files)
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
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum To {
    Osu,
    Quaver,
    Etterna,
    AsItWas,
}

impl To {
    fn tag(self) -> &'static str {
        match self {
            To::Osu => "osu",
            To::Quaver => "quaver",
            To::Etterna => "etterna",
            To::AsItWas => "own",
        }
    }

    pub fn ext(self, s: &Skin) -> &'static str {
        match self {
            To::Osu => "osk",
            To::Quaver => "qs",
            To::Etterna => "zip",
            To::AsItWas => ext(s),
        }
    }
}

/// One skin for any of the games, whatever game it came from, with your changes in it.
pub fn export(st: &Store, s: &Arc<Skin>, game: To, to: &Path) -> Result<(), String> {
    let making = st.dir.join("making").join("export");
    let files = if game == To::AsItWas {
        let changed = s.kind == Kind::Osu && s.made_here();
        if changed {
            made_for(&Source::new(st, s), game, &making, st.settings.line_up, false)?
        } else {
            unpacked(s)?
        }
    } else {
        let source = Source::for_game(st, s, Some(game));
        made_for(&source, game, &making, st.settings.line_up, st.settings.even_holds)?
    };
    write_zip(to, &files)
}

/// Changes the ends of holds in an osu! skin, so what you see of them reaches the middle of the receptor at the moment
/// to let go. osu! runs the body up to that point and the picture of the end from there down to where a note's bottom
/// would be, and neither can be moved. So it is the pictures that change.
fn even_ends(skin: &Skin, files: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let mut lines: Vec<(usize, String, String)> = vec![];
    for keys in 4..=7 {
        let flat = Flat::new(skin, keys);
        for lane in 0..keys {
            let new = even_end(&flat, lane);
            for (end, pictures) in [("T", new.0), ("L", new.1)] {
                if pictures.is_empty() {
                    continue;
                }
                let name = format!("fk/e{keys}{lane}{end}");
                let many = pictures.len() > 1;
                for (i, picture) in pictures.iter().enumerate() {
                    let frame = if many { format!("-{i}") } else { String::new() };
                    files.push((format!("{name}{frame}.png"), png(picture)?))
                }
                lines.push((keys, format!("NoteImage{lane}{end}: "), name.replace('/', "\\")))
            }
        }
    }
    let Some(ini) = files.iter_mut().find(|f| f.0 == "skin.ini") else {
        return Ok(());
    };
    let mut keys = 0;
    let text: Vec<String> = text_of(&ini.1)
        .lines()
        .map(|line| {
            if let Some(k) = line.strip_prefix("Keys: ") {
                keys = k.trim().parse().unwrap_or(0)
            }
            let new = lines.iter().find(|x| x.0 == keys && line.starts_with(&x.1));
            new.map_or(line.to_string(), |x| format!("{}{}", x.1, x.2))
        })
        .collect();
    ini.1 = text.join("\r\n").into_bytes();
    Ok(())
}

fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The new pictures for the end and for the body of a hold, or none of them when they can stay the same.
fn even_end(flat: &Flat, lane: usize) -> (Vec<RgbaImage>, Vec<RgbaImage>) {
    let same = (vec![], vec![]);
    let half = flat
        .first(&format!("head{lane}"))
        .map_or(flat.column, |head| flat.high(&head))
        / 2.;
    let bodies = flat.all(&format!("body{lane}"));
    let mut tails = flat.all(&format!("tail{lane}"));
    if flat.set.flip {
        tails
            .iter_mut()
            .for_each(|t| imageops::flip_vertical_in_place(&mut t.0))
    }
    // how far below the point where it should end each of them starts; above it is less than 0
    let body = bodies.first().and_then(|b| {
        let empty = if flat.set.body == 1 { rows(&b.0)?.0 } else { 0. };
        Some(empty * b.2 / b.1 * flat.column)
    });
    let tail = tails
        .iter()
        .filter_map(|t| Some(half - flat.high(t) * (1. - rows(&t.0)?.0)))
        .min_by(f32::total_cmp);
    let off = body.unwrap_or(f32::INFINITY).min(tail.unwrap_or(f32::INFINITY));
    if !off.is_finite() || off.abs() < 0.5 {
        return same;
    }
    let pointing = |mut picture: RgbaImage| {
        if flat.set.flip {
            imageops::flip_vertical_in_place(&mut picture)
        }
        picture
    };
    if off > 0. {
        // it ends early: less air above the body, and more under the end
        let bodies = bodies.iter().map(|b| {
            let (w, h) = b.0.dimensions();
            let cut = ((off * w as f32 / flat.column).round() as u32).min(h - 1);
            imageops::crop_imm(&b.0, 0, cut, w, h - cut).to_image()
        });
        let tails = tails.iter().map(|t| {
            let (w, h) = t.0.dimensions();
            let more = (off / flat.high(t) * h as f32).round() as u32;
            let mut picture = RgbaImage::new(w, h + more);
            imageops::replace(&mut picture, &t.0, 0, 0);
            pointing(picture)
        });
        return (
            tails.collect(),
            if flat.set.body == 1 { bodies.collect() } else { vec![] },
        );
    }
    // it ends late: the end moves down over the body, and hides the corners of it with the color of the lane
    let Some(under) = bodies
        .first()
        .filter(|_| flat.set.back_alpha * flat.look.lane_solid > 99.)
    else {
        return same;
    };
    let under = match rows(&under.0) {
        Some((from, to)) => {
            let (w, h) = under.0.dimensions();
            let (from, to) = ((from * h as f32) as u32, (to * h as f32) as u32);
            let high = (to - from).clamp(1, w);
            imageops::crop_imm(&under.0, 0, from + (to - from - high) / 2, w, high).to_image()
        }
        None => return same,
    };
    let across = |picture: &RgbaImage, y: u32| {
        let seen = (0..picture.width()).filter(|&x| picture.get_pixel(x, y.min(picture.height() - 1))[3] > 60);
        seen.count() as f32 / picture.width() as f32
    };
    let thin = across(&under, under.height() / 2);
    let mut new = vec![];
    for t in &tails {
        const SHARP: f32 = 4.;
        let (wide, high) = (
            (flat.column * SHARP).round() as u32,
            (flat.high(t) * SHARP).round() as u32,
        );
        let mut end = soft(&t.0, wide.max(1), high.clamp(1, 4096));
        let half = ((half * SHARP).round() as u32).max(1);
        let mut seam = end.height().saturating_sub(half);
        // a circle on a thin body would lose its lower half
        let below = (seam + half / 4..end.height())
            .map(|y| across(&end, y))
            .fold(0., f32::max);
        if below > thin + 0.15 {
            return same;
        }
        let top = rows(&end).map_or(0, |x| (x.0 * end.height() as f32).round() as u32);
        let above = seam.saturating_sub(top);
        if above > half {
            // too long for the room it has
            let z = half as f32 / above as f32;
            end = soft(&end, wide.max(1), ((end.height() as f32 * z).round() as u32).max(1));
            seam = (seam as f32 * z).round() as u32
        }
        let picture = crate::to_quaver::tucked(&end, &under, seam, half, flat.look.lane_color);
        let picture = imageops::crop_imm(&picture, 0, 0, picture.width(), half.min(picture.height())).to_image();
        new.push(pointing(picture))
    }
    (new, vec![])
}

/// The files a game gets for a skin. It becomes an osu! skin first, in the folder `making`, so the other two only
/// have one kind of skin to start from.
///
/// `line_up` puts receptors where the notes are, and `even` makes what you see of a hold end at the moment to let go.
pub fn made_for(
    source: &Source,
    game: To,
    making: &Path,
    line_up: bool,
    even: bool,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let _ = fs::remove_dir_all(making);
    let name = &source.skin.name;
    let make = |folder: &str, parts: &[&'static str], color: usize| {
        let pick = parts.iter().map(|&part| (part, source.clone())).collect();
        let dir = making.join(folder);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        build_color(&dir, "skin:export", name, &pick, line_up, color)?;
        Skin::open(dir).ok_or("The skin could not be built.".to_string())
    };
    let done = (|| {
        let whole = make("whole", &PARTS.map(|p| p.0), 0)?;
        if matches!(game, To::Osu | To::AsItWas) {
            let mut files = unpacked(&whole)?;
            if even && game == To::Osu {
                even_ends(&whole, &mut files)?
            }
            return Ok(files);
        }
        // osu! has no beat colors, so each one becomes a skin of its own on the way
        let colored = (4..=7).zip(&source.looks).any(|(k, look)| {
            let slots = skin::dressed(&source.skin, k, look);
            slots.keys().any(|slot| slot.contains(':'))
        });
        let colors = if colored {
            (1..8)
                .map(|color| make(&format!("color{color}"), &["notes", "holds"], color))
                .collect::<Result<Vec<_>, _>>()?
        } else {
            vec![]
        };
        let files = match game {
            To::Quaver => crate::to_quaver::skin(&whole, &colors, &source.looks)?,
            _ => crate::to_etterna::skin(&whole, &colors, even)?,
        };
        Ok(files.0)
    })();
    let _ = fs::remove_dir_all(making);
    done
}

/// Opens the files of an exported skin again, the way they would be after loading them from a zip.
pub fn open_files(dir: &Path, game: To, files: &[(String, Vec<u8>)]) -> Result<Skin, String> {
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let kind = match game {
        To::Quaver => "quaver",
        To::Etterna => "sm",
        _ => "",
    };
    let (mut ini, mut texts, mut dims, mut list) =
        (String::new(), serde_json::Map::new(), serde_json::Map::new(), vec![]);
    for (path, bytes) in files {
        // Etterna's skin sits in a folder of its own
        let path = match path.strip_prefix("NoteSkins/dance/").and_then(|p| p.split_once('/')) {
            Some((_, rest)) => rest,
            None if game == To::Etterna => continue,
            None => path,
        };
        let path = skin::norm(path);
        if path == "skin.ini" {
            ini = String::from_utf8_lossy(bytes).into();
            continue;
        }
        if path.ends_with(".lua") || path == "metrics.ini" {
            texts.insert(path, String::from_utf8_lossy(bytes).into());
            continue;
        }
        let reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format();
        if let Some((w, h)) = reader.ok().and_then(|r| r.into_dimensions().ok()) {
            if !kind.is_empty() {
                dims.insert(path.clone(), json!([w, h]));
            }
        }
        let stored = format!("{:04}", list.len());
        fs::write(dir.join(&stored), bytes).map_err(|e| e.to_string())?;
        list.push(json!([path, stored]))
    }
    let meta = json!({
        "id": "skin:view", "name": "view", "kind": kind, "ini": ini, "texts": texts, "dims": dims, "total": list.len(),
    });
    let whole = json!({ "v": 2, "meta": meta, "files": list }).to_string();
    fs::write(dir.join("skin.json"), whole).map_err(|e| e.to_string())?;
    Skin::open(dir.into()).ok_or("The skin could not be opened.".into())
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
