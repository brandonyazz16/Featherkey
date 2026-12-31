//! Reads songs and skins from osu!, Quaver, Etterna and StepMania, straight from their files, folders or packs.
//! Friday Night Funkin' mods go through their own add-on first, see `addon`.
use crate::{
    addon,
    chart::{Chart, Note, Song, Tempo},
    skin,
    store::Store,
};
use regex_lite::Regex;
use serde_json::json;
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

pub struct Item {
    pub path: String,
    data: Src,
}

enum Src {
    Mem(Vec<u8>),
    Disk(PathBuf),
    /// Sounds that play together, read when they are needed.
    Mix(Vec<Arc<Item>>),
}

impl Item {
    pub fn new(path: String, b: Vec<u8>) -> Item {
        Item {
            path,
            data: Src::Mem(b),
        }
    }

    pub fn mix(path: String, l: Vec<Arc<Item>>) -> Item {
        Item {
            path,
            data: Src::Mix(l),
        }
    }

    pub fn bytes(&self) -> std::io::Result<Vec<u8>> {
        match &self.data {
            Src::Mem(b) => Ok(b.clone()),
            Src::Disk(p) => fs::read(p),
            Src::Mix(l) if l.len() == 1 => l[0].bytes(),
            Src::Mix(l) => {
                let l = l.iter().map(|f| f.bytes()).collect::<Result<Vec<_>, _>>()?;
                Ok(crate::audio::together(&l))
            }
        }
    }

    /// A file somewhere else, under another name.
    pub fn at(path: String, file: PathBuf) -> Item {
        Item {
            path,
            data: Src::Disk(file),
        }
    }

    /// Where it is, if it is just a file.
    pub fn file(&self) -> Option<&Path> {
        match &self.data {
            Src::Disk(p) => Some(p),
            Src::Mix(l) if l.len() == 1 => l[0].file(),
            _ => None,
        }
    }

    pub fn size(&self) -> u64 {
        match &self.data {
            Src::Mem(b) => b.len() as u64,
            Src::Disk(p) => fs::metadata(p).map_or(0, |m| m.len()),
            Src::Mix(l) if l.len() == 1 => l[0].size(),
            Src::Mix(l) => 6 + l.iter().map(|f| f.size() + 8).sum::<u64>(),
        }
    }
}

/// One chart as its own game wrote it: notes, tempo, scroll changes and mines.
#[derive(Clone, Default, Debug)]
pub struct Read1 {
    pub keys: usize,
    pub name: String,
    pub notes: Vec<(f64, i64, f64)>,
    pub bpm: Vec<Tempo>,
    pub sv: Vec<(f64, f64)>,
    pub mines: Vec<(f64, i64)>,
    pub od: Option<f64>,
}

#[derive(Default, Debug)]
pub struct Found {
    pub title: String,
    pub artist: String,
    pub audio: String,
    pub charts: Vec<Read1>,
    pub skip: Vec<String>,
}

fn num(s: &str) -> f64 {
    let s = s.trim();
    if s.is_empty() {
        0.
    } else {
        s.parse().unwrap_or(f64::NAN)
    }
}

/// The number a text starts with.
fn lead(s: &str) -> f64 {
    let s = s.trim_start();
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
        i += 1
    }
    let mut dot = false;
    while i < b.len() && (b[i].is_ascii_digit() || (b[i] == b'.' && !dot)) {
        dot |= b[i] == b'.';
        i += 1
    }
    if i < b.len() && (b[i] | 32) == b'e' {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'-' || b[j] == b'+') {
            j += 1
        }
        if j < b.len() && b[j].is_ascii_digit() {
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1
            }
            i = j
        }
    }
    s[..i].parse().unwrap_or(f64::NAN)
}

fn round(v: f64, n: i32) -> f64 {
    let k = 10f64.powi(n);
    (v * k).round() / k
}

pub fn clean(s: &str) -> String {
    s.replace(['\r', '\n'], " ").trim().to_string()
}

fn tidy(name: &str, k: usize) -> String {
    let c = clean(name);
    let s = Regex::new(&format!(r"(?i)^\[?{k}K\]?[\s-]+"))
        .unwrap()
        .replace(&c, "")
        .to_string();
    if s.is_empty() {
        "Chart".into()
    } else {
        s
    }
}

pub fn text(b: &[u8]) -> String {
    let b = b.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(b);
    match std::str::from_utf8(b) {
        Ok(s) => s.into(),
        Err(_) => b
            .iter()
            .map(|c| match c {
                0x80..=0x9f => [
                    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}',
                    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
                ][(*c - 0x80) as usize],
                c => *c as char,
            })
            .collect(),
    }
}

fn lines(t: &str) -> impl Iterator<Item = &str> {
    t.split('\n')
        .flat_map(|l| l.strip_suffix('\r').unwrap_or(l).split('\r'))
}

fn tempo(at: f64, bpm: f64) -> Tempo {
    Tempo { at, bpm, beat: 0. }
}

/// Two notes can never share a spot.
pub fn tidy_notes(mut l: Vec<(f64, i64, f64)>, keys: usize) -> Vec<Note> {
    l.retain(|n| n.1 >= 0 && n.1 < keys as i64 && n.0.is_finite());
    l.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut last = vec![f64::NEG_INFINITY; keys];
    let mut o = vec![];
    for (t, c, e) in l {
        let c = c as usize;
        let e = if e > t + 0.001 { e } else { 0. };
        if t <= last[c] + 5e-4 {
            continue;
        }
        last[c] = if e > 0. { e } else { t };
        o.push(Note {
            time: t,
            lane: c,
            end: e,
        })
    }
    o
}

/// Drops tempo lines that change nothing.
pub fn tidy_bpm(mut l: Vec<Tempo>) -> Vec<Tempo> {
    l.retain(|s| s.at.is_finite() && s.bpm > 0. && s.bpm.is_finite());
    l.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut o: Vec<Tempo> = vec![];
    for s in l {
        if let Some(p) = o.last().copied() {
            if s.at - p.at < 1e-6 {
                o.pop();
            } else if (p.bpm - s.bpm).abs() < 1e-3 {
                let at = p.beat + (s.at - p.at) * p.bpm / 60.;
                let d = (at - s.beat) / 4.;
                if (d - d.round()).abs() < 0.004 {
                    continue;
                }
            }
        }
        o.push(s)
    }
    if o.is_empty() {
        return vec![tempo(0., 120.)];
    }
    for s in &mut o {
        s.at = round(s.at, 7);
        if s.beat <= 1e-6 {
            s.beat = 0.
        }
    }
    o
}

// ---------- scroll speed over time, the way the chart's own game works it out
/// The tempo the chart spends the most time at is speed 1.
fn usual(red: &[Tempo], last: f64) -> f64 {
    let mut by: Vec<(f64, f64)> = vec![];
    let mut end = last;
    for i in (0..red.len()).rev() {
        if red[i].at > last {
            continue;
        }
        let d = end - if i > 0 { red[i].at } else { 0. };
        match by.iter_mut().find(|b| b.0 == red[i].bpm) {
            Some(b) => b.1 += d,
            None => by.push((red[i].bpm, d)),
        }
        end = red[i].at
    }
    by.iter()
        .fold(
            (red.first().map_or(1., |r| r.bpm), -1.),
            |a, b| if b.1 > a.1 { *b } else { a },
        )
        .0
}

fn drop_same(o: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    let mut p = f64::NAN;
    let mut r = vec![];
    for x in o {
        if x.1 != p {
            r.push(x)
        }
        p = x.1
    }
    r
}

