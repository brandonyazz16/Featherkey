//! Skins from osu!, Quaver and Etterna. All three end up as the same named parts, so drawing doesn't care where a
//! skin came from.
use crate::store::{Group, Look};
use regex_lite::Regex;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, OnceLock},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Osu,
    Quaver,
    Sm,
}

/// A picture, or a piece of a sheet of pictures: which piece, rows, columns, turn, and its size in the skin's own
/// units.
#[derive(Clone, PartialEq, Debug)]
pub struct Spec {
    pub file: String,
    pub piece: u32,
    pub rows: u32,
    pub cols: u32,
    pub turn: f64,
    pub w: f64,
    pub h: f64,
}

impl Spec {
    fn whole(f: &str) -> Spec {
        Spec {
            file: f.into(),
            piece: 0,
            rows: 0,
            cols: 0,
            turn: 0.,
            w: 0.,
            h: 0.,
        }
    }

    pub fn parse(s: &str) -> Spec {
        let p: Vec<&str> = s.split('\t').collect();
        let n = |i: usize| p.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.);
        Spec {
            file: p[0].into(),
            piece: n(1) as u32,
            rows: n(2) as u32,
            cols: n(3) as u32,
            turn: n(4),
            w: n(5),
            h: n(6),
        }
    }

    /// The way it is saved.
    pub fn text(&self) -> String {
        if self.rows == 0 {
            self.file.clone()
        } else {
            self.key()
        }
    }

    pub fn key(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.file, self.piece, self.rows, self.cols, self.turn, self.w, self.h
        )
    }
}

/// What a skin has for one job. Missing: it says nothing, so ours is used. Empty: it wants nothing there.
#[derive(Clone, PartialEq, Debug)]
pub enum Slot<T> {
    Missing,
    Empty,
    Has(Vec<T>),
}

impl<T> Slot<T> {
    pub fn has(&self) -> Option<&[T]> {
        if let Slot::Has(l) = self {
            Some(l)
        } else {
            None
        }
    }

    fn none(&self) -> bool {
        !matches!(self, Slot::Has(_))
    }
}

impl<T> From<Option<Vec<T>>> for Slot<T> {
    fn from(o: Option<Vec<T>>) -> Self {
        o.map_or(Slot::Missing, Slot::Has)
    }
}

pub type Slots = BTreeMap<String, Slot<Spec>>;
type Ini = HashMap<String, HashMap<String, String>>;

fn re(s: &'static str) -> &'static Regex {
    static ALL: OnceLock<parking_lot::Mutex<HashMap<&'static str, &'static Regex>>> = OnceLock::new();
    let mut m = ALL.get_or_init(Default::default).lock();
    *m.entry(s)
        .or_insert_with(|| Box::leak(Box::new(Regex::new(s).unwrap())))
}

/// The number a text starts with, if it starts with one.
pub fn num(s: &str) -> Option<f64> {
    re(r"^\s*([-+]?(?:\d+\.?\d*|\.\d+))")
        .captures(s)
        .and_then(|c| c[1].parse().ok())
}

pub fn norm(p: &str) -> String {
    let p = p.replace('\\', "/");
    let p = re("/+").replace_all(p.trim_start_matches(['.', '/']), "/").to_string();
    p.trim().to_lowercase()
}

fn lines(s: &str) -> impl Iterator<Item = &str> {
    s.trim_start_matches('\u{feff}')
        .split('\n')
        .map(|l| l.trim_end_matches('\r'))
}

/// skin.ini. The [Mania] part repeats once per key count, and junk lines are common.
#[derive(Default, Debug)]
pub struct OsuIni {
    general: HashMap<String, String>,
    fonts: HashMap<String, String>,
    mania: BTreeMap<u32, HashMap<String, String>>,
}

fn read_ini(s: &str) -> OsuIni {
    let mut all: Vec<(String, HashMap<String, String>)> = vec![("general".into(), HashMap::new())];
    let mut at = 0;
    for l in lines(s) {
        let l = l.trim();
        if l.starts_with("//") {
            continue;
        }
        if let Some(m) = re(r"^\[(\w+)\]").captures(l) {
            let n = m[1].to_lowercase();
            let n = if n.contains("mania") { "mania".to_string() } else { n };
            at = match all.iter().position(|x| x.0 == n && n != "mania") {
                Some(i) => i,
                None => {
                    all.push((n, HashMap::new()));
                    all.len() - 1
                }
            };
            continue;
        }
        let Some(i) = l.find(':').filter(|i| *i > 0) else {
            continue;
        };
        let v = re(r"\s//.*").replace(&l[i + 1..], "").trim().to_string();
        all[at].1.insert(l[..i].trim().to_lowercase(), v);
    }
    let mut o = OsuIni::default();
    for (n, m) in all {
        match n.as_str() {
            "general" => o.general = m,
            "fonts" => o.fonts = m,
            "mania" => {
                if let Some(k) = m.get("keys").and_then(|k| k.trim().parse::<f64>().ok()) {
                    o.mania.entry(k as u32).or_insert(m);
                }
            }
            _ => {}
        }
    }
    o
}

fn read_q(s: &str) -> Ini {
    let mut o = Ini::new();
    let mut cur = String::new();
    for l in lines(s) {
        let l = l.trim();
        if l.is_empty() || l.starts_with([';', '#']) {
            continue;
        }
        if let Some(m) = re(r"^\[(.+?)\]").captures(l) {
            cur = m[1].to_lowercase();
            o.entry(cur.clone()).or_default();
            continue;
        }
        if let Some(i) = l.find('=').filter(|i| *i > 0) {
            o.entry(cur.clone())
                .or_default()
                .insert(l[..i].trim().to_lowercase(), l[i + 1..].trim().into());
        }
    }
    o
}

#[derive(Clone, Debug)]
enum Lua {
    Text(String),
    Yes(bool),
    Num(f64),
}

impl Lua {
    fn on(&self) -> bool {
        match self {
            Lua::Text(s) => !s.is_empty(),
            Lua::Yes(b) => *b,
            Lua::Num(n) => *n != 0. && !n.is_nan(),
        }
    }

    fn text(&self) -> Option<String> {
        self.on().then(|| match self {
            Lua::Text(s) => s.clone(),
            Lua::Yes(b) => b.to_string(),
            Lua::Num(n) => n.to_string(),
        })
    }
}

type Table = HashMap<String, Lua>;
#[derive(Default)]
struct Lib {
    names: Vec<(String, Vec<String>)>,
    metrics: Ini,
    button: Table,
    element: Table,
    rot: Table,
    turns: Table,
    blank: Table,
    head: Option<String>,
}

/// Pictures from one sheet, and how many rows it had when it is a single column.
#[derive(Clone)]
struct Sheet {
    pictures: Vec<Spec>,
    rows: u32,
}

pub struct Skin {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub dir: PathBuf,
    ini: OsuIni,
    quaver_ini: Ini,
    texts: Vec<(String, String)>,
    dims: HashMap<String, (f64, f64)>,
    files: Vec<(String, String)>,
    have: HashSet<String>,
    lib: OnceLock<Lib>,
}

const HITS: [&str; 6] = ["300g", "300", "200", "100", "50", "0"];

fn lane_name(k: usize, c: usize) -> char {
    [b"1221".as_slice(), b"12S21", b"121121", b"121S121"][k - 4][c] as char
}

fn pads(k: usize) -> &'static [&'static str] {
    match k {
        4 => &["left", "down", "up", "right"],
        5 => &["left", "down", "center", "up", "right"],
        7 => &["left", "upleft", "down", "center", "up", "upright", "right"],
        _ => &["left", "upleft", "down", "up", "upright", "right"],
    }
}

/// Which lane's pictures to use when a skin was made for another number of keys.
fn borrow(k: usize, n: usize, c: usize) -> usize {
    if n == k {
        c
    } else if n == 4 {
        if c < 2 {
            c
        } else if c + 2 >= k {
            c + 4 - k
        } else {
            1
        }
    } else {
        c.min(n - 1)
    }
}

/// The screen Quaver's skins are measured on. It is drawn bigger, but only the pictures of flashes are in real pixels.
const QUAVER_WIDE: f64 = 1366.;
const QUAVER_LINES: f64 = 1080. * QUAVER_WIDE / 1920.;

const SNAPS: [&str; 8] = ["2nd", "3rd", "4th", "6th", "8th", "12th", "16th", "48th"];
/// Which part of the beat a note sits on, for skins that color notes by it.
pub fn snap_row(b: f64) -> u8 {
    for (i, d) in [1f64, 2., 3., 4., 6., 8., 12., 16.].iter().enumerate() {
        if (b * d - (b * d).round()).abs() < 0.02 * d.sqrt() {
            return i as u8;
        }
    }
    7
}

