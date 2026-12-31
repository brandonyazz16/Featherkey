//! The arrows of Friday Night Funkin' mods as a skin. All of its engines name them the same way on their sheets.
use crate::{
    cast::{cuts, Cut},
    fnf::{mod_of, plain, pretty},
    import::{ext, stem, text, Item},
};
use std::io::Cursor;

type Pic = image::RgbaImage;

/// A picture in the frame it stands in.
fn cut(sheet: &Pic, c: &Cut) -> Option<Pic> {
    let [x, y, w, h] = c.at;
    let [ix, iy, fw, fh] = c.inside;
    let fine = |v: f64| (1. ..4096.).contains(&v);
    if x < 0. || y < 0. || ![w, h, fw, fh].into_iter().all(fine) {
        return None;
    }
    let part = image::imageops::crop_imm(sheet, x as u32, y as u32, w as u32, h as u32).to_image();
    let mut o = Pic::new(fw as u32, fh as u32);
    image::imageops::overlay(&mut o, &part, ix as i64, iy as i64);
    Some(o)
}

/// Puts a picture in the middle of a bigger one.
fn middle(p: &Pic, w: u32, h: u32) -> Pic {
    let mut o = Pic::new(w, h);
    let (x, y) = (w as i64 - p.width() as i64, h as i64 - p.height() as i64);
    image::imageops::overlay(&mut o, p, x / 2, y / 2);
    o
}

/// Newer Psych colors its arrows itself: red, green and blue on the sheet each stand for one of these.
const PAINT: [[[f32; 3]; 3]; 4] = [
    [[194., 75., 153.], [255.; 3], [60., 31., 86.]],
    [[0., 255., 255.], [255.; 3], [21., 66., 183.]],
    [[18., 250., 5.], [255.; 3], [10., 68., 71.]],
    [[249., 57., 63.], [255.; 3], [101., 16., 56.]],
];

fn paint(p: &mut Pic, with: &[[f32; 3]; 3]) {
    for x in p.pixels_mut() {
        let c = [0, 1, 2].map(|i| x[i] as f32 / 255.);
        for i in 0..3 {
            x[i] = (0..3).map(|k| c[k] * with[k][i]).sum::<f32>().clamp(0., 255.) as u8
        }
    }
}

/// The color a picture has all in all.
fn tint(p: &Pic) -> [f64; 3] {
    let (mut s, mut n) = ([0f64; 3], 0f64);
    for x in p.pixels().filter(|x| x[3] > 200) {
        for i in 0..3 {
            s[i] += x[i] as f64
        }
        n += 1.
    }
    s.map(|x| x / n.max(1.))
}

fn png(p: &Pic) -> Vec<u8> {
    let mut o = Cursor::new(vec![]);
    let _ = p.write_to(&mut o, image::ImageFormat::Png);
    o.into_inner()
}

/// How wide a lane is and where notes are hit, on a screen that is 480 high.
const LANE: u32 = 64;
const LINE: u32 = 402;

/// osu! doesn't fit the pictures of keys to the lane. They stand on the bottom of the screen in their own size, so
/// this one has empty room under it, and ends right where the notes do.
fn key(p: &Pic) -> Pic {
    // 3.2 pixels each, for the big version of a picture
    let to = |n: u32| n * 16 / 5;
    let mut o = Pic::new(to(LANE), to(LANE + 480 - LINE));
    let p = image::imageops::resize(p, to(LANE), to(LANE), image::imageops::FilterType::Triangle);
    image::imageops::replace(&mut o, &p, 0, 0);
    o
}

/// The pictures of one lane: its note, the middle and the end of a hold, and the key, up and down. All of them are as
/// wide as the lane, so they keep their size next to each other.
struct Lane {
    note: Pic,
    body: Pic,
    end: Pic,
    key: Pic,
    down: Pic,
}