fn scroll_of(red: &[Tempo], green: &[(f64, f64)], last: f64, plain: bool) -> Vec<(f64, f64)> {
    let base = usual(red, last);
    let mut ev: Vec<(f64, u8, f64)> = if plain {
        vec![]
    } else {
        red.iter().map(|r| (r.at, 0, r.bpm)).collect()
    };
    ev.extend(green.iter().map(|g| (g.0, 1, g.1)));
    ev.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let mut bpm = if plain {
        base
    } else {
        red.first().map_or(base, |r| r.bpm)
    };
    let mut m = 1.;
    let mut o: Vec<(f64, f64)> = vec![];
    for (t, k, v) in ev {
        if k == 1 {
            m = v
        } else {
            bpm = v;
            m = 1.
        }
        let x = m * bpm / base;
        match o.last_mut() {
            Some(l) if l.0 == t => l.1 = x,
            _ => o.push((t, x)),
        }
    }
    drop_same(o)
}

pub fn read_osu(t: &str) -> Found {
    let mut kv: HashMap<String, String> = HashMap::new();
    let (mut red, mut green, mut notes): (Vec<Tempo>, Vec<(f64, f64)>, Vec<(f64, i64, f64)>) = (vec![], vec![], vec![]);
    let mut part = String::new();
    let g = |kv: &HashMap<String, String>, k: &str| kv.get(k).cloned().unwrap_or_default();
    for raw in lines(t) {
        let l = raw.trim();
        if l.is_empty() || l.starts_with("//") {
            continue;
        }
        if l.starts_with('[') {
            part = l[1..].trim_end_matches(']').into();
            continue;
        }
        match part.as_str() {
            "TimingPoints" => {
                let p: Vec<&str> = l.split(',').collect();
                let v = num(p.get(1).unwrap_or(&"x"));
                if p.get(6).map_or(v > 0., |x| num(x) == 1.) {
                    if v > 0. {
                        red.push(tempo(num(p[0]) / 1000., 60000. / v))
                    }
                } else if v < 0. {
                    green.push((num(p[0]) / 1000., (-100. / v).clamp(0.01, 10.)))
                }
            }
            "HitObjects" => {
                let p: Vec<&str> = l.split(',').collect();
                if p.len() < 4 {
                    continue;
                }
                let k = num(&g(&kv, "CircleSize")).round();
                let c = ((num(p[0]) * k / 512.).floor() as i64).min(k as i64 - 1).max(0);
                let e = if num(p[3]) as i64 & 128 != 0 {
                    lead(p.get(5).unwrap_or(&"")).trunc() / 1000.
                } else {
                    0.
                };
                notes.push((num(p[2]) / 1000., c, e))
            }
            "Events" => {}
            _ => {
                if let Some(i) = l.find(':').filter(|i| *i > 0) {
                    kv.insert(l[..i].trim().into(), l[i + 1..].trim().into());
                }
            }
        }
    }
    if num(&g(&kv, "Mode")) != 3. {
        return Found {
            skip: vec!["not osu!mania".into()],
            ..Default::default()
        };
    }
    let keys = num(&g(&kv, "CircleSize")).round().max(0.) as usize;
    let or = |a: &str, b: &str| {
        let x = g(&kv, a);
        if x.is_empty() {
            g(&kv, b)
        } else {
            x
        }
    };
    let last = notes.iter().fold(0f64, |a, n| a.max(if n.2 > 0. { n.2 } else { n.0 }));
    Found {
        title: or("TitleUnicode", "Title"),
        artist: or("ArtistUnicode", "Artist"),
        audio: g(&kv, "AudioFilename"),
        charts: vec![Read1 {
            keys,
            name: tidy(&g(&kv, "Version"), keys),
            notes,
            sv: scroll_of(&red, &green, last, false),
            bpm: red,
            mines: vec![],
            od: g(&kv, "OverallDifficulty")
                .trim()
                .parse()
                .ok()
                .map(|x: f64| x.clamp(0., 10.)),
        }],
        skip: vec![],
    }
}

/// Only the part of YAML that Quaver writes.
pub fn read_qua(t: &str) -> Found {
    let val = |s: &str| -> String {
        let s = s.trim();
        if s == "~" || s == "null" {
            return String::new();
        }
        if s.starts_with('\'') {
            return s[1..s.rfind('\'').unwrap_or(1).max(1)].replace("''", "'");
        }
        if s.starts_with('"') {
            return serde_json::from_str(s).unwrap_or(s.trim_matches('"').into());
        }
        s.into()
    };
    let (top, row) = (
        Regex::new(r"^([A-Za-z]\w*):(.*)$").unwrap(),
        Regex::new(r"^( *)(- )?(\w+): *(.*)$").unwrap(),
    );
    let mut kv: HashMap<String, String> = HashMap::new();
    let mut lists: HashMap<String, Vec<HashMap<String, String>>> = HashMap::new();
    let mut list: Option<String> = None;
    let mut dash: i64 = -1;
    let mut item = false;
    for l in lines(t) {
        if let Some(m) = top.captures(l) {
            kv.insert(m[1].into(), val(&m[2]));
            lists.insert(m[1].into(), vec![]);
            list = Some(m[1].into());
            item = false;
            dash = -1;
            continue;
        }
        let (Some(k), Some(m)) = (&list, row.captures(l)) else {
            continue;
        };
        let at = m[1].len() as i64;
        let q = lists.get_mut(k).unwrap();
        let is_dash = m.get(2).is_some();
        if is_dash && (dash < 0 || at == dash) {
            dash = at;
            q.push(HashMap::from([(m[3].to_string(), val(&m[4]))]));
            item = true
        } else if item && !is_dash && at == dash + 2 {
            q.last_mut().unwrap().insert(m[3].into(), val(&m[4]));
        }
    }
    let g = |k: &str| kv.get(k).cloned().unwrap_or_default();
    let yes = |k: &str| g(k).eq_ignore_ascii_case("true");
    let keys = num(&g("Mode").chars().filter(|c| c.is_ascii_digit()).collect::<String>()) as usize
        + yes("HasScratchKey") as usize;
    let z = |m: &HashMap<String, String>, k: &str, d: f64| {
        m.get(k).map_or(d, |v| {
            let n = num(v);
            if n.is_nan() {
                d
            } else {
                n
            }
        })
    };
    let empty = vec![];
    let l = |k: &str| lists.get(k).unwrap_or(&empty); // anything left out of the file is zero
    let red: Vec<Tempo> = l("TimingPoints")
        .iter()
        .map(|p| tempo(z(p, "StartTime", 0.) / 1000., p.get("Bpm").map_or(f64::NAN, |x| num(x))))
        .collect();
    let plain = yes("BPMDoesNotAffectScrollVelocity");
    let mut green: Vec<(f64, f64)> = if plain {
        vec![(-1e4, kv.get("InitialScrollVelocity").map_or(1., |x| num(x)))]
    } else {
        vec![]
    };
    green.extend(
        l("SliderVelocities")
            .iter()
            .map(|p| (z(p, "StartTime", 0.) / 1000., z(p, "Multiplier", 0.))),
    );
    let all = l("HitObjects");
    let lane = |n: &HashMap<String, String>| (if z(n, "Lane", 0.) == 0. { 1. } else { z(n, "Lane", 0.) }) as i64 - 1;
    let mine = |n: &&HashMap<String, String>| n.get("Type").map_or(false, |t| t.to_lowercase().contains("mine"));
    let last = all.iter().fold(0f64, |a, n| {
        let e = z(n, "EndTime", 0.);
        a.max(if e != 0. { e } else { z(n, "StartTime", 0.) } / 1000.)
    });
    Found {
        title: g("Title"),
        artist: g("Artist"),
        audio: g("AudioFile"),
        charts: vec![Read1 {
            keys,
            name: tidy(&g("DifficultyName"), keys),
            notes: all
                .iter()
                .filter(|n| !mine(n))
                .map(|n| (z(n, "StartTime", 0.) / 1000., lane(n), z(n, "EndTime", 0.) / 1000.))
                .collect(),
            mines: all
                .iter()
                .filter(mine)
                .map(|n| (z(n, "StartTime", 0.) / 1000., lane(n)))
                .collect(),
            sv: scroll_of(&red, &green, last, plain),
            bpm: red,
            od: None,
        }],
        skip: vec![],
    }
}