impl Skin {
    pub fn open(dir: PathBuf) -> Option<Skin> {
        let v: Value = serde_json::from_slice(&std::fs::read(dir.join("skin.json")).ok()?).ok()?;
        let m = &v["meta"];
        let t = |k: &str| m[k].as_str().unwrap_or("").to_string();
        let kind = match m["kind"].as_str() {
            Some("quaver") => Kind::Quaver,
            Some("sm") => Kind::Sm,
            _ => Kind::Osu,
        };
        let ini = t("ini");
        let files: Vec<(String, String)> = v["files"]
            .as_array()?
            .iter()
            .filter_map(|x| Some((x[0].as_str()?.to_string(), x[1].as_str()?.to_string())))
            .collect();
        Some(Skin {
            id: m["id"].as_str()?.into(),
            name: t("name"),
            kind,
            dir,
            ini: if kind == Kind::Osu {
                read_ini(&ini)
            } else {
                OsuIni::default()
            },
            quaver_ini: if kind == Kind::Quaver { read_q(&ini) } else { Ini::new() },
            texts: m["texts"].as_object().map_or(vec![], |o| {
                o.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").into()))
                    .collect()
            }),
            dims: m["dims"].as_object().map_or(HashMap::new(), |o| {
                o.iter()
                    .map(|(k, v)| (k.clone(), (v[0].as_f64().unwrap_or(64.), v[1].as_f64().unwrap_or(64.))))
                    .collect()
            }),
            have: files.iter().map(|x| x.0.clone()).collect(),
            files,
            lib: OnceLock::new(),
        })
    }

    pub fn path(&self, f: &str) -> Option<PathBuf> {
        self.files.iter().find(|x| x.0 == f).map(|x| self.dir.join(&x.1))
    }

    fn dim(&self, f: &str) -> (f64, f64) {
        self.dims.get(f).copied().unwrap_or((64., 64.))
    }

    /// Built with the skin builder, not brought in from a game.
    pub fn made_here(&self) -> bool {
        self.ini
            .general
            .get("author")
            .map_or(false, |x| x == "Made in Featherkey")
    }

    pub fn slots(&self, k: usize) -> Slots {
        match self.kind {
            Kind::Osu => self.osu_slots(k),
            Kind::Quaver => self.q_slots(k),
            Kind::Sm => self.sm_slots(k),
        }
    }

    // ---- osu!
    fn mode(&self, k: usize) -> HashMap<String, String> {
        let m = &self.ini.mania;
        m.get(&(k as u32))
            .or(m.get(&4))
            .or(m.get(&7))
            .or(m.values().next())
            .cloned()
            .unwrap_or_default()
    }

    /// Animated name first, then sharp (@2x), then plain, like osu!.
    fn find(&self, r: Option<&str>) -> Option<Vec<Spec>> {
        let r = norm(r.filter(|x| !x.is_empty())?);
        let r = re(r"\.(png|jpe?g)$").replace(&r, "").to_string();
        let has = |n: String| {
            ["@2x.png", ".png", "@2x.jpg", ".jpg"]
                .iter()
                .map(|x| format!("{n}{x}"))
                .find(|p| self.have.contains(p))
        };
        for dash in ["-", ""] {
            let l: Vec<Spec> = (0..240)
                .map_while(|i| has(format!("{r}{dash}{i}")))
                .map(|p| Spec::whole(&p))
                .collect();
            if !l.is_empty() && (dash == "-" || l.len() > 1) {
                return Some(l);
            }
        }
        has(r).map(|p| vec![Spec::whole(&p)])
    }

    fn osu_slots(&self, k: usize) -> Slots {
        let m = self.mode(k);
        let own = self.ini.mania.contains_key(&(k as u32));
        let n = if own {
            k
        } else {
            m.get("keys").and_then(|x| num(x)).map_or(k, |x| x as usize).max(1)
        };
        let mut o = Slots::new();
        let g = |q: &str| self.find(m.get(q).map(|x| x.as_str()));
        let f = |q: String| self.find(Some(&q));
        for c in 0..k {
            let i = if own { c } else { borrow(k, n, c) };
            let (q, kq) = (
                format!("mania-note{}", lane_name(k, c)),
                format!("mania-key{}", lane_name(k, c)),
            );
            let note = g(&format!("noteimage{i}")).or_else(|| f(q.clone()));
            let head = g(&format!("noteimage{i}h"))
                .or_else(|| f(format!("{q}h")))
                .or(note.clone());
            let tail = g(&format!("noteimage{i}t"))
                .or_else(|| f(format!("{q}t")))
                .or(head.clone());
            let body = g(&format!("noteimage{i}l")).or_else(|| f(format!("{q}l")));
            let key = g(&format!("keyimage{i}")).or_else(|| f(kq.clone()));
            let keyd = g(&format!("keyimage{i}d"))
                .or_else(|| f(format!("{kq}d")))
                .or(key.clone());
            for (s, v) in [
                ("note", note),
                ("head", head),
                ("tail", tail),
                ("body", body),
                ("key", key),
                ("keyd", keyd),
            ] {
                o.insert(format!("{s}{c}"), v.into());
            }
        }
        for s in ["left", "right", "bottom", "hint", "light"] {
            o.insert(
                s.into(),
                g(&format!("stage{s}")).or_else(|| f(format!("mania-stage-{s}"))).into(),
            );
        }
        for (s, q) in [("flashn", "lightingn"), ("flashl", "lightingl")] {
            o.insert(s.into(), g(q).or_else(|| f(q.into())).into());
        }
        for h in HITS {
            o.insert(
                format!("hit{h}"),
                g(&format!("hit{h}")).or_else(|| f(format!("mania-hit{h}"))).into(),
            );
        }
        let font = |q: &str| {
            self.ini
                .fonts
                .get(q)
                .filter(|x| !x.is_empty())
                .cloned()
                .unwrap_or("score".into())
        };
        let (cp, sp) = (font("comboprefix"), font("scoreprefix"));
        for i in 0..10 {
            o.insert(format!("combo{i}"), f(format!("{cp}-{i}")).into());
            o.insert(format!("score{i}"), f(format!("{sp}-{i}")).into());
        }
        o.insert("score.".into(), f(format!("{sp}-dot")).into());
        o.insert("score%".into(), f(format!("{sp}-percent")).into());
        let snd = |l: &[&str]| {
            l.iter()
                .flat_map(|x| [".ogg", ".wav", ".mp3"].map(|e| format!("{x}{e}")))
                .find(|x| self.have.contains(x))
                .map(|p| vec![Spec::whole(&p)])
        };
        o.insert(
            "sndhit".into(),
            snd(&["normal-hitnormal", "soft-hitnormal", "drum-hitnormal"]).into(),
        );
        o.insert("sndbreak".into(), snd(&["combobreak"]).into());
        o
    }

    // ---- Quaver
    /// The part of a Quaver skin that is for this many keys, or the one that comes closest, and how many it has.
    fn q_mode(&self, k: usize) -> (&'static str, usize) {
        let own = [("4k", 4), ("5k", 5), ("6k", 6), ("7k", 7)][k.clamp(4, 7) - 4];
        let notes = format!("{}/hitobjects/note-hitobject-", own.0);
        if self.quaver_ini.contains_key(own.0) && self.have.iter().any(|f| f.starts_with(&notes)) {
            return own;
        }
        let (four, seven) = (self.quaver_ini.contains_key("4k"), self.quaver_ini.contains_key("7k"));
        if seven && (k > 6 || !four) {
            ("7k", 7)
        } else {
            ("4k", 4)
        }
    }

    fn q_get(&self, k: usize, key: &str) -> Option<&String> {
        self.quaver_ini.get(self.q_mode(k).0)?.get(&key.to_lowercase())
    }

    fn q_num(&self, k: usize, key: &str, d: f64) -> f64 {
        self.q_get(k, key).and_then(|x| num(x)).unwrap_or(d)
    }

    fn q_on(&self, k: usize, key: &str, d: bool) -> bool {
        self.q_get(k, key)
            .map_or(d, |v| v.to_lowercase().contains("true") || v.contains('1'))
    }

    /// "name.png", or "name@4x2.png" cut into 4 rows of 2.
    fn q_sheet(&self, path: String) -> Option<Vec<Spec>> {
        let direct = format!("{path}.png");
        if self.have.contains(&direct) {
            return Some(vec![Spec::whole(&direct)]);
        }
        for (f, _) in &self.files {
            let Some(rest) = f.strip_prefix(&path) else { continue };
            if let Some(m) = re(r"^@(\d+)x(\d+)\.png$").captures(rest) {
                let (r, c): (u32, u32) = (m[1].parse().ok()?, m[2].parse().ok()?);
                let (w, h) = self.dim(f);
                return Some(
                    (0..r * c)
                        .map(|i| Spec {
                            file: f.clone(),
                            piece: i,
                            rows: r,
                            cols: c,
                            turn: 0.,
                            w: w / c as f64,
                            h: h / r as f64,
                        })
                        .collect(),
                );
            }
        }
        None
    }