fn lanes(sheet: &Pic, all: &[Cut]) -> Option<Vec<Lane>> {
    let get = |names: &[String]| {
        names
            .iter()
            .flat_map(|n| [format!("{n}0000"), format!("{n}0001"), n.clone()])
            .find_map(|n| all.iter().find(|c| c.name == n))
            .and_then(|c| cut(sheet, c))
    };
    let sides = [("left", "purple"), ("down", "blue"), ("up", "green"), ("right", "red")];
    let mut notes = vec![];
    for (_, color) in sides {
        notes.push(get(&[
            color.into(),
            format!("{color} instance 1"),
            format!("{color} alone"),
        ])?)
    }
    // all four the same: they are meant to be painted
    let of: Vec<[f64; 3]> = notes.iter().map(tint).collect();
    let far = |a: &[f64; 3], b: &[f64; 3]| (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f64>();
    let unpainted = of.iter().all(|x| far(x, &of[0]) < 12.) && of[0][0] > of[0][1].min(of[0][2]) + 40.;
    let mut o = vec![];
    for (i, (side, color)) in sides.into_iter().enumerate() {
        let key = get(&[
            format!("arrow{}", side.to_uppercase()),
            format!("arrow {side}"),
            format!("{side} static"),
        ])?;
        let down = get(&[format!("{side} press")]).unwrap_or_else(|| key.clone());
        let mut note = notes[i].clone();
        let mut body = get(&[format!("{color} hold piece")])?;
        let end = [
            format!("{color} hold end"),
            format!("{color} end hold"),
            // everyone copied the typo
            "pruple end hold".into(),
        ];
        let mut end = get(&end[..if i == 0 { 3 } else { 2 }])?;
        if unpainted {
            for p in [&mut note, &mut body, &mut end] {
                paint(p, &PAINT[i])
            }
        }
        for p in [&mut body, &mut end] {
            // holds are see-through in there
            p.pixels_mut().for_each(|x| x[3] = (x[3] as f32 * 0.6) as u8)
        }
        let s = [key.width(), note.width(), key.height(), note.height()]
            .into_iter()
            .max()?;
        // the edge rows of a piece fade, which would show as seams
        if body.height() > 6 {
            body = image::imageops::crop_imm(&body, 0, 2, body.width(), body.height() - 4).to_image()
        }
        o.push(Lane {
            note: middle(&note, s, s),
            body: middle(&body, s, body.height()),
            end: middle(&end, s, end.height()),
            key: middle(&key, s, s),
            down: middle(&down, s, s),
        })
    }
    Some(o)
}

/// One sheet as the files of an osu! skin, which the importer knows.
fn skin(l: &[Lane], name: &str) -> Vec<Item> {
    let mut files = vec![];
    let mut ini = format!(
        "[General]\nName: {name}\nVersion: 2.5\n\n[Mania]\nKeys: 4\nColumnWidth: {LANE},{LANE},{LANE},{LANE}\n\
         HitPosition: {LINE}\nJudgementLine: 0\nKeysUnderNotes: 1\nColour1: 0,0,0,255\nColour2: 0,0,0,255\n\
         Colour3: 0,0,0,255\nColour4: 0,0,0,255\n"
    );
    for (i, x) in l.iter().enumerate() {
        let all = [
            (format!("note{i}"), png(&x.note)),
            (format!("body{i}"), png(&x.body)),
            (format!("end{i}"), png(&image::imageops::flip_vertical(&x.end))),
            (format!("key{i}@2x"), png(&key(&x.key))),
            (format!("down{i}@2x"), png(&key(&x.down))),
        ];
        for (what, p) in all {
            files.push(Item::new(format!("{name}/{what}.png"), p))
        }
        ini += &format!(
            "NoteImage{i}: note{i}\nNoteImage{i}H: note{i}\nNoteImage{i}L: body{i}\nNoteImage{i}T: end{i}\n\
             KeyImage{i}: key{i}\nKeyImage{i}D: down{i}\n"
        )
    }
    files.push(Item::new(format!("{name}/skin.ini"), ini.into_bytes()));
    files
}

/// How big one picture is on the board.
const CELL: u32 = 160;

/// All of them on one picture, for songs that look like they do in their own game: a column for each lane, and a row
/// for the note, the middle and the end of a hold, and the key, up and down.
fn board(l: &[Lane]) -> Vec<u8> {
    let mut o = Pic::new(CELL * 4, CELL * 5);
    let fit = |p: &Pic, h: u32| image::imageops::resize(p, CELL, h.max(1), image::imageops::FilterType::Triangle);
    for (i, x) in l.iter().enumerate() {
        let tail = (x.end.height() * CELL / x.end.width().max(1)).min(CELL);
        for (row, p) in [
            fit(&x.note, CELL),
            fit(&x.body, CELL),
            fit(&x.end, tail),
            fit(&x.key, CELL),
            fit(&x.down, CELL),
        ]
        .into_iter()
        .enumerate()
        {
            image::imageops::replace(&mut o, &p, (i as u32 * CELL) as i64, (row as u32 * CELL) as i64)
        }
    }
    let mut b = b"{\"name\":\"arrows\"}\n".to_vec();
    b.extend(png(&o));
    b
}

/// Plain arrows of our own, for when no mod brought any.
pub fn ours() -> crate::skin::Image {
    let n = CELL as i32;
    let colors = [[168, 98, 208], [70, 180, 236], [88, 206, 104], [232, 84, 92]];
    // pointing left, inside a square from -1 to 1. `grow` makes it bigger all around
    let arrow = |x: f32, y: f32, grow: f32| {
        let head = x > -0.8 - grow * 1.4 && x < 0.05 + grow && y.abs() < (x + 0.8) * 0.95 + grow * 1.4;
        let tail = x >= 0. && x < 0.76 + grow && y.abs() < 0.3 + grow;
        head || tail
    };
    let mut o = vec![0u8; (n * n * 20 * 4) as usize];
    for (lane, color) in colors.into_iter().enumerate() {
        for row in 0..5 {
            for y in 0..n {
                for x in 0..n {
                    let (mut sum, mut hits) = ([0f32; 3], 0f32);
                    for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                        let at = |v: i32, d: f32| (v as f32 + d) / n as f32 * 2. - 1.;
                        let (a, b) = (at(x, dx), at(y, dy));
                        let (u, v) = match lane {
                            0 => (a, b),
                            1 => (-b, a),
                            2 => (b, a),
                            _ => (-a, b),
                        };
                        let dot = match row {
                            1 | 2 => {
                                let inside = a.abs() < 0.3 && (row == 1 || a * a + (b + 1.) * (b + 1.) < 0.09);
                                inside.then_some(color)
                            }
                            _ if arrow(u, v, 0.) => Some(match row {
                                0 => color,
                                3 => [92, 96, 108],
                                _ => color.map(|c: i32| c * 2 / 3),
                            }),
                            _ if arrow(u, v, 0.12) => Some([24, 24, 30]),
                            _ => None,
                        };
                        if let Some(c) = dot {
                            (0..3).for_each(|i| sum[i] += c[i] as f32 / 4.);
                            hits += 0.25
                        }
                    }
                    let see = if matches!(row, 1 | 2) { 0.6 } else { 1. };
                    let i = (((row * n + y) * n * 4 + lane as i32 * n + x) * 4) as usize;
                    for k in 0..3 {
                        o[i + k] = (sum[k] * see) as u8
                    }
                    o[i + 3] = (hits * 255. * see) as u8
                }
            }
        }
    }
    crate::skin::Image::with_copies(o, n as usize * 4, n as usize * 5)
}