type Tags = HashMap<String, String>;

struct Seg {
    b: f64,
    nt: f64,
    t: f64,
    r: f64,
    peak: f64,
    real: bool,
}

/// StepMania counts in beats. This turns a beat into seconds through tempo changes, stops, delays and skipped parts.
struct Clock {
    seg: Vec<Seg>,
    fakes: Vec<(f64, f64)>,
    bpm: Vec<Tempo>,
    go: Vec<(f64, f64, f64)>,
}

impl Clock {
    fn new(t: &Tags) -> Clock {
        let pairs = |k: &str| -> Vec<(f64, f64)> {
            t.get(k).map_or(vec![], |s| {
                s.split(',')
                    .filter_map(|x| {
                        let mut p = x.split('=');
                        let (a, b) = (lead(p.next()?), lead(p.next()?));
                        (a.is_finite() && b.is_finite()).then_some((a, b))
                    })
                    .collect()
            })
        };
        let near = |a: f64, b: f64| (a - b).abs() < 1e-6;
        let mut ev: Vec<(f64, u8, f64)> = vec![];
        let mut add = |l: Vec<(f64, f64)>, k: u8| {
            for (b, v) in l {
                ev.push((b.max(0.), k, v))
            }
        };
        add(pairs("BPMS"), 1);
        add(pairs("WARPS").into_iter().filter(|x| x.1 > 0.).collect(), 2);
        add(pairs("DELAYS"), 0);
        add(
            if t.get("STOPS").map_or(false, |s| !s.is_empty()) {
                pairs("STOPS")
            } else {
                pairs("FREEZES")
            },
            3,
        );
        add(pairs("SCROLLS"), 5);
        let more: Vec<_> = ev.iter().filter(|e| e.1 == 2).map(|e| (e.0 + e.2, 4u8, 0.)).collect();
        ev.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        ev.extend(more);
        ev.push((0., 4, 0.));
        ev.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let off = t.get("OFFSET").map_or(0., |x| lead(x));
        let (mut b, mut now, mut bpm, mut warp, mut scroll, mut peak) = (
            0.,
            -(if off.is_nan() { 0. } else { off }),
            pairs("BPMS").first().map(|x| x.1).filter(|x| *x != 0.).unwrap_or(120.),
            0f64,
            1.,
            -1e9f64,
        );
        let mut r = 60. / bpm;
        let (mut seg, mut bp, mut go): (Vec<Seg>, Vec<Tempo>, Vec<(f64, f64, f64)>) = (vec![], vec![], vec![]);
        let mut i = 0;
        while i < ev.len() {
            let eb = ev[i].0;
            now += (eb - b) * r;
            b = eb;
            let mut next = i;
            while next < ev.len() && near(ev[next].0, eb) {
                next += 1
            }
            let here = |k: u8| ev[i..next].iter().filter(move |e| e.1 == k).map(|e| e.2);
            let mut hold = false;
            for v in here(5) {
                scroll = v
            }
            for v in here(0) {
                go.push((now, 0., 1.));
                now += v;
                hold = true
            }
            let nt = now;
            for v in here(1) {
                if v != 0. {
                    bpm = v
                }
            }
            for v in here(2) {
                warp = warp.max(b + v)
            }
            let real = now >= peak - 1e-4 && (warp <= b + 1e-6 || hold || here(3).next().is_some());
            peak = peak.max(now);
            for v in here(3) {
                if v > 0. {
                    go.push((now, 0., 1.))
                }
                now += v
            }
            peak = peak.max(now);
            r = if warp > b + 1e-6 { 0. } else { 60. / bpm };
            seg.push(Seg {
                b,
                nt,
                t: now,
                r,
                peak,
                real,
            });
            i = next;
            if r > 0. {
                let late = (peak - now).max(0.);
                let pb = b + late / r;
                go.push((now + late, scroll, bpm));
                if i >= ev.len() || pb < ev[i].0 - 1e-6 {
                    bp.push(Tempo {
                        at: now + late,
                        bpm,
                        beat: round(pb.rem_euclid(4.), 6),
                    })
                }
            }
        }
        Clock {
            seg,
            fakes: pairs("FAKES"),
            bpm: bp,
            go,
        }
    }

    fn spot(&self, x: f64) -> &Seg {
        &self.seg[self.seg.partition_point(|s| s.b <= x + 1e-6).saturating_sub(1)]
    }

    fn at(&self, x: f64) -> f64 {
        let s = self.spot(x);
        if (x - s.b).abs() < 1e-6 {
            s.nt
        } else {
            s.t + (x - s.b) * s.r
        }
    }

    fn real(&self, x: f64) -> bool {
        if self.fakes.iter().any(|f| x >= f.0 - 1e-6 && x < f.0 + f.1 - 1e-6) {
            return false;
        }
        let s = self.spot(x);
        if (x - s.b).abs() < 1e-6 {
            s.real
        } else {
            s.r > 0. && self.at(x) >= s.peak - 1e-4
        }
    } // skipped parts can not be hit
    fn scroll(&self, last: f64) -> Vec<(f64, f64)> {
        let red: Vec<Tempo> = self
            .go
            .iter()
            .filter(|x| x.1 != 0. || x.2 != 1.)
            .map(|x| tempo(x.0, x.2))
            .collect();
        let base = usual(&red, last);
        let mut o: Vec<(f64, f64)> = vec![];
        for (t, m, b) in &self.go {
            let v = if *m == 0. { 0. } else { m * b / base };
            match o.last_mut() {
                Some(l) if (l.0 - t).abs() < 1e-9 => l.1 = v,
                _ => o.push((*t, v)),
            }
        }
        o.sort_by(|a, b| a.0.total_cmp(&b.0));
        drop_same(o)
    }
}