    fn q_slots(&self, k: usize) -> Slots {
        let (m, n) = self.q_mode(k);
        let mut o = Slots::new();
        let at = |d: &str, n: String| self.q_sheet(format!("{m}/{d}/{n}"));
        let (snaps, sheet) = (
            self.q_on(k, "ColorObjectsBySnapDistance", false),
            self.q_on(k, "UseHitObjectSheet", false),
        );
        for c in 0..k {
            let l = borrow(k, n, c) + 1;
            for (part, name, sh) in [
                ("note", "note-hitobject", "note-hitobject-sheet"),
                ("head", "note-holdhitobject", "note-holdobject-sheet"),
            ] {
                let s = if sheet {
                    at("hitobjects", format!("{sh}-{l}")).or_else(|| at("hitobjects", sh.into()))
                } else {
                    None
                };
                if let Some(s) = s {
                    for (i, p) in s.into_iter().enumerate() {
                        o.insert(
                            if i > 0 {
                                format!("{part}{c}:{i}")
                            } else {
                                format!("{part}{c}")
                            },
                            Slot::Has(vec![p]),
                        );
                    }
                } else {
                    o.insert(format!("{part}{c}"), at("hitobjects", format!("{name}-{l}")).into());
                    if snaps {
                        for (i, x) in SNAPS.iter().enumerate() {
                            if let Some(p) = at("hitobjects", format!("{name}-{l}-{x}")) {
                                o.insert(format!("{part}{c}:{}", i + 1), Slot::Has(p));
                            }
                        }
                    }
                }
            }
            if o[&format!("head{c}")].none() {
                let n = o[&format!("note{c}")].clone();
                o.insert(format!("head{c}"), n);
            }
            o.insert(
                format!("body{c}"),
                at("hitobjects", format!("note-holdbody-{l}")).into(),
            );
            o.insert(
                format!("tail{c}"),
                if self.q_on(k, "DrawLongNoteEnd", true) {
                    at("hitobjects", format!("note-holdend-{l}"))
                } else {
                    None
                }
                .into(),
            );
            let key = at("receptors", format!("receptor-up-{l}"));
            o.insert(
                format!("keyd{c}"),
                at("receptors", format!("receptor-down-{l}")).or(key.clone()).into(),
            );
            o.insert(format!("key{c}"), key.into());
        }
        for (s, v) in [
            ("left", at("stage", "stage-left-border".into())),
            ("right", at("stage", "stage-right-border".into())),
            ("hint", at("stage", "stage-hitposition-overlay".into())),
            ("bottom", None),
            ("light", at("lighting", "column-lighting".into())),
            (
                "flashn",
                if self.q_num(k, "HitLightingScale", 0.) != 0. {
                    at("lighting", "hitlighting".into())
                } else {
                    None
                },
            ),
            (
                "flashl",
                if self.q_num(k, "HoldLightingScale", 0.) != 0. {
                    at("lighting", "holdlighting".into())
                } else {
                    None
                },
            ),
        ] {
            o.insert(s.into(), v.into());
        }
        for (a, b) in HITS.iter().zip(["marv", "perf", "great", "good", "okay", "miss"]) {
            o.insert(format!("hit{a}"), self.q_sheet(format!("judgements/judge-{b}")).into());
        }
        for i in 0..10 {
            for t in ["combo", "score"] {
                o.insert(format!("{t}{i}"), self.q_sheet(format!("numbers/{t}-{i}")).into());
            }
        }
        o.insert("score.".into(), self.q_sheet("numbers/score-decimal".into()).into());
        o.insert("score%".into(), self.q_sheet("numbers/score-percent".into()).into());
        for (s, n) in [("sndhit", "sfx/sound-hit"), ("sndbreak", "sfx/sound-combobreak")] {
            o.insert(
                s.into(),
                self.files
                    .iter()
                    .find(|f| re(r"\.\w+$").replace(&f.0, "") == n)
                    .map(|f| vec![Spec::whole(&f.0)])
                    .into(),
            );
        }
        o
    }

    // ---- Etterna and StepMania. Their skins are small programs, so this reads the parts of them that name pictures.
    fn text(&self, p: &str) -> &str {
        self.texts.iter().find(|x| x.0 == p).map_or("", |x| &x.1)
    }

    fn sm_name(p: &str) -> String {
        let p = p.to_lowercase();
        let p = re(r"\.\w+$").replace(&p, "").to_string();
        let p = re(r"\([^)]*\)").replace_all(&p, " ").to_string();
        let p = re(r"\s+\d+x\d+\s*$").replace(&p, "").to_string();
        let p = re(r"\s*/\s*").replace_all(&p, "/").to_string();
        re(r"\s+").replace_all(&p, " ").trim().to_string()
    }

    /// Hints in the file name: "2x1" is a sheet, "(doubleres)" is half size, "(res 64x64)" is its real size.
    fn sm_spec(&self, f: &str, deg: f64) -> Sheet {
        let base = f.rsplit('/').next().unwrap();
        let (w, h) = self.dim(f);
        let bare = re(r"\([^)]*\)").replace_all(base, " ").to_string();
        let n = |x: &str| x.parse::<f64>().unwrap_or(1.).max(1.);
        let (c, r) = re(r"\s(\d+)x(\d+)\s*\.\w+$")
            .captures(&bare)
            .map_or((1., 1.), |g| (n(&g[1]), n(&g[2])));
        let z = if base.to_lowercase().contains("doubleres") {
            0.5
        } else {
            1.
        };
        let (lw, lh) = re(r"(?i)res (\d+)x(\d+)")
            .captures(base)
            .map_or((w * z, h * z), |g| (n(&g[1]), n(&g[2])));
        let (c, r) = (c as u32, r as u32);
        Sheet {
            pictures: (0..r * c)
                .map(|i| Spec {
                    file: f.into(),
                    piece: i,
                    rows: r,
                    cols: c,
                    turn: deg,
                    w: lw / c as f64,
                    h: lh / r as f64,
                })
                .collect(),
            rows: if c == 1 { r } else { 1 },
        }
    }

    fn bare(s: &str) -> String {
        re(r"(?m)--.*$").replace_all(s, "").to_string()
    }