/// Whether a file can be a sheet with arrows, or its list.
pub fn is_part(p: &str) -> bool {
    let l = p.to_lowercase();
    matches!(ext(p).as_str(), "png" | "xml") && l.contains("images/") && l.contains("note") && !l.contains("splash")
}

/// Every set of arrows in a pile of files.
pub struct Found {
    path: String,
    lanes: Vec<Lane>,
}

pub fn find(list: &[Item]) -> Vec<Found> {
    let mut o = vec![];
    for f in list.iter().filter(|f| ext(&f.path) == "xml" && f.size() < 2_000_000) {
        let Some(xml) = f.bytes().ok().map(|b| text(&b)) else {
            continue;
        };
        if !xml.contains("\"arrowLEFT") || !xml.contains("\"purple0") {
            continue;
        }
        let pic = format!("{}png", &f.path[..f.path.len() - 3]);
        let sheet = list
            .iter()
            .find(|x| x.path.eq_ignore_ascii_case(&pic))
            .and_then(|x| x.bytes().ok())
            .and_then(|b| image::load_from_memory(&b).ok());
        if let Some(lanes) = sheet.and_then(|s| lanes(&s.to_rgba8(), &cuts(&xml))) {
            o.push(Found {
                path: f.path.clone(),
                lanes,
            })
        }
    }
    o
}

/// What a sheet is called next to the usual ones of its game.
fn own_name(path: &str) -> String {
    let s = stem(path);
    let s = s.trim_start_matches("NOTE_assets").trim_start_matches(['-', '_', ' ']);
    if plain(s) == "default" {
        String::new()
    } else {
        s.into()
    }
}

/// Each of them as a skin.
pub fn skins(l: &[Found]) -> Vec<(String, Vec<Item>)> {
    let mut o: Vec<(String, Vec<Item>)> = vec![];
    for f in l {
        let (own, from) = (own_name(&f.path), mod_of(&f.path));
        let name = match (own.as_str(), from.as_str()) {
            ("", "") => "FNF".into(),
            ("", _) => from,
            (_, "") => pretty(&own),
            _ => format!("{from} {}", pretty(&own)),
        };
        let mut free = name.clone();
        let mut n = 2;
        while o.iter().any(|x| x.0 == free) {
            free = format!("{name} {n}");
            n += 1
        }
        let files = skin(&f.lanes, &free);
        o.push((free, files))
    }
    o
}

/// The ones a chart uses: the plainest of the same mod.
pub fn nearest(l: &[Found], chart: &str) -> Option<Vec<u8>> {
    let of = mod_of(chart);
    l.iter()
        .filter(|f| mod_of(&f.path) == of)
        .min_by_key(|f| own_name(&f.path).len())
        .map(|f| board(&f.lanes))
}