pub fn read_sm(t: &str) -> Found {
    let t = Regex::new(r"//[^\n]*").unwrap().replace_all(t, "").to_string();
    let t = Regex::new(r";[ \t]*#").unwrap().replace_all(&t, ";\n#").to_string();
    let (mut top, mut found, mut in_chart): (Tags, Vec<Tags>, bool) = (Tags::new(), vec![], false);
    let starts: Vec<(usize, usize)> = Regex::new(r"(?:^|\n)\s*#")
        .unwrap()
        .find_iter(&t)
        .map(|m| (m.start(), m.end()))
        .collect();
    let un = Regex::new(r"\\(.)").unwrap();
    for (n, (_, a)) in starts.iter().enumerate() {
        let p = &t[*a..starts.get(n + 1).map_or(t.len(), |x| x.0)];
        let Some(i) = p.find(':') else { continue };
        let k = p[..i].trim().to_uppercase();
        let b = p.as_bytes();
        let mut e = i + 1;
        while e < b.len() && (b[e] != b';' || b[e - 1] == b'\\') {
            e += 1
        }
        let v = &p[i + 1..e];
        let plain = un.replace_all(v, "$1").trim().to_string();
        if k == "NOTEDATA" {
            found.push(Tags::new());
            in_chart = true
        } else if k == "NOTES" || k == "NOTES2" {
            if in_chart {
                found.last_mut().unwrap().insert("NOTES".into(), v.into());
            } else {
                let f: Vec<&str> = v.splitn(6, ':').collect();
                if f.len() == 6 {
                    found.push(
                        ["STEPSTYPE", "DESCRIPTION", "DIFFICULTY", "METER"]
                            .iter()
                            .zip(&f)
                            .map(|(a, b)| (a.to_string(), b.trim().to_string()))
                            .chain([("NOTES".to_string(), f[5].to_string())])
                            .collect(),
                    )
                }
            }
        } else if in_chart {
            found.last_mut().unwrap().insert(k, plain);
        } else {
            top.entry(k).or_insert(plain);
        }
    }
    let g = |m: &Tags, k: &str| m.get(k).cloned().unwrap_or_default();
    let mut o = Found::default();
    let mut same: Option<Clock> = None;
    let strip = Regex::new(r"\{[^}]*\}|\[[^\]]*\]").unwrap();
    for f in &found {
        let kind = g(f, "STEPSTYPE").to_lowercase();
        let keys = match kind.as_str() {
            "dance-single" => 4,
            "pump-single" => 5,
            "dance-solo" | "pump-halfdouble" => 6,
            "kb7-single" => 7,
            _ => 0,
        };
        if keys == 0 || g(f, "NOTES").is_empty() {
            o.skip.push(if kind.is_empty() { "unknown".into() } else { kind });
            continue;
        }
        let own;
        let ck = if !g(f, "BPMS").is_empty() {
            let mut m = f.clone();
            if !m.contains_key("OFFSET") {
                if let Some(x) = top.get("OFFSET") {
                    m.insert("OFFSET".into(), x.clone());
                }
            }
            own = Clock::new(&m);
            &own
        } else {
            &*same.get_or_insert_with(|| Clock::new(&top))
        };
        let (mut notes, mut mines, mut open): (Vec<(f64, i64, f64)>, Vec<(f64, i64)>, [Option<usize>; 7]) =
            (vec![], vec![], [None; 7]);
        for (m, bar) in g(f, "NOTES").split(',').enumerate() {
            let bar = strip.replace_all(bar, "").to_string();
            let rows: Vec<&str> = bar.split_whitespace().collect();
            for (i, r) in rows.iter().enumerate() {
                let b = (m as f64 + i as f64 / rows.len() as f64) * 4.;
                for (c, x) in r.bytes().take(keys).enumerate() {
                    match x {
                        b'0' | b'F' | b'K' => {}
                        b'M' => {
                            if ck.real(b) {
                                mines.push((ck.at(b), c as i64))
                            }
                        }
                        b'3' => {
                            if let Some(h) = open[c].take() {
                                notes[h].2 = ck.at(b)
                            }
                        }
                        _ => {
                            if ck.real(b) {
                                notes.push((ck.at(b), c as i64, 0.));
                                if x == b'2' || x == b'4' {
                                    open[c] = Some(notes.len() - 1)
                                }
                            }
                        }
                    }
                }
            }
        }
        let ours = g(&top, "CREDIT") == "Featherkey";
        let nice = match g(f, "DIFFICULTY").to_lowercase().as_str() {
            "beginner" => "Beginner",
            "easy" => "Easy",
            "medium" => "Medium",
            "hard" => "Hard",
            "challenge" => "Challenge",
            _ => "",
        };
        let (d, cn) = (g(f, "DESCRIPTION"), g(f, "CHARTNAME"));
        let name = clean(&if ours && !d.is_empty() {
            d
        } else if !cn.is_empty() {
            cn
        } else if !nice.is_empty() {
            format!("{nice} {}", g(f, "METER"))
        } else if !d.is_empty() {
            d
        } else {
            "Edit".into()
        });
        let last = notes.last().map_or(0., |n| n.0);
        o.charts.push(Read1 {
            keys,
            name: if name.is_empty() { "Chart".into() } else { name },
            notes,
            mines,
            sv: ck.scroll(last),
            bpm: ck.bpm.clone(),
            od: None,
        })
    }
    let or = |a: &str, b: &str| {
        let x = g(&top, a);
        if x.is_empty() {
            g(&top, b)
        } else {
            x
        }
    };
    let sub = or("SUBTITLE", "SUBTITLETRANSLIT");
    o.title = or("TITLE", "TITLETRANSLIT")
        + &if sub.is_empty() {
            String::new()
        } else {
            format!(" {sub}")
        };
    o.artist = or("ARTIST", "ARTISTTRANSLIT");
    o.audio = g(&top, "MUSIC");
    o
}

/// Reads any of the three by its file name.
pub fn read(name: &str, t: &str) -> Found {
    match ext(name).as_str() {
        "osu" => read_osu(t),
        "qua" => read_qua(t),
        _ => read_sm(t),
    }
}