    fn lib(&self) -> &Lib {
        self.lib.get_or_init(|| {
            let mut names: Vec<(String, Vec<String>)> = vec![];
            for p in self
                .texts
                .iter()
                .map(|x| &x.0)
                .filter(|p| p.ends_with(".lua") || p.ends_with(".redir"))
                .chain(self.files.iter().map(|x| &x.0).filter(|p| !p.starts_with("mine/")))
            {
                let n = Self::sm_name(p);
                match names.iter_mut().find(|x| x.0 == n) {
                    Some(x) => x.1.push(p.clone()),
                    None => names.push((n, vec![p.clone()])),
                }
            }
            let main = Self::bare(self.text("noteskin.lua"));
            let table = |r: &'static str| -> Table {
                let Some(m) = re(r).find(&main) else {
                    return Table::new();
                };
                let rest = &main[m.end()..];
                let body = &rest[..rest.find('}').unwrap_or(rest.len())];
                re(r#"(?:\[\s*["']([^"']+)["']\s*\]|(\w+))\s*=\s*(?:"([^"]*)"|'([^']*)'|([-\w.]+))"#)
                    .captures_iter(body)
                    .map(|x| {
                        (
                            x.get(1).or(x.get(2)).unwrap().as_str().to_lowercase(),
                            match (x.get(3).or(x.get(4)), x.get(5)) {
                                (Some(s), _) => Lua::Text(s.as_str().into()),
                                (_, Some(v)) => match v.as_str() {
                                    "true" => Lua::Yes(true),
                                    "false" | "nil" => Lua::Yes(false),
                                    n => Lua::Num(n.parse().unwrap_or(f64::NAN)),
                                },
                                _ => Lua::Yes(false),
                            },
                        )
                    })
                    .collect()
            };
            let mut blank = table(r"\bBlank\s*=\s*\{");
            blank.extend(table(r"\bHide\s*=\s*\{"));
            Lib {
                names,
                metrics: read_q(self.text("metrics.ini")),
                button: table(r"ButtonRedirs?\s*=\s*\{"),
                element: table(r"ElementRedirs?\s*=\s*\{"),
                rot: table(r"(?:\bRotate|BaseRotation\w*|BaseRotZ)\s*=\s*\{"),
                turns: table(r"PartsToRotate\s*=\s*\{"),
                blank,
                head: re(r#"["']Head["']\s*\)\s*then\s*Element\s*=\s*["']([^"']+)"#)
                    .captures(&main)
                    .map(|m| m[1].to_string()),
            }
        })
    }

    fn sm_find(&self, r: &str) -> Option<&String> {
        let l = self.lib();
        let r = Self::sm_name(r);
        let pre = format!("{r} ");
        let l = &l
            .names
            .iter()
            .find(|x| x.0 == r)
            .or_else(|| {
                l.names
                    .iter()
                    .find(|x| x.0.starts_with(&pre) && !x.0.ends_with(" inactive"))
            })?
            .1;
        l.iter().min_by_key(|p| {
            if p.ends_with(".redir") {
                0
            } else if p.ends_with(".lua") {
                1
            } else {
                2
            }
        })
    }

    /// Every sprite a script makes, with the commands beside it.
    fn sm_blocks(&self, path: &str, button: &str) -> Vec<(String, String)> {
        let l = self.lib();
        let mut t = Self::bare(self.text(path));
        let mut local: HashMap<String, String> = HashMap::new();
        for m in re(r#"local\s+(\w+)\s*=\s*["']([^"'\n]*)["']"#).captures_iter(&t) {
            local.insert(m[1].into(), m[2].into());
        }
        let metric = |a: &str, b: &str| {
            l.metrics
                .get(&a.to_lowercase())
                .and_then(|x| x.get(&b.to_lowercase()))
                .cloned()
                .unwrap_or_default()
        };
        for m in re(r#"GetMetric\s*\(\s*["']([^"']+)["']\s*,\s*["']([^"']+)["']\s*\)*\s*==\s*["']([^"']*)["']\s*then\s*(\w+)\s*=\s*["']([^"']*)["']\s*else\s*(\w+)\s*=\s*["']([^"']*)["']"#).captures_iter(&t) { if metric(&m[1], &m[2]).to_lowercase() == m[3].to_lowercase() { local.insert(m[4].into(), m[5].into()); } else { local.insert(m[6].into(), m[7].into()); } }
        let bt: Vec<(usize, String)> = re(r#"Var\s*\(?\s*["']Button["']\s*\)?\s*==\s*["'](\w+)["']"#)
            .captures_iter(&t)
            .map(|m| (m.get(0).unwrap().start(), m[1].to_lowercase()))
            .collect();
        if let Some(i) = bt.iter().position(|x| x.1 == button) {
            t = t[bt[i].0..bt.get(i + 1).map_or(t.len(), |x| x.0)].to_string()
        }
        let val = |e: &str| -> String {
            e.split("..")
                .map(|x| {
                    let x = re(r"^tostring\s*\(\s*(\w+)\s*\)?$").replace(x.trim(), "$1").to_string();
                    if let Some(q) = re(r#"^["']([^"']*)["']$"#).captures(&x) {
                        return q[1].to_string();
                    }
                    if let Some(p) = re(r#"GetMetric\s*\(\s*["']([^"']+)["']\s*,\s*["']([^"']+)["']"#).captures(&x) {
                        return metric(&p[1], &p[2]);
                    }
                    local.get(&x).cloned().unwrap_or_default()
                })
                .collect()
        };
        let cuts: Vec<usize> = re(r"Def\.Sprite|LoadActor\s*\(")
            .find_iter(&t)
            .map(|m| m.start())
            .filter(|i| *i > 0)
            .collect();
        cuts.iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let b = &t[*a..cuts.get(i + 1).copied().unwrap_or(t.len())];
                let g = re(r"GetPath\s*\(\s*([^,]*?)\s*,\s*((?:[^()]|\([^()]*\))*?)\s*\)").captures(b);
                let x = re(r"Texture\s*=\s*([^;,\n]+)").captures(b);
                let r = match (&g, &x) {
                    (Some(g), x) if x.as_ref().map_or(true, |x| x[1].contains("GetPath")) => [val(&g[1]), val(&g[2])]
                        .into_iter()
                        .filter(|x| !x.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                        .replacen("/ ", "/", 1),
                    (_, Some(x)) => val(x[1].strip_suffix(')').unwrap_or(&x[1])),
                    _ => re(r"^LoadActor\s*\(\s*([^)]*)\)")
                        .captures(b)
                        .map_or(String::new(), |a| val(&a[1])),
                };
                (!r.is_empty()).then(|| (r, b.to_string()))
            })
            .collect()
    }

    fn sm_get(&self, r: &str, button: &str, deg: f64, deep: u32) -> Option<Sheet> {
        if deep >= 6 {
            return None;
        }
        let p = self.sm_find(r)?;
        if p.ends_with(".redir") {
            return self.sm_get(self.text(p).trim(), button, deg, deep + 1);
        }
        if !p.ends_with(".lua") {
            return Some(self.sm_spec(p, deg));
        }
        self.sm_blocks(p, button)
            .iter()
            .find_map(|(r, t)| self.sm_get(r, button, deg, deep + 1).map(|s| zoomed(s, t)))
    }

    /// The buttons of an Etterna skin. Its 7 keys have names of their own, if the skin is made for them.
    fn sm_lanes(&self, k: usize) -> &'static [&'static str] {
        if k == 7 && self.have.iter().any(|f| f.starts_with("key1 ")) {
            &["key1", "key2", "key3", "key4", "key5", "key6", "key7"]
        } else {
            pads(k)
        }
    }

    fn sm_slots(&self, k: usize) -> Slots {
        let l = self.lib();
        let mut o = Slots::new();
        let dirs = |b: &'static str| {
            let mut v = vec![b];
            for d in ["down", "up", "left"] {
                if d != b {
                    v.push(d)
                }
            }
            v
        };
        let button = |d: &str| l.button.get(d).and_then(|x| x.text()).unwrap_or(d.into());
        let turn = |e: &str, d: &str| {
            if matches!(l.turns.get(e), Some(Lua::Yes(true))) {
                if let Some(Lua::Num(n)) = l.rot.get(d) {
                    if n.is_nan() {
                        0.
                    } else {
                        *n
                    }
                } else {
                    0.
                }
            } else {
                0.
            }
        };
        let part = |dir: &'static str, el: &str, inline: &str| -> Slot<Spec> {
            self.sm_part(dir, el, inline, &dirs(dir), &button, &turn)
                .map_or(Slot::Missing, |s| {
                    if s.pictures.is_empty() {
                        Slot::Empty
                    } else {
                        Slot::Has(s.pictures)
                    }
                })
        };
        for (c, &dir) in self.sm_lanes(k).iter().enumerate() {
            for (p, el, inline) in [("note", "Tap Note", "notes"), ("head", "Hold Head Active", "holdhead")] {
                match self.sm_part(dir, el, inline, &dirs(dir), &button, &turn) {
                    Some(s) if s.rows >= 4 => {
                        for (i, x) in s.pictures.into_iter().enumerate() {
                            o.insert(
                                if i > 0 {
                                    format!("{p}{c}:{i}")
                                } else {
                                    format!("{p}{c}")
                                },
                                Slot::Has(vec![x]),
                            );
                        }
                    }
                    Some(s) if s.pictures.is_empty() => {
                        o.insert(format!("{p}{c}"), Slot::Empty);
                    }
                    Some(s) => {
                        o.insert(format!("{p}{c}"), Slot::Has(vec![s.pictures[0].clone()]));
                    }
                    None => {
                        o.insert(format!("{p}{c}"), Slot::Missing);
                    }
                }
            }
            if o[&format!("head{c}")].none() {
                for i in 0..9 {
                    let q = if i > 0 { format!(":{i}") } else { String::new() };
                    if let Some(n @ Slot::Has(_)) = o.get(&format!("note{c}{q}")).cloned() {
                        o.insert(format!("head{c}{q}"), n);
                    }
                }
            }
            o.insert(format!("body{c}"), part(dir, "Hold Body Active", ""));
            o.insert(format!("tail{c}"), part(dir, "Hold BottomCap Active", ""));
            let deg = turn("receptor", dir);
            let (mut up, mut down): (Option<Sheet>, Option<Sheet>) = (None, None);
            for d in dirs(dir) {
                up = self.sm_get(&format!("receptors/_{d} go receptor"), dir, deg, 0);
                if up.is_some() {
                    down = self.sm_get(&format!("receptors/_{d} press receptor"), dir, deg, 0);
                    break;
                }
                let mut r = format!("{} receptor", button(d));
                let mut f = None;
                for _ in 0..5 {
                    f = self.sm_find(&r);
                    match f {
                        Some(x) if x.ends_with("redir") => r = self.text(x).trim().to_string(),
                        _ => break,
                    }
                }
                let Some(f) = f else { continue };
                if f.ends_with("redir") {
                    continue;
                }
                if !f.ends_with("lua") {
                    up = Some(self.sm_spec(f, deg));
                    break;
                }
                let mut bl: Vec<(String, String, Sheet)> = self
                    .sm_blocks(f, dir)
                    .into_iter()
                    .filter_map(|(r, t)| {
                        let s = zoomed(self.sm_get(&r, dir, deg, 0)?, &t);
                        Some((r, t, s))
                    })
                    .collect();
                let good = |b: &(String, String, Sheet)| {
                    let r = b.0.to_lowercase();
                    r.contains("recept") || r.contains("button") || r.contains("recoverlay")
                };
                if bl.iter().any(good) {
                    bl.retain(good)
                }
                let hid = |b: &(String, String, Sheet)| {
                    re(r"InitCommand(?s:.)*?(?:visible\s*\(\s*false|diffusealpha\s*\(\s*0\s*\))")
                        .is_match(b.1.split("PressCommand").next().unwrap())
                        || b.0.to_lowercase().contains("press")
                };
                up = bl.iter().find(|b| !hid(b)).or(bl.first()).map(|b| b.2.clone());
                down = bl.iter().find(|b| hid(b)).map(|b| b.2.clone());
                if up.is_some() {
                    break;
                }
            }
            o.insert(format!("keyd{c}"), down.or(up.clone()).map(|s| s.pictures).into());
            o.insert(format!("key{c}"), up.map(|s| s.pictures).into());
        }
        let own = self
            .files
            .iter()
            .find(|f| !f.0.starts_with("mine/") && re(r"(?i)(^|[\\/_ ])mine[^/]*\.png$").is_match(&f.0));
        for (c, &dir) in self.sm_lanes(k).iter().enumerate() {
            let mut m = part(dir, "Tap Mine", "");
            if m.none() {
                m = own.map(|f| self.sm_spec(&f.0, 0.).pictures).into()
            }
            o.insert(format!("mine{c}"), m);
        }
        o.insert("flashn".into(), part("down", "Tap Explosion Bright", ""));
        o.insert("flashl".into(), part("down", "Hold Explosion", ""));
        for d in ["left", "right"] {
            o.insert(
                d.into(),
                self.sm_get(&format!("side/_side {d}"), d, 0., 0)
                    .or_else(|| self.sm_get(&format!("stage/{d}"), d, 0., 0))
                    .map(|s| s.pictures)
                    .into(),
            );
        }
        for s in ["bottom", "hint", "light", "sndhit", "sndbreak", "score.", "score%"] {
            o.insert(s.into(), Slot::Missing);
        }
        for h in HITS {
            o.insert(format!("hit{h}"), Slot::Missing);
        }
        for i in 0..10 {
            o.insert(format!("combo{i}"), Slot::Missing);
            o.insert(format!("score{i}"), Slot::Missing);
        }
        o
    }

    /// One part for one direction. No pictures in the answer means the skin hides that part.
    fn sm_part(
        &self,
        dir: &'static str,
        el: &str,
        inline: &str,
        dirs: &[&'static str],
        button: &dyn Fn(&str) -> String,
        turn: &dyn Fn(&str, &str) -> f64,
    ) -> Option<Sheet> {
        let l = self.lib();
        let e = el.to_lowercase();
        if l.blank.get(&e).map_or(false, |x| x.on()) {
            return Some(Sheet {
                pictures: vec![],
                rows: 1,
            });
        }
        let deg = turn(&e, dir);
        let name = if e.contains("head") { l.head.clone() } else { None }
            .or_else(|| l.element.get(&e).and_then(|x| x.text()))
            .unwrap_or(el.into());
        let get = |r: String| self.sm_get(&r, dir, deg, 0);
        for d in dirs {
            if !inline.is_empty() {
                if let Some(r) = get(format!("{inline}/_{d} tap note")) {
                    return Some(r);
                }
            }
            let b = button(d);
            if let Some(r) = get(format!("{b} {name}")).or_else(|| get(format!("holds/{b} {name}"))) {
                return Some(r);
            }
        }
        for d in dirs {
            if let Some(r) = get(format!(
                "_{} {}",
                button(d),
                if name.to_lowercase().contains("head") {
                    "tap note"
                } else {
                    &name
                }
            )) {
                return Some(r);
            }
        }
        get(format!("fallback {name}")) // the usual private names, for skins that lean on a base skin we don't have
    }

    /// Every picture and sound in the skin, sorted by the job it could do. skin.ini decides first, then names,
    /// folders and shapes.
    pub fn sorted(&self, k: usize, slots: &Slots) -> Vec<(Spec, &'static str)> {
        let mut o: Vec<(Spec, &'static str)> = vec![];
        let mut have: HashSet<String> = HashSet::new();
        let mut put = |l: Vec<Spec>, c: &'static str, o: &mut Vec<(Spec, &'static str)>| {
            for s in l {
                if have.insert(s.text()) {
                    o.push((s, c))
                }
            }
        };
        let _ = k;
        if self.kind == Kind::Osu {
            for m in self.ini.mania.values() {
                let mut l: Vec<_> = m.iter().collect();
                l.sort();
                for (q, v) in l {
                    let c = if re(r"^noteimage\d+h?$").is_match(q) {
                        "note"
                    } else if re(r"^noteimage\d+l$").is_match(q) {
                        "body"
                    } else if re(r"^noteimage\d+t$").is_match(q) {
                        "tail"
                    } else if q.starts_with("keyimage") {
                        "key"
                    } else if re(r"^(stage(left|right|bottom|hint|light)|lighting[nl])$").is_match(q) {
                        "stage"
                    } else if re(r"^hit\d+g?$").is_match(q) {
                        "judge"
                    } else {
                        continue;
                    };
                    put(self.find(Some(v)).unwrap_or_default(), c, &mut o)
                }
            }
            for (p, _) in &self.files {
                if re(r"\.(wav|ogg|mp3)$").is_match(p) {
                    put(vec![Spec::whole(p)], "sound", &mut o);
                    continue;
                }
                let f = p.rsplit('/').next().unwrap();
                let n = re(r"(@2x)?\.\w+$").replace(f, "").to_string();
                let is = |r: &'static str| re(r).is_match(&n);
                let path = |r: &'static str| re(r).is_match(p);
                let tall = || {
                    self.path(p)
                        .and_then(|x| image::image_dimensions(x).ok())
                        .map_or(false, |(w, h)| h > w * 6)
                };
                put(
                    vec![Spec::whole(p)],
                    if p.starts_with("mine/") {
                        "mine"
                    } else if is(r"-(\d|x|dot|comma|percent)$") && !is("hit|note|key") {
                        "digits"
                    } else if is("^mania-hit|judg|marv|perfect|great|^miss|^good|^bad") || path(r"judg|/hit/") {
                        "judge"
                    } else if is("stage|light|hint") {
                        "stage"
                    } else if is(r"^mania-note.*l$|body|ln.?b") || tall() {
                        "body"
                    } else if is(r"^mania-note.*t$|tail|cap$|ln.?t|^t$|notet") {
                        "tail"
                    } else if path("recept|key|press|tap") {
                        "key"
                    } else if path("note|arrow|circle|ln") {
                        "note"
                    } else {
                        "other"
                    },
                    &mut o,
                )
            }
        } else {
            for (s, l) in slots {
                let Slot::Has(l) = l else { continue };
                let n = re("^[a-z]+").find(s).map_or("", |m| m.as_str());
                put(
                    vec![l[0].clone()],
                    match n {
                        "note" | "head" => "note",
                        "body" => "body",
                        "tail" => "tail",
                        "key" | "keyd" => "key",
                        "combo" | "score" => "digits",
                        "hit" => "judge",
                        "sndhit" | "sndbreak" => "sound",
                        _ => "stage",
                    },
                    &mut o,
                )
            }
            let got: HashSet<String> = o.iter().map(|x| x.0.file.clone()).collect();
            for (p, _) in &self.files {
                if got.contains(p) {
                    continue;
                }
                let is = |r: &'static str| re(r).is_match(p);
                let c = if p.starts_with("mine/") {
                    "mine"
                } else if is(r"\.(wav|ogg|mp3)$") {
                    "sound"
                } else if is("judge") {
                    "judge"
                } else if is("numbers/") {
                    "digits"
                } else if is("cap|holdend") {
                    "tail"
                } else if is("body") {
                    "body"
                } else if is("explosion|stage|light|side|laser|bomb") && !is("button") {
                    "stage"
                } else if is("recept|recoverlay|button") {
                    "key"
                } else if is("note|hold (head|active)|hitobject") {
                    "note"
                } else {
                    "other"
                };
                let s = if self.kind == Kind::Sm {
                    if c == "mine" {
                        let (w, h) = self.dim(p);
                        Spec {
                            file: p.clone(),
                            piece: 0,
                            rows: 1,
                            cols: 1,
                            turn: 0.,
                            w: 64.,
                            h: 64. * h / w,
                        }
                    } else {
                        self.sm_spec(p, 0.).pictures.swap_remove(0)
                    }
                } else {
                    Spec::whole(p)
                };
                put(vec![s], c, &mut o)
            }
        }
        o.retain(|(s, c)| {
            *c == "mine"
                || s.file.contains("@2x.")
                || !self
                    .have
                    .contains(&re(r"(\.\w+)$").replace(&s.file, "@2x$1").to_string())
        });
        o
    }

    /// Adds a picture of yours to the skin's files.
    pub fn add_picture(&self, f: &std::path::Path) -> Result<Spec, String> {
        let bytes = std::fs::read(f).map_err(|e| e.to_string())?;
        let (w, h) = image::load_from_memory(&bytes)
            .map(|i| (i.width() as f64, i.height() as f64))
            .map_err(|_| "This is not a picture this app can read.".to_string())?;
        let name = format!(
            "mine/{}",
            norm(
                &f.file_name()
                    .map_or("picture.png".into(), |n| n.to_string_lossy().to_string())
            )
            .replace('/', "-")
        );
        let p = self.dir.join("skin.json");
        let mut v: Value = std::fs::read(&p)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or("This skin's files are damaged.")?;
        let l = v["files"].as_array_mut().ok_or("This skin's files are damaged.")?;
        let old = l
            .iter()
            .find(|x| x[0] == name.as_str())
            .and_then(|x| x[1].as_str().map(String::from));
        let id = old.clone().unwrap_or(format!("m{:04}", l.len()));
        std::fs::write(self.dir.join(&id), &bytes).map_err(|e| e.to_string())?;
        if old.is_none() {
            l.push(serde_json::json!([name, id]))
        }
        v["meta"]["dims"][&name] = serde_json::json!([w, h]);
        let t = p.with_extension("new");
        std::fs::write(&t, v.to_string())
            .and_then(|_| std::fs::rename(&t, &p))
            .map_err(|e| e.to_string())?;
        Ok(if self.kind == Kind::Sm {
            Spec {
                file: name,
                piece: 0,
                rows: 1,
                cols: 1,
                turn: 0.,
                w: 64.,
                h: 64. * h / w,
            }
        } else {
            Spec::whole(&name)
        })
    }

    // ---- where things go
    /// The skin's own layout, in our terms.
    pub fn look(&self, k: usize) -> Look {
        let mut u = Look {
            skinned: true,
            ..Look::default()
        };
        u.groups.insert(
            "snd".into(),
            Group {
                off: true,
                ..Group::default()
            },
        );
        match self.kind {
            Kind::Osu => {
                let m = self.mode(k);
                let n = |x: &str, d: f64| m.get(x).and_then(|v| num(v)).unwrap_or(d);
                let (w, sp) = widths(&m);
                u.lane = (w + sp) as f32;
                u.line = ((1. - n("hitposition", 402.) / 480.) * 100.).clamp(0., 60.) as f32;
                u.upscroll = m.get("upsidedown").map_or(false, |x| x == "1");
                let rgb: Vec<f64> = m.get("colour1").map_or(vec![], |c| {
                    c.split(',').map(|x| x.trim().parse().unwrap_or(0.)).collect()
                });
                u.lane_color = [0, 1, 2].map(|i| rgb.get(i).copied().unwrap_or(0.).clamp(0., 255.) as u8);
                u.judge.y = (n("scoreposition", 325.) / 480.) as f32;
                u.combo.y = (n("comboposition", 111.) / 480.) as f32;
                if u.combo.y > 1. || u.combo.y < 0. {
                    u.combo.on = false;
                    u.combo.y = 0.3
                }
                u.error.y = (u.judge.y + 0.07).min(0.9);
            }
            Kind::Sm => {
                u.lane = 64.;
                u.line = 20.
            }
            Kind::Quaver => {
                let q = |x: &str, d: f64| self.q_num(k, x, d);
                let (c, v) = (q("ColumnSize", 95.), QUAVER_LINES);
                let (rw, rh) = self.slots(k)["key0"].has().map_or((1., 1.), |l| self.dim(&l[0].file));
                let hit = v - q("ReceptorPosOffsetY", 0.) - c * rh / rw + q("HitPosOffsetY", 0.);
                u.lane = ((c + q("NotePadding", 0.)) * 480. / v) as f32;
                u.x = (0.5 + q("ColumnAlignment", 0.) / QUAVER_WIDE) as f32;
                u.line = ((1. - hit / v) * 100.).clamp(0., 60.) as f32;
                let y = |a: f64| a.clamp(0.04, 0.95) as f32;
                u.judge.y = y(0.5 + q("JudgementBurstPosY", 105.) / v);
                let cs = q("ComboDisplayScale", 45.);
                u.combo.y = y(0.5 + q("ComboPosY", -40.) / v);
                u.combo.on = cs > 0.;
                let cd = self.dim("numbers/combo-0.png").1;
                if cs != 0. {
                    u.combo.size = (cd * cs / 100. * 1080. / v * 0.65).round().max(16.) as f32
                }
                let a = q("AccuracyDisplayScale", 45.);
                u.score.on = a > 0.;
                u.score.x = (1. + q("AccuracyDisplayPosX", -10.) / QUAVER_WIDE - 0.03).clamp(0.05, 0.95) as f32;
                u.score.y = y((q("AccuracyDisplayPosY", 5.) + 15.) / v);
                u.score.size = (self.dim("numbers/score-0.png").1 * a / 100. * 1080. / v * 0.65)
                    .round()
                    .max(14.) as f32;
                u.error.y = (u.judge.y + 0.07).min(0.9);
            }
        }
        u
    }

    pub fn setup(&self, k: usize) -> Setup {
        let white = vec![[1f32; 3]; k];
        let tint = |s: Option<&String>| -> [f32; 3] {
            let l: Vec<f32> = s
                .map_or("255,255,255", |x| x)
                .split(',')
                .map(|x| num(x).unwrap_or(255.) as f32 / 255.)
                .collect();
            [0, 1, 2].map(|i| l.get(i).copied().unwrap_or(1.).clamp(0., 1.))
        };
        let base = Setup {
            kind: self.kind,
            column: 64.,
            spacing: 0.,
            note_scale_width: 64.,
            hit_line: 480.,
            light_line: 480.,
            keys_under_notes: true,
            body: 1,
            flip: false,
            flash_width: 0.,
            back_alpha: 1.,
            cap: 0.,
            hit_offset: 0.,
            light_offset: 0.,
            light_scale: 1.,
            flash_scale: [0.; 2],
            judge_height: 0.,
            tint: white,
            number_overlap: [0.; 2],
        };
        match self.kind {
            Kind::Sm => {
                let stop = self
                    .lib()
                    .metrics
                    .get("notedisplay")
                    .and_then(|x| x.get("stopdrawingholdbodyoffsetfromtail"))
                    .and_then(|x| num(x));
                Setup {
                    flip: true,
                    cap: stop.map_or(32., |x| -x) as f32,
                    ..base
                }
            }
            Kind::Quaver => {
                let q = |x: &str, d: f64| self.q_num(k, x, d) as f32;
                let f = 480. / QUAVER_LINES as f32;
                let (c, wn) = (q("ColumnSize", 95.), q("WidthForNoteHeightScale", 0.));
                let m = self.quaver_ini.get(self.q_mode(k).0);
                let n = self.q_mode(k).1;
                Setup {
                    column: c * f,
                    spacing: q("NotePadding", 0.) * f,
                    note_scale_width: if wn > 0. { wn } else { c } * f,
                    keys_under_notes: !self.q_on(k, "ReceptorsOverHitObjects", false),
                    body: 0,
                    hit_offset: q("HitPosOffsetY", 0.) * f,
                    light_offset: q("ColumnLightingOffsetY", 0.) * f,
                    light_scale: q("ColumnLightingScale", 1.),
                    flash_scale: [q("HitLightingScale", 0.) / 100., q("HoldLightingScale", 0.) / 100.],
                    judge_height: q("JudgementHitBurstScale", 150.) / QUAVER_LINES as f32,
                    tint: (0..k)
                        .map(|i| tint(m.and_then(|m| m.get(&format!("columncolor{}", borrow(k, n, i) + 1)))))
                        .collect(),
                    ..base
                }
            }
            Kind::Osu => {
                let m = self.mode(k);
                let n = |x: &str| m.get(x).and_then(|v| num(v));
                let (w, sp) = widths(&m);
                let v = self.ini.general.get("version").filter(|x| !x.is_empty());
                let new = v.map_or(true, |v| {
                    v.to_lowercase().contains("latest") || num(v).unwrap_or(0.) >= 2.5
                });
                let font = |q: &str| self.ini.fonts.get(q).and_then(|x| num(x)).unwrap_or(0.) as f32;
                Setup {
                    column: w as f32,
                    spacing: sp as f32,
                    note_scale_width: n("widthfornoteheightscale").filter(|x| *x != 0.).unwrap_or(w) as f32,
                    hit_line: n("hitposition").unwrap_or(402.) as f32,
                    light_line: n("lightposition").filter(|x| *x != 0.).unwrap_or(413.) as f32,
                    keys_under_notes: m.get("keysundernotes").map_or(false, |x| x == "1"),
                    body: if new { n("notebodystyle").unwrap_or(1.) as u8 } else { 0 },
                    flip: new && m.get("noteflipwhenupsidedownt").map_or(true, |x| x != "0"),
                    flash_width: numbers(m.get("lightingnwidth")).first().copied().unwrap_or(0.) as f32,
                    back_alpha: m
                        .get("colour1")
                        .and_then(|c| c.split(',').nth(3))
                        .and_then(num)
                        .map_or(1., |a| (a / 255.).min(1.)) as f32,
                    tint: (0..k)
                        .map(|c| tint(m.get(&format!("colourlight{}", c + 1)).filter(|x| !x.is_empty())))
                        .collect(),
                    number_overlap: [font("combooverlap"), font("scoreoverlap")],
                    ..base
                }
            }
        }
    }
}

fn numbers(s: Option<&String>) -> Vec<f64> {
    s.map_or(vec![], |s| {
        s.split(',')
            .filter_map(|x| x.trim().parse::<f64>().ok())
            .filter(|x| *x >= 0.)
            .collect()
    })
}

fn widths(m: &HashMap<String, String>) -> (f64, f64) {
    let w = numbers(m.get("columnwidth")).into_iter().fold(f64::MAX, f64::min);
    (
        if w == f64::MAX || w < 1. { 30. } else { w },
        numbers(m.get("columnspacing")).first().copied().unwrap_or(0.),
    )
}

fn zoomed(mut s: Sheet, text: &str) -> Sheet {
    let t = text.split("PressCommand").next().unwrap();
    if let Some(m) = re(r":zoomto\s*\(\s*(\d+\.?\d*)\s*,\s*(\d+\.?\d*)").captures(t) {
        let (w, h) = (
            m[1].trim_end_matches('.').parse().unwrap_or(64.),
            m[2].trim_end_matches('.').parse().unwrap_or(64.),
        );
        for x in &mut s.pictures {
            x.w = w;
            x.h = h
        }
        return s;
    }
    if let Some(z) = re(r":zoom\s*\(\s*(\d*\.?\d+)")
        .captures(t)
        .and_then(|m| m[1].parse::<f64>().ok())
    {
        if z != 0. {
            for x in &mut s.pictures {
                x.w *= z;
                x.h *= z
            }
        }
    }
    s
}