/// The background and the banner a chart file names.
pub fn pictures(name: &str, t: &str) -> [String; 2] {
    let un = |s: &str| {
        s.trim()
            .trim_matches(|c| c == '"' || c == '\'')
            .replace("\\\\", "/")
            .replace('\\', "/")
    };
    let find = |r: &str| Regex::new(r).unwrap().captures(t).map_or(String::new(), |m| un(&m[1]));
    match ext(name).as_str() {
        "osu" => [find(r#"(?m)^\s*0\s*,\s*-?\d+\s*,\s*"([^"\r\n]+)""#), String::new()],
        "qua" => [
            find(r"(?m)^BackgroundFile:[ \t]*([^\r\n]*)"),
            find(r"(?m)^BannerFile:[ \t]*([^\r\n]*)"),
        ],
        _ => [find(r"(?i)#BACKGROUND:([^;\r\n]*)"), find(r"(?i)#BANNER:([^;\r\n]*)")],
    }
}
// ---------- files, folders and packs
fn is_pic(p: &str) -> bool {
    matches!(ext(p).as_str(), "png" | "jpg" | "jpeg" | "bmp")
}

pub fn ext(p: &str) -> String {
    p.rsplit('/')
        .next()
        .unwrap()
        .rsplit_once('.')
        .map_or(String::new(), |x| x.1.to_lowercase())
}

pub fn is_song(p: &str) -> bool {
    matches!(ext(p).as_str(), "osu" | "qua" | "sm" | "ssc")
}

pub fn is_sound(p: &str) -> bool {
    matches!(ext(p).as_str(), "mp3" | "ogg" | "oga" | "opus" | "wav" | "flac" | "m4a")
}

pub fn is_pack(p: &str) -> bool {
    matches!(
        ext(p).as_str(),
        "osz" | "qp" | "zip" | "7z" | "osk" | "qs" | "smzip" | "fnfc"
    )
}

pub fn dir_of(p: &str) -> &str {
    p.rfind('/').map_or("", |i| &p[..=i])
}

pub fn stem(p: &str) -> String {
    let n = p.rsplit('/').next().unwrap();
    n.rsplit_once('.').map_or(n, |x| x.0).into()
}

fn tidy_path(p: &str) -> String {
    p.replace('\\', "/").trim_start_matches('/').to_string()
}

fn junk(p: &str) -> bool {
    p.split('/').any(|x| x == "__MACOSX" || x.starts_with("._"))
}

/// The song without the voices, in a mod of Friday Night Funkin'.
pub fn is_inst(p: &str) -> bool {
    let s = stem(p).to_lowercase();
    is_sound(p) && (s == "inst" || s.starts_with("inst-"))
}

/// What is worth unpacking, by its name. Nothing here uses the videos and other extras that come with songs.
fn worth(l: &[String]) -> Vec<bool> {
    let songs = l.iter().any(|x| is_song(x) || matches!(ext(x).as_str(), "osz" | "qp"));
    l.iter()
        .map(|p| !songs || is_song(p) || is_sound(p) || is_pack(p) || is_pic(p))
        .collect()
}

/// The names in a .zip or .7z, without unpacking it.
fn names_in(p: &Path) -> Vec<String> {
    let Ok(f) = fs::File::open(p) else { return vec![] };
    if let Ok(z) = zip::ZipArchive::new(std::io::BufReader::new(f)) {
        return z.file_names().map(tidy_path).collect();
    }
    sevenz_rust2::Archive::open(p).map_or(vec![], |a| a.files.iter().map(|f| tidy_path(f.name())).collect())
}

/// Opens a .zip or .7z. `worth` gets all the names, and says which ones to unpack.
pub fn unpack(b: Vec<u8>, worth: fn(&[String]) -> Vec<bool>) -> Result<Vec<Item>, String> {
    let mut o = vec![];
    let good = |n: &str| !n.is_empty() && !n.ends_with('/') && !junk(n);
    if b.starts_with(b"PK") {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).map_err(|e| e.to_string())?;
        let names: Vec<String> = (0..z.len())
            .map(|i| z.by_index_raw(i).map_or(String::new(), |f| tidy_path(f.name())))
            .collect();
        let want = worth(&names);
        for (i, n) in names.into_iter().enumerate() {
            if !good(&n) || !want[i] {
                continue;
            }
            let mut f = z.by_index(i).map_err(|e| e.to_string())?;
            let mut d = vec![];
            f.read_to_end(&mut d).map_err(|e| e.to_string())?;
            o.push(Item {
                path: n,
                data: Src::Mem(d),
            })
        }
        return Ok(o);
    }
    if b.starts_with(&[0x37, 0x7a, 0xbc, 0xaf]) {
        let mut r = sevenz_rust2::ArchiveReader::new(std::io::Cursor::new(b), sevenz_rust2::Password::empty())
            .map_err(|e| e.to_string())?;
        let names: Vec<String> = r.archive().files.iter().map(|f| tidy_path(f.name())).collect();
        let want: HashSet<String> = worth(&names)
            .into_iter()
            .zip(names)
            .filter_map(|x| x.0.then_some(x.1))
            .collect();
        r.for_each_entries(|f, d| {
            let n = tidy_path(f.name());
            if f.is_directory() || !good(&n) || !want.contains(&n) {
                std::io::copy(d, &mut std::io::sink())?;
                return Ok(true);
            }
            let mut v = Vec::with_capacity(f.size().min(64 << 20) as usize);
            d.read_to_end(&mut v)?;
            o.push(Item {
                path: n,
                data: Src::Mem(v),
            });
            Ok(true)
        })
        .map_err(|e| e.to_string())?;
        return Ok(o);
    }
    Err(if b.starts_with(b"Rar!") {
        ".rar is not supported. Unpack it, then drop the folder here.".into()
    } else {
        "This app cannot open this type of file.".into()
    })
}

/// Every file in a folder.
pub fn walk(p: &Path, at: &str, o: &mut Vec<Item>) {
    let n = p.file_name().map_or(String::new(), |x| x.to_string_lossy().to_string());
    if p.is_dir() {
        let mut l: Vec<PathBuf> = fs::read_dir(p)
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        l.sort();
        for x in l {
            walk(&x, &format!("{at}{n}/"), o)
        }
    } else if !junk(&n) {
        o.push(Item {
            path: format!("{at}{n}"),
            data: Src::Disk(p.into()),
        })
    }
}

fn many(n: usize, w: &str) -> String {
    format!("{n} {w}{}", if n == 1 { "" } else { "s" })
}

impl Store {
    /// Works out what was dropped: songs, skins, a backup, or a mix.
    pub fn take(&mut self, paths: &[PathBuf], say: &mut dyn FnMut(String)) -> Result<String, String> {
        let mut flat = vec![];
        for p in paths {
            walk(p, "", &mut flat)
        }
        let (mut songs, mut skins, mut loose, mut said, mut bad): (
            Vec<Item>,
            Vec<(String, Vec<Item>)>,
            Vec<Item>,
            Vec<String>,
            Vec<String>,
        ) = (vec![], vec![], vec![], vec![], vec![]);
        // Friday Night Funkin' mods, and the folder each was in
        let mut mods: Vec<(PathBuf, String)> = vec![];
        for f in flat {
            if !is_pack(&f.path) {
                if ext(&f.path) == "rar" {
                    bad.push(format!(
                        "{} is a .rar. Unpack it, then drop the folder here.",
                        f.path.rsplit('/').next().unwrap()
                    ))
                } else {
                    loose.push(f)
                }
                continue;
            }
            let name = f.path.rsplit('/').next().unwrap().to_string();
            say(format!("Unpacking {name}"));
            if let Src::Disk(p) = &f.data {
                if fs::File::open(p)
                    .ok()
                    .and_then(|x| zip::ZipArchive::new(std::io::BufReader::new(x)).ok())
                    .map_or(false, |mut z| z.by_name("featherkey.json").is_ok())
                {
                    said.push(self.load_backup(p, say)?);
                    continue;
                }
                if addon::is_mod(&names_in(p)) {
                    mods.push((p.clone(), dir_of(&f.path).into()));
                    continue;
                }
            }
            let l = match f.bytes().map_err(|e| e.to_string()).and_then(|b| unpack(b, worth)) {
                Ok(l) => l,
                Err(e) => {
                    bad.push(format!("{name}: {e}"));
                    continue;
                }
            };
            let s = stem(&f.path);
            let mut hit = false;
            let mut mine = vec![];
            let at = dir_of(&f.path).to_string();
            for x in l {
                if matches!(ext(&x.path).as_str(), "osz" | "qp") {
                    hit = true;
                    if let Ok(b) = x.bytes().map_err(|e| e.to_string()).and_then(|b| unpack(b, worth)) {
                        let q = stem(&x.path);
                        for y in b {
                            mine.push(Item {
                                path: format!("{at}{s}/{q}/{}", y.path),
                                data: y.data,
                            })
                        }
                    }
                } else {
                    hit |= is_song(&x.path);
                    mine.push(Item {
                        path: format!("{at}{s}/{}", x.path),
                        data: x.data,
                    })
                }
            }
            // our own song files, when a few were exported together
            let own =
                |x: &Item| ext(&x.path) == "txt" && x.bytes().map_or(false, |b| text(&b).starts_with("featherkey 1"));
            if hit {
                songs.extend(mine)
            } else if mine.iter().any(own) {
                loose.extend(mine)
            } else {
                skins.push((s, mine))
            }
        }
        // a mod that is a folder, or the files of one song
        let names: Vec<String> = loose.iter().map(|f| f.path.clone()).collect();
        if addon::is_mod(&names) {
            mods.extend(
                paths
                    .iter()
                    .filter(|p| p.is_dir() || !is_pack(&p.to_string_lossy()))
                    .map(|p| (p.clone(), String::new())),
            );
            if !names.iter().any(|n| is_song(n)) {
                // nothing else here can use the rest of it
                loose.retain(|f| ext(&f.path) == "txt")
            }
        }
        // its files are only needed until the songs are added
        let mut got = None;
        if !mods.is_empty() {
            match addon::read(&mods, say) {
                Ok(mut g) => {
                    songs.append(&mut g.songs);
                    skins.append(&mut g.skins);
                    bad.append(&mut g.bad);
                    got = Some(g)
                }
                Err(e) => bad.push(e),
            }
        }
        let texts: Vec<String> = loose
            .iter()
            .filter(|f| ext(&f.path) == "txt" && f.size() < 50_000_000)
            .filter_map(|f| f.bytes().ok())
            .map(|b| text(&b))
            .filter(|t| t.starts_with("featherkey 1"))
            .collect();
        let sounds: Vec<usize> = (0..loose.len()).filter(|&i| is_sound(&loose[i].path)).collect();
        if !sounds.is_empty()
            && songs.is_empty()
            && skins.is_empty()
            && !loose
                .iter()
                .any(|f| is_song(&f.path) || f.path.to_lowercase().ends_with("skin.ini"))
        {
            for i in sounds {
                let f = &loose[i];
                say(format!("Finding the beat of {}", stem(&f.path)));
                match self.add_sound(f) {
                    Ok(m) => said.push(m),
                    Err(e) => bad.push(e),
                }
            }
            self.save();
            said.extend(bad);
            return Ok(said.join(" "));
        }
        if loose.iter().any(|f| {
            matches!(
                f.path.rsplit('/').next().unwrap().to_lowercase().as_str(),
                "skin.ini" | "noteskin.lua"
            )
        }) && !loose.iter().any(|f| is_song(&f.path))
        {
            skins.push(("Skin".into(), loose))
        } else if loose.iter().any(|f| is_song(&f.path)) {
            songs.extend(loose)
        } else if (!loose.is_empty() || got.is_some())
            && songs.is_empty()
            && skins.is_empty()
            && said.is_empty()
            && bad.is_empty()
            && texts.is_empty()
        {
            return Err("There is nothing the app can use.".into());
        }
        for t in texts {
            match self.add_text(&t) {
                // the same thing isn't said for every one of them
                Ok(m) if said.contains(&m) => {}
                Ok(m) => said.push(m),
                Err(e) => bad.push(e),
            }
        }
        let with_songs = !songs.is_empty();
        if with_songs {
            said.push(self.add_songs(songs, say))
        }
        let mut names = vec![];
        for (label, l) in skins {
            match self.add_skins(&l, &label, say) {
                Ok(n) => names.extend(n),
                Err(e) => bad.push(format!("{label}: {e}")),
            }
        }
        if !names.is_empty() {
            self.load_skins();
            // it was the songs you wanted, so your skin stays
            if !with_songs {
                self.settings.skin = format!("skin:{}", names[0])
            }
            said.push(if names.len() == 1 {
                if with_songs {
                    format!("Added the skin {}. Pick it in Settings, Customize.", names[0])
                } else {
                    format!("Added the skin {}.", names[0])
                }
            } else {
                format!("Added {} skins. Pick one in Settings, Customize.", names.len())
            })
        }
        self.save();
        said.extend(bad);
        Ok(said.join(" "))
    }

    /// A sound file becomes a new song with an empty chart, ready for the editor.
    fn add_sound(&mut self, f: &Item) -> Result<String, String> {
        let name = f.path.rsplit('/').next().unwrap().to_string();
        let b = f.bytes().map_err(|e| e.to_string())?;
        let p = crate::audio::decode(b.clone()).map_err(|e| format!("{name}: {e}"))?;
        let (bpm, first) = crate::app::find_beat(&p);
        let t = stem(&name).replace('_', " ");
        let t = Regex::new(r"^\d+\s*-\s*").unwrap().replace(&t, "").trim().to_string();
        let t = if t.is_empty() { "My song".into() } else { t };
        let mut title = t.clone();
        let mut n = 2;
        while self.songs.iter().any(|s| s.title == title) {
            title = format!("{t} {n}");
            n += 1
        }
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let mut s = Song {
            id: format!("own:{ms}"),
            title: title.clone(),
            length: (p.seconds() * 10.).round() / 10.,
            tempo: vec![tempo(first, bpm)],
            charts: vec![Chart {
                keys: 4,
                name: "New chart".into(),
                notes: vec![],
                tempo: None,
                editable: true,
            }],
            ..Default::default()
        };
        self.keep_song(&mut s, Some(&b), &[]).map_err(|e| e.to_string())?;
        self.songs.push(s.into());
        self.settings.song = title.clone();
        self.settings.pick = 0;
        self.opened = true;
        Ok(format!("Added {title}, {bpm} BPM. Check the beat with the metronome."))
    }

    /// Our own song file. It has no sound in it, so the song has to be here already.
    fn add_text(&mut self, t: &str) -> Result<String, String> {
        let x = crate::chart::parse(t);
        let i = self
            .songs
            .iter()
            .position(|s| s.title == x.title)
            .ok_or(format!("Add the song {} first, then its charts.", x.title))?;
        let mut home = Song::clone(&self.songs[i]);
        let mut n = 0;
        for mut c in x.charts {
            if c.notes.is_empty() || home.charts.iter().any(|q| q.keys == c.keys && q.notes == c.notes) {
                continue;
            }
            let name = c.name.clone();
            let mut k = 2;
            while home.charts.iter().any(|q| q.keys == c.keys && q.name == c.name) {
                c.name = format!("{name} {k}");
                k += 1
            }
            let tempo = c.tempo.take().unwrap_or(x.tempo.clone());
            if tempo != home.tempo {
                c.tempo = Some(tempo)
            }
            c.editable = true;
            home.charts.push(c);
            n += 1
        }
        if n == 0 {
            return Ok("You already have those charts.".into());
        }
        self.keep_song(&mut home, None, &[]).map_err(|e| e.to_string())?;
        self.settings.song = home.title.clone();
        self.settings.pick = home.charts.len() - n;
        self.songs[i] = home.into();
        Ok(format!("Added {} to {}.", many(n, "chart"), x.title))
    }

    /// Charts sit beside their audio, so the folder and the audio name decide which charts belong together.
    fn add_songs(&mut self, list: Vec<Item>, say: &mut dyn FnMut(String)) -> String {
        /// A song that came with others in one beatmap: its own name, what all of them are called, and which beatmap.
        struct Set {
            name: String,
            big: String,
            key: String,
        }
        struct Group {
            key: String,
            title: String,
            set: Option<Set>,
            artist: String,
            audio: usize,
            art: [Option<usize>; 2],
            pack: String,
            charts: Vec<Chart>,
            tempos: Vec<Vec<Tempo>>,
            from: Vec<(String, String)>,
        }
        let by: HashMap<String, usize> = list
            .iter()
            .enumerate()
            .map(|(i, f)| (f.path.to_lowercase(), i))
            .collect();
        let files: Vec<usize> = (0..list.len())
            .filter(|&i| {
                let p = &list[i].path;
                is_song(p) && !(ext(p) == "sm" && by.contains_key(&(p[..p.len() - 3].to_lowercase() + ".ssc")))
            })
            .collect();
        let mut skipped: Vec<(String, usize)> = vec![];
        let mut groups: Vec<Group> = vec![];
        let mut skip = |w: String| match skipped.iter_mut().find(|x| x.0 == w) {
            Some(x) => x.1 += 1,
            None => skipped.push((w, 1)),
        };
        for (n, &i) in files.iter().enumerate() {
            if n % 5 == 0 {
                say(format!("Reading {} of {}", n + 1, files.len()))
            }
            let f = &list[i];
            let Ok(b) = f.bytes() else { continue };
            let t = text(&b);
            let x = read(&f.path, &t);
            for s in &x.skip {
                skip(s.clone())
            }
            let dir = dir_of(&f.path);
            let mut l: Vec<(Chart, Vec<Tempo>)> = vec![];
            for c in x.charts {
                if !(4..=7).contains(&c.keys) {
                    skip(format!("{}K", c.keys));
                    continue;
                }
                let notes = tidy_notes(c.notes, c.keys);
                if notes.is_empty() {
                    skip("empty".into());
                    continue;
                }
                l.push((
                    Chart {
                        keys: c.keys,
                        name: c.name,
                        notes,
                        tempo: None,
                        editable: true,
                    },
                    tidy_bpm(c.bpm),
                ))
            }
            if l.is_empty() {
                continue;
            }
            let named = x.audio.replace('\\', "/");
            let named = named.strip_prefix("./").or(named.strip_prefix('/')).unwrap_or(&named);
            let mut a = if named.is_empty() {
                None
            } else {
                by.get(&format!("{dir}{named}").to_lowercase()).copied()
            };
            if a.is_none() && ext(&f.path).starts_with('s') {
                a = list.iter().position(|q| dir_of(&q.path) == dir && is_sound(&q.path))
            }
            let Some(a) = a else {
                skip("no audio file".into());
                continue;
            };
            let named = pictures(&f.path, &t);
            let guess = |ends: &[&str], has: &[&str]| {
                list.iter().position(|q| {
                    dir_of(&q.path) == dir && is_pic(&q.path) && {
                        let s = stem(&q.path).to_lowercase();
                        ends.iter().any(|e| {
                            s == *e
                                || s.ends_with(&format!("-{e}"))
                                || s.ends_with(&format!(" {e}"))
                                || s.ends_with(&format!("_{e}"))
                        }) || has.iter().any(|h| s.contains(h))
                    }
                })
            };
            let art = [0, 1].map(|n| {
                (!named[n].is_empty())
                    .then(|| {
                        by.get(&format!("{dir}{}", named[n].trim_start_matches("./")).to_lowercase())
                            .copied()
                            .filter(|i| is_pic(&list[*i].path))
                    })
                    .flatten()
                    .or_else(|| {
                        if ext(&f.path).starts_with('s') {
                            if n == 0 {
                                guess(&["bg"], &["background"])
                            } else {
                                guess(&["bn"], &["banner"])
                            }
                        } else {
                            None
                        }
                    })
            });
            let key = format!("{}|{}", list[a].path, clean(&x.title).to_lowercase());
            let g = match groups.iter().position(|g| g.key == key) {
                Some(g) => g,
                None => {
                    let t = clean(&x.title);
                    groups.push(Group {
                        key,
                        title: if t.is_empty() { stem(&list[a].path) } else { t },
                        set: None,
                        artist: clean(&x.artist),
                        audio: a,
                        art,
                        pack: {
                            let s: Vec<&str> = f.path.split('/').collect();
                            if s.len() > 2 {
                                s[s.len() - 3].into()
                            } else {
                                String::new()
                            }
                        },
                        charts: vec![],
                        tempos: vec![],
                        from: vec![],
                    });
                    groups.len() - 1
                }
            };
            for n in 0..2 {
                if groups[g].art[n].is_none() {
                    groups[g].art[n] = art[n]
                }
            }
            for (c, t) in l {
                groups[g].charts.push(c);
                groups[g].tempos.push(t)
            }
            groups[g].from.push((f.path.clone(), t));
        }
        let (mut new, mut added_all, mut twice, mut first, mut full, mut drawn) = (0, 0, 0, None, false, 0);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let total = groups.len();
        let home_of = |g: &Group| dir_of(&g.from[0].0).to_string();
        let packs: HashSet<(String, String)> = groups.iter().map(|g| (g.pack.clone(), home_of(g))).collect();
        // songs that came as one: from the same folder, and the same beatmap if the files say so
        let mut sets: HashMap<(String, String), Vec<usize>> = HashMap::new();
        for (i, g) in groups.iter().enumerate() {
            let number = crate::sets::number(&g.from[0].1).filter(|x| x.parse::<i64>().is_ok());
            sets.entry((home_of(g), number.unwrap_or_default()))
                .or_default()
                .push(i)
        }
        for ((dir, number), l) in sets.into_iter().filter(|x| x.1.len() > 1) {
            let mut titles: Vec<(String, Vec<usize>)> = vec![];
            for i in l {
                let t = groups[i].title.clone();
                match titles.iter_mut().find(|x| x.0 == t) {
                    Some(x) => x.1.push(i),
                    None => titles.push((t, vec![i])),
                }
            }
            // loose files, or different songs that only happen to be in one folder
            if number.is_empty() && (dir.is_empty() || titles.iter().all(|x| x.1.len() < 2)) {
                continue;
            }
            // called what most of them are called, or else what the folder is called
            let most = titles.iter().map(|x| x.1.len()).max().unwrap();
            let big = if most > 1 || titles.len() == 2 {
                titles.iter().find(|x| x.1.len() == most).unwrap().0.clone()
            } else {
                let name = dir.trim_end_matches('/').rsplit('/').next().unwrap_or("");
                let name = clean(name.trim_start_matches(|c: char| c.is_ascii_digit()));
                if name.is_empty() {
                    titles[0].0.clone()
                } else {
                    name
                }
            };
            let key = format!("{dir} {number}");
            for (title, l) in titles {
                let charts: Vec<Vec<String>> = l
                    .iter()
                    .map(|&i| groups[i].charts.iter().map(|c| c.name.clone()).collect())
                    .collect();
                let names = if l.len() > 1 {
                    crate::sets::names(&title, &charts)
                } else {
                    vec![title]
                };
                for (i, name) in l.into_iter().zip(names) {
                    groups[i].set = Some(Set {
                        name,
                        big: big.clone(),
                        key: key.clone(),
                    })
                }
            }
        }
        // the song each of those belongs to
        let mut whole: HashMap<String, String> = HashMap::new();
        for (i, mut g) in groups.into_iter().enumerate() {
            say(format!("Adding {} of {total}", i + 1));
            let audio = &list[g.audio];
            if audio.size() == 0 {
                skip("no audio file".into());
                continue;
            }
            let mut l: Vec<(Chart, Vec<Tempo>)> = g.charts.drain(..).zip(g.tempos.drain(..)).collect();
            let nps = |c: &Chart| c.notes.len() as f64 / (c.notes[c.notes.len() - 1].time - c.notes[0].time).max(1.);
            let nps = |c: &Chart| if c.notes.len() < 2 { 0. } else { nps(c) };
            l.sort_by(|a, b| a.0.keys.cmp(&b.0.keys).then(nps(&a.0).total_cmp(&nps(&b.0))));
            let size = audio.size();
            let at = self.songs.iter().position(|s| {
                s.audio
                    .as_ref()
                    .and_then(|a| fs::metadata(a).ok())
                    .map_or(false, |m| m.len() == size)
                    && (if s.original_title.is_empty() {
                        &s.title
                    } else {
                        &s.original_title
                    }) == &g.title
                    && s.artist == g.artist
                    && s.audio.as_ref().and_then(|a| fs::read(a).ok()) == audio.bytes().ok()
            });
            let fresh = at.is_none();
            if let (Some(i), Some(set)) = (at, &g.set) {
                let id = self.whole(&self.songs[i].id).to_string();
                whole.entry(set.key.clone()).or_insert(id);
            }
            let mut home = match at {
                Some(i) => Song::clone(&self.songs[i]),
                None => {
                    let name = g.set.as_ref().map_or(&g.title, |x| &x.name).clone();
                    let t = self.free_title(&g.title, name, None);
                    let end = l
                        .iter()
                        .map(|c| {
                            c.0.notes
                                .iter()
                                .rev()
                                .take(60)
                                .fold(0f64, |a, n| a.max(if n.end > 0. { n.end } else { n.time }))
                        })
                        .fold(0., f64::max);
                    Song {
                        id: format!("own:{now}-{}", i + 1),
                        original_title: if t != g.title { g.title.clone() } else { String::new() },
                        title: t,
                        artist: g.artist.clone(),
                        length: end.ceil() + 1.,
                        tempo: l[0].1.clone(),
                        charts: vec![],
                        audio: None,
                        preview: 0.,
                        pack: g.pack.clone(),
                    }
                }
            };
            let mut added = 0;
            for (mut c, t) in l {
                if home.charts.iter().any(|q| {
                    q.keys == c.keys
                        && q.notes.len() == c.notes.len()
                        && q.notes
                            .iter()
                            .zip(&c.notes)
                            .all(|(a, b)| a.lane == b.lane && (a.time - b.time).abs() < 0.001)
                }) {
                    twice += 1;
                    continue;
                }
                let name = c.name.clone();
                let mut k = 2;
                while home.charts.iter().any(|q| q.keys == c.keys && q.name == c.name) {
                    c.name = format!("{name} {k}");
                    k += 1
                }
                if t != home.tempo {
                    c.tempo = Some(t)
                }
                home.charts.push(c);
                added += 1
            }
            let singers = [0, 1, 2].map(|n| {
                let p = crate::cast::file(dir_of(&g.from[0].0), n).to_lowercase();
                by.get(&p).and_then(|i| list[*i].bytes().ok())
            });
            let stage = |st: &Self, id: &str| crate::cast::keep_all(&st.dir, &st.song_dir(id), |n| singers[n].clone());
            if at.is_some() {
                let art = self.keep_art(&home.id, |n| g.art[n].and_then(|i| list[i].bytes().ok()));
                if stage(self, &home.id) || art {
                    drawn += 1
                }
            }
            if added == 0 {
                first = first.or(Some(home.title));
                continue;
            }
            if fresh {
                home.preview = g
                    .from
                    .iter()
                    .map(|f| crate::chart::preview_point(&f.1))
                    .find(|p| *p > 0.)
                    .unwrap_or(0.)
            }
            let sound = if fresh {
                match audio.bytes() {
                    Ok(b) => Some(b),
                    Err(_) => {
                        skip("no audio file".into());
                        continue;
                    }
                }
            } else {
                None
            };
            let from: Vec<(String, Vec<u8>)> = g.from.into_iter().map(|(p, t)| (p, t.into_bytes())).collect();
            match self.keep_song(&mut home, sound.as_deref(), &from) {
                Ok(_) => {
                    if fresh {
                        self.keep_art(&home.id, |n| g.art[n].and_then(|i| list[i].bytes().ok()));
                        stage(self, &home.id);
                    }
                }
                Err(e) => {
                    eprintln!("{e}");
                    full = true;
                    continue;
                }
            }
            if fresh {
                let folders = self.all_folders();
                let tail = |x: &String| x.rsplit('/').next().unwrap().to_string();
                let there = folders.iter().find(|x| !g.pack.is_empty() && tail(x) == g.pack);
                let alone = packs.iter().filter(|p| p.0 == g.pack).count() < 2;
                let p = match there {
                    Some(x) => x.clone(),
                    None if alone => String::new(),
                    None => clean(&g.pack).replace(['/', '\\'], "-"),
                };
                let mut id = home.id.clone();
                if let Some(set) = &g.set {
                    id = whole.entry(set.key.clone()).or_insert(id).clone();
                    let l = &mut self.settings.together;
                    // one that was alone until now
                    l.entry(id.clone()).or_insert((id.clone(), set.big.clone()));
                    l.insert(home.id.clone(), (id.clone(), set.big.clone()));
                }
                self.settings.folder_of.entry(id).or_insert(p);
                new += 1
            }
            added_all += added;
            first = first.or(Some(home.title.clone()));
            match at {
                Some(i) => self.songs[i] = home.into(),
                None => self.songs.push(home.into()),
            }
        }
        if let Some(t) = first {
            self.settings.song = t;
            self.settings.pick = 0
        }
        let why: Vec<String> = skipped
            .iter()
            .map(|(k, n)| if *n > 1 { format!("{k} ({n})") } else { k.clone() })
            .collect();
        let mut o = vec![if added_all > 0 {
            format!(
                "Added {}{}.",
                if new > 0 {
                    many(new, "song") + ", "
                } else {
                    String::new()
                },
                many(added_all, "chart")
            )
        } else if drawn > 0 {
            format!("Added the pictures of {}.", many(drawn, "song"))
        } else if twice > 0 {
            "You already have that.".into()
        } else {
            "Nothing to add in there.".to_string()
        }];
        if !why.is_empty() {
            o.push(format!("Skipped: {}.", why.join(", ")))
        }
        if full {
            o.push("Some could not be saved. Check for space in your drive.".into())
        }
        o.join(" ")
    }

    /// Skins: finds every skin in a pile of files and keeps only the parts a note game uses.
    fn add_skins(&mut self, l: &[Item], label: &str, say: &mut dyn FnMut(String)) -> Result<Vec<String>, String> {
        let base = |p: &str| p.rsplit('/').next().unwrap().to_lowercase();
        let mut roots: Vec<String> = l
            .iter()
            .filter(|f| matches!(base(&f.path).as_str(), "skin.ini" | "noteskin.lua"))
            .map(|f| dir_of(&f.path).to_string())
            .collect();
        let all = roots.clone();
        roots.retain(|r| !all.iter().any(|q| q != r && r.starts_with(q.as_str())));
        // our skins for Etterna come twice, once for each of its folders
        roots.retain(|r| !r.contains("/kb7/") || !all.contains(&r.replacen("/kb7/", "/dance/", 1)));
        let mut seen = HashSet::new();
        roots.retain(|r| seen.insert(r.clone()));
        if roots.is_empty() {
            roots.push(
                l.iter()
                    .find(|f| base(&f.path).starts_with("mania-") && base(&f.path).ends_with(".png"))
                    .map(|f| dir_of(&f.path).to_string())
                    .ok_or("There is no usable skin or song.")?,
            )
        }
        let mut made = vec![];
        for r in roots {
            let name = r
                .split('/')
                .filter(|x| !x.is_empty())
                .last()
                .unwrap_or(label)
                .to_string();
            say(format!("Sorting {name}"));
            let mine: Vec<(String, &Item)> = l
                .iter()
                .filter(|f| f.path.starts_with(&r))
                .map(|f| (skin::norm(&f.path[r.len()..]), f))
                .collect();
            let ini = mine
                .iter()
                .find(|f| f.0 == "skin.ini")
                .and_then(|f| f.1.bytes().ok())
                .map_or(String::new(), |b| text(&b));
            let kind = if mine.iter().any(|f| f.0 == "noteskin.lua") {
                "sm"
            } else if Regex::new(r"(?im)^\s*\[(4k|7k|menuborder)\]").unwrap().is_match(&ini) {
                "quaver"
            } else {
                ""
            };
            let named = skin::named_files(&ini);
            let pic = |p: &str| matches!(ext(p).as_str(), "png" | "jpg" | "jpeg");
            let q = Regex::new(r"^[4-7]k/(hitobjects|receptors|lighting|stage)/.*\.png$|^judgements/.*\.png$|^numbers/(combo|score)-.*\.png$|^sfx/sound-(hit|combobreak)\.\w+$").unwrap();
            let other = Regex::new(r"^(cursor|slider|spinner|followpoint|hitcircle|approachcircle|reversearrow|fruit|taiko|pippidon|selection-|mode-|menu|button-|ranking-|pause-|play-|section-|count\d|go[.@]|ready|star|songselect|scoreentry|inputoverlay|hit(0|50|100|300)|lighting[.@]|particle|options|target|welcome|multi-|masking|comboburst|fail-|arrow-|scorebar|default-|key-|match-)").unwrap();
            let snd = Regex::new(r"^((normal|soft|drum)-hitnormal|combobreak)\.(wav|ogg|mp3)$").unwrap();
            let title = if kind == "quaver" {
                skin::quaver_name(&ini).unwrap_or(name)
            } else {
                name
            };
            let id = format!("skin:{title}");
            let d = self.skin_dir(&id);
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).map_err(|e| e.to_string())?;
            let (mut files, mut texts, mut dims) = (vec![], serde_json::Map::new(), serde_json::Map::new());
            for (p, f) in &mine {
                if kind == "sm" && (p.ends_with(".lua") || p.ends_with(".redir") || p == "metrics.ini") {
                    texts.insert(p.clone(), text(&f.bytes().unwrap_or_default()).into());
                }
                let ok = match kind {
                    "sm" => pic(p),
                    "quaver" => q.is_match(p),
                    _ => {
                        if pic(p) {
                            !other.is_match(p) || named.iter().any(|n| p.starts_with(n.as_str()))
                        } else {
                            snd.is_match(p)
                        }
                    }
                };
                if !ok || f.size() == 0 {
                    continue;
                }
                let b = f.bytes().map_err(|e| e.to_string())?;
                if !kind.is_empty() && pic(p) {
                    let s = image::ImageReader::new(std::io::Cursor::new(&b))
                        .with_guessed_format()
                        .ok()
                        .and_then(|r| r.into_dimensions().ok())
                        .unwrap_or((64, 64));
                    dims.insert(p.clone(), json!([s.0, s.1]));
                }
                let n = format!("{:04}", files.len());
                fs::write(d.join(&n), &b).map_err(|e| e.to_string())?;
                files.push(json!([p, n]))
            }
            fs::write(
                d.join("skin.json"),
                json!({
                    "v": 2,
                    "meta": {
                        "id": id,
                        "name": title,
                        "kind": kind,
                        "ini": ini,
                        "texts": texts,
                        "dims": dims,
                        "total": mine.len(),
                    },
                    "files": files,
                })
                .to_string(),
            )
            .map_err(|e| e.to_string())?;
            made.push(title)
        }
        Ok(made)
    }
}