/// Every picture a skin.ini mentions, and the names its numbers start with.
pub fn named_files(ini: &str) -> Vec<String> {
    let i = read_ini(ini);
    let r = re(r"image|^stage|^lighting|^hit\d");
    ["comboprefix", "scoreprefix"]
        .iter()
        .filter_map(|k| i.fonts.get(*k))
        .chain(
            i.mania
                .values()
                .flat_map(|m| m.iter().filter(|x| r.is_match(x.0)).map(|x| x.1)),
        )
        .filter(|x| !x.is_empty())
        .map(|x| norm(x))
        .collect()
}

pub fn quaver_name(ini: &str) -> Option<String> {
    read_q(ini)
        .get("general")?
        .get("name")
        .filter(|x| !x.is_empty())
        .cloned()
}

/// How the parts are sized and placed, in the skin's own units.
#[derive(Clone, Debug)]
pub struct Setup {
    pub kind: Kind,
    pub column: f32,
    pub spacing: f32,
    pub note_scale_width: f32,
    pub hit_line: f32,
    pub light_line: f32,
    pub keys_under_notes: bool,
    pub body: u8,
    pub flip: bool,
    pub flash_width: f32,
    pub back_alpha: f32,
    pub cap: f32,
    pub hit_offset: f32,
    pub light_offset: f32,
    pub light_scale: f32,
    pub flash_scale: [f32; 2],
    pub judge_height: f32,
    pub tint: Vec<[f32; 3]>,
    pub number_overlap: [f32; 2],
}

// ---------- pictures
/// One picture ready to draw. `bounds` is the part that has anything in it, `rows` the rows you can actually see,
/// both from 0 to 1.
#[derive(Clone, Debug)]
pub struct Pic {
    pub texture: u32,
    pub width: f32,
    pub height: f32,
    pub blank: bool,
    pub bounds: [f32; 4],
    pub rows: [f32; 2],
    pub clear: bool,
    /// You can see through its middle.
    pub glass: bool,
}

/// A picture still in memory, with smaller copies of itself for when it is drawn small. Colors are already
/// multiplied by how solid they are.
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub levels: Vec<Vec<u8>>,
}

impl Image {
    pub fn with_copies(d: Vec<u8>, w: usize, h: usize) -> Image {
        let mut levels = vec![d];
        let (mut a, mut b) = (w, h);
        while a > 1 || b > 1 {
            let (l, x, y) = halve(levels.last().unwrap(), a, b);
            levels.push(l);
            a = x;
            b = y
        }
        Image {
            width: w as u32,
            height: h as u32,
            levels,
        }
    }
}

/// Which of our four mine shapes a skin's notes look like: 1 circle, 2 arrow, 3 diamond, 4 bar.
fn shape_of(p: &Pic, i: &Image) -> u8 {
    let b = p.bounds;
    let (w, h) = ((b[2] - b[0]) * p.width, (b[3] - b[1]) * p.height);
    if h <= 0. {
        return 1;
    }
    if w / h > 1.7 {
        return 4;
    }
    let n = 48;
    let (mut round, mut dia, mut full) = (0, 0, 0);
    let (iw, ih) = (i.width as f32, i.height as f32);
    for y in 0..n {
        for x in 0..n {
            let (a, e) = ((x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32);
            let (px, py) = (
                ((b[0] + (b[2] - b[0]) * a) * iw) as usize,
                ((b[1] + (b[3] - b[1]) * e) * ih) as usize,
            );
            let v = i.levels[0]
                [(py.min(i.height as usize - 1) * i.width as usize + px.min(i.width as usize - 1)) * 4 + 3]
                > 60;
            let (a, e) = (a * 2. - 1., e * 2. - 1.);
            round += (v == (a * a + e * e <= 1.)) as i32;
            dia += (v == (a.abs() + e.abs() <= 1.)) as i32;
            full += v as i32
        }
    }
    let t = (n * n) as f32;
    let q = |v: i32| v as f32 / t;
    if q(round) > 0.93 {
        1
    } else if q(dia) > 0.93 {
        3
    } else if q(full) > 0.95 {
        4
    } else if q(round) > 0.87 {
        1
    } else {
        2
    }
}

pub type Part = Slot<Pic>;
/// Everything needed to draw one key count.
pub struct Ready {
    pub setup: Setup,
    pub key_count: usize,
    pub snaps: bool,
    pub note: Vec<Vec<Part>>,
    pub head: Vec<Vec<Part>>,
    pub body: Vec<Part>,
    pub tail: Vec<Part>,
    pub receptors: Vec<Part>,
    pub receptors_down: Vec<Part>,
    pub mine: Vec<Part>,
    pub left: Part,
    pub right: Part,
    pub hint: Part,
    pub light: Part,
    pub bottom: Part,
    pub flash_note: Part,
    pub flash_hold: Part,
    pub hit: Vec<Part>,
    pub combo: Vec<Part>,
    pub score: Vec<Part>,
    pub sounds: [Option<Arc<crate::audio::Pcm>>; 2],
    pub images: Vec<Image>,
    pub first: u32,
    pub note_h: f32,
    pub shape: u8,
}

impl Ready {
    /// Points every picture at its place on the graphics card.
    pub fn settle(&mut self, first: u32) {
        self.first = first;
        let one = [
            &mut self.left,
            &mut self.right,
            &mut self.hint,
            &mut self.light,
            &mut self.bottom,
            &mut self.flash_note,
            &mut self.flash_hold,
        ];
        for p in one
            .into_iter()
            .chain(self.note.iter_mut().flatten())
            .chain(self.head.iter_mut().flatten())
            .chain(
                [
                    &mut self.body,
                    &mut self.tail,
                    &mut self.receptors,
                    &mut self.receptors_down,
                    &mut self.mine,
                    &mut self.hit,
                    &mut self.combo,
                    &mut self.score,
                ]
                .into_iter()
                .flatten(),
            )
        {
            if let Slot::Has(l) = p {
                for i in l {
                    i.texture += first
                }
            }
        }
    }
}

fn halve(s: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    let (a, b) = ((w / 2).max(1), (h / 2).max(1));
    let mut o = vec![0u8; a * b * 4];
    for y in 0..b {
        let (y0, y1) = ((y * 2).min(h - 1), (y * 2 + 1).min(h - 1));
        for x in 0..a {
            let (x0, x1) = ((x * 2).min(w - 1), (x * 2 + 1).min(w - 1));
            for c in 0..4 {
                let q = |x: usize, y: usize| s[(y * w + x) * 4 + c] as u32;
                o[(y * a + x) * 4 + c] = ((q(x0, y0) + q(x1, y0) + q(x0, y1) + q(x1, y1) + 2) / 4) as u8
            }
        }
    }
    (o, a, b)
}

/// One picture as it is meant to look, cut out of its sheet and turned, with the size it is drawn at.
pub fn cut_out(skin: &Skin, s: &Spec) -> Option<(image::RgbaImage, f32, f32)> {
    let bytes = std::fs::read(skin.path(&s.file)?).ok()?;
    let mut img = image::load_from_memory(&bytes).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    let mut size = (w as f32, h as f32);
    if w * h <= 4 {
        return Some((img, size.0, size.1));
    }
    if s.rows > 0 {
        let (cw, ch) = (w as f64 / s.cols as f64, h as f64 / s.rows as f64);
        let (x, y) = (
            ((s.piece % s.cols) as f64 * cw).round() as u32,
            ((s.piece / s.cols) as f64 * ch).round() as u32,
        );
        let (cw, ch) = (
            (cw.round() as u32).max(1).min(w - x.min(w - 1)),
            (ch.round() as u32).max(1).min(h - y.min(h - 1)),
        );
        img = image::imageops::crop_imm(&img, x.min(w - 1), y.min(h - 1), cw, ch).to_image();
        let q = (s.turn / 90.).round().rem_euclid(4.) as u32;
        size = (s.w as f32, s.h as f32);
        if s.turn.rem_euclid(90.) == 0. {
            img = match q {
                1 => image::imageops::rotate90(&img),
                2 => image::imageops::rotate180(&img),
                3 => image::imageops::rotate270(&img),
                _ => img,
            };
            if q % 2 == 1 {
                std::mem::swap(&mut size.0, &mut size.1)
            }
        } else {
            img = turn(&img, s.turn)
        }
    } else {
        let hd = if s.file.contains("@2x.") { 2. } else { 1. };
        if h > 8000 {
            img = image::imageops::crop_imm(&img, 0, 0, w, 8000).to_image()
        }
        size = (w as f32 / hd, img.height() as f32 / hd)
    }
    Some((img, size.0, size.1))
}

fn picture(skin: &Skin, s: &Spec) -> Option<(Pic, Option<Image>)> {
    let (mut img, pw, ph) = cut_out(skin, s)?;
    let mut pic = Pic {
        texture: 0,
        width: pw,
        height: ph,
        blank: true,
        bounds: [0.; 4],
        rows: [0.; 2],
        clear: true,
        glass: false,
    };
    if img.width() * img.height() <= 4
        && (s.rows == 0
            || skin
                .path(&s.file)
                .and_then(|f| image::image_dimensions(f).ok())
                .map_or(true, |(w, h)| w * h <= 4))
    {
        return Some((pic, None));
    }
    if img.width() > 8192 {
        let h = img.height();
        img = image::imageops::resize(&img, 8192, h, image::imageops::FilterType::Triangle)
    }
    let (w, h) = (img.width() as usize, img.height() as usize);
    let d = img.as_mut();
    let mut b = [w, h, 0, 0];
    for y in 0..h {
        for x in 0..w {
            if d[(y * w + x) * 4 + 3] > 0 {
                b[0] = b[0].min(x);
                b[1] = b[1].min(y);
                b[2] = b[2].max(x + 1);
                b[3] = b[3].max(y + 1)
            }
        }
    }
    pic.blank = false;
    if b[2] > 0 {
        pic.bounds = [
            b[0] as f32 / w as f32,
            b[1] as f32 / h as f32,
            b[2] as f32 / w as f32,
            b[3] as f32 / h as f32,
        ]
    }
    pic.glass = d[(h / 2 * w + w / 2) * 4 + 3] < 250;
    let near = (h.min(2000), 24usize);
    let on = |y: usize| {
        (0..near.1).any(|i| {
            let (a, b) = (i * w / near.1, ((i + 1) * w / near.1).max(i * w / near.1 + 1).min(w));
            let a = a.min(b - 1);
            (a..b).map(|x| d[(y * w + x) * 4 + 3] as usize).sum::<usize>() > 40 * (b - a)
        })
    };
    if let Some(t) = (0..near.0).find(|y| on(*y)) {
        let e = (t..near.0).rev().find(|y| on(*y)).unwrap();
        pic.rows = [
            t as f32 / h as f32,
            if near.0 < h { 1. } else { (e + 1) as f32 / h as f32 },
        ]
    }
    pic.clear = re(r"-(\d|dot|decimal|percent)(@2x)?\.\w+$").is_match(&s.file) && !d.chunks_exact(4).any(|p| p[3] > 8);
    for p in d.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in 0..3 {
            p[c] = ((p[c] as u32 * a + 127) / 255) as u8
        }
    }
    let mut levels = vec![img.into_raw()];
    let (mut a, mut b) = (w, h);
    while a > 1 || b > 1 {
        let (l, x, y) = halve(levels.last().unwrap(), a, b);
        levels.push(l);
        a = x;
        b = y
    }
    Some((
        pic,
        Some(Image {
            width: w as u32,
            height: h as u32,
            levels,
        }),
    ))
}

/// For the few skins that turn a picture by something other than a quarter.
fn turn(i: &image::RgbaImage, deg: f64) -> image::RgbaImage {
    let (w, h) = i.dimensions();
    let (s, c) = (-deg.to_radians()).sin_cos();
    let (cx, cy) = (w as f64 / 2., h as f64 / 2.);
    image::RgbaImage::from_fn(w, h, |x, y| {
        let (a, b) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
        let (u, v) = (a * c - b * s + cx - 0.5, a * s + b * c + cy - 0.5);
        let mut o = [0f64; 4];
        for (dx, dy) in [(0., 0.), (1., 0.), (0., 1.), (1., 1.)] {
            let (px, py) = (u.floor() + dx, v.floor() + dy);
            if px < 0. || py < 0. || px >= w as f64 || py >= h as f64 {
                continue;
            }
            let f = (1. - (u - px).abs()) * (1. - (v - py).abs());
            let p = i.get_pixel(px as u32, py as u32);
            let al = p[3] as f64 * f;
            for k in 0..3 {
                o[k] += p[k] as f64 * al
            }
            o[3] += al
        }
        if o[3] > 0. {
            for k in 0..3 {
                o[k] /= o[3]
            }
        }
        image::Rgba(o.map(|x| x.round().clamp(0., 255.) as u8))
    })
}

/// A small copy for the picker, with its size.
pub fn thumb(skin: &Skin, s: &Spec) -> Option<(Image, [f32; 6])> {
    let (p, i) = picture(skin, s)?;
    let mut i = i?;
    if p.bounds[2] <= 0. {
        return None;
    }
    let b = p.bounds;
    let (w, h) = (i.width as f32 * (b[2] - b[0]), i.height as f32 * (b[3] - b[1]));
    while i.levels.len() > 1 && i.width > 200 {
        i.levels.remove(0);
        i.width = (i.width / 2).max(1);
        i.height = (i.height / 2).max(1)
    }
    Some((i, [w, h, b[0], b[1], b[2], b[3]]))
}

/// What fills every job, with your own swaps on top.
pub fn dressed(skin: &Skin, k: usize, look: &Look) -> Slots {
    let mut slots = skin.slots(k);
    let ed = &look.slots;
    slots.retain(|s, _| s.split_once(':').map_or(true, |x| !ed.contains_key(x.0)));
    for (s, v) in slots.iter_mut() {
        let e = &ed.get(s).cloned().unwrap_or(Value::Null);
        if e["off"].as_bool().unwrap_or(false) {
            *v = Slot::Empty
        } else if let Some(f) = e["file"].as_str() {
            let f = Spec::parse(f);
            if skin.have.contains(&f.file) {
                *v = Slot::Has(vec![f])
            }
        }
    }
    slots
}

/// Loads every picture this key count needs. Slow, so it runs beside the game.
pub fn prepare(skin: &Skin, k: usize, look: &Look) -> Ready {
    let slots = dressed(skin, k, look);
    let mut want: Vec<Spec> = vec![];
    let mut at: HashMap<String, usize> = HashMap::new();
    for (s, v) in &slots {
        if s.starts_with("snd") {
            continue;
        }
        if let Slot::Has(l) = v {
            for x in l {
                at.entry(x.key()).or_insert_with(|| {
                    want.push(x.clone());
                    want.len() - 1
                });
            }
        }
    }
    // not on every core: the game goes on meanwhile
    let n = std::thread::available_parallelism()
        .map_or(1, |x| x.get().saturating_sub(2))
        .clamp(1, 8);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let got: Vec<parking_lot::Mutex<Option<(Pic, Option<Image>)>>> = want.iter().map(|_| Default::default()).collect();
    std::thread::scope(|sc| {
        for _ in 0..n {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= want.len() {
                    break;
                }
                *got[i].lock() = picture(skin, &want[i])
            });
        }
    });
    let mut images = vec![];
    let pics: Vec<Option<Pic>> = got
        .into_iter()
        .map(|g| {
            g.into_inner().map(|(mut p, i)| {
                if let Some(i) = i {
                    p.texture = images.len() as u32;
                    images.push(i)
                }
                p
            })
        })
        .collect();
    let part = |s: &str| -> Part {
        match slots.get(s) {
            None | Some(Slot::Missing) => Slot::Missing,
            Some(Slot::Empty) => Slot::Empty,
            Some(Slot::Has(l)) => {
                let l: Vec<Pic> = l.iter().filter_map(|x| pics[at[&x.key()]].clone()).collect();
                if l.is_empty() {
                    Slot::Missing
                } else if l.iter().all(|p| p.blank) {
                    Slot::Empty
                } else {
                    Slot::Has(l)
                }
            }
        }
    };
    let lanes = |s: &str| (0..k).map(|c| part(&format!("{s}{c}"))).collect::<Vec<_>>();
    let rows = |s: &str| {
        (0..k)
            .map(|c| {
                (0..9)
                    .map(|q| {
                        part(&if q > 0 {
                            format!("{s}{c}:{q}")
                        } else {
                            format!("{s}{c}")
                        })
                    })
                    .collect()
            })
            .collect::<Vec<Vec<Part>>>()
    };
    let sound = |s: &str| {
        slots
            .get(s)
            .and_then(|x| x.has())
            .and_then(|l| skin.path(&l[0].file))
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| crate::audio::decode(b).ok())
            .map(Arc::new)
    };
    let set = skin.setup(k);
    let note = rows("note");
    let note_h = note
        .iter()
        .find_map(|x| x[0].has())
        .filter(|l| l[0].width > 0.)
        .map_or(set.column, |l| l[0].height * set.note_scale_width / l[0].width);
    let digits = |s: &str, more: &[&str]| {
        (0..10)
            .map(|i| i.to_string())
            .chain(more.iter().map(|x| x.to_string()))
            .map(|i| part(&format!("{s}{i}")))
            .collect::<Vec<_>>()
    };
    let quiet = look.group("snd").off;
    let shape = note
        .iter()
        .find_map(|x| x[0].has())
        .filter(|l| !l[0].blank)
        .map_or(1, |l| shape_of(&l[0], &images[l[0].texture as usize]));
    Ready {
        key_count: k,
        snaps: slots.keys().any(|x| x.contains(':')),
        note,
        head: rows("head"),
        body: lanes("body"),
        tail: lanes("tail"),
        receptors: lanes("key"),
        receptors_down: lanes("keyd"),
        mine: lanes("mine"),
        left: part("left"),
        right: part("right"),
        hint: part("hint"),
        light: part("light"),
        bottom: part("bottom"),
        flash_note: part("flashn"),
        flash_hold: part("flashl"),
        hit: HITS.iter().map(|h| part(&format!("hit{h}"))).collect(),
        combo: digits("combo", &[]),
        score: digits("score", &[".", "%"]),
        sounds: if quiet {
            [None, None]
        } else {
            [sound("sndhit"), sound("sndbreak")]
        },
        images,
        first: 0,
        setup: set,
        note_h,
        shape,
    }
}
