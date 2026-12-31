//! Everything the app keeps: settings, songs, scores and runs, as plain files in one folder.
//! Also reads backups.
use crate::{
    chart::{self, Song},
    game::{Mods, Run},
    gfx::Sync,
    skin::Skin,
};
use base64::Engine;
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering::Relaxed},
        Arc,
    },
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Screen {
    Windowed,
    Borderless,
    Fullscreen,
}

#[derive(Clone, Debug)]
pub struct Video {
    pub screen: Screen,
    pub monitor: usize,
    pub mode: String,
    pub sync: Sync,
    pub cap: u32,
    pub menu_cap: u32,
    pub zoom: u32,
    pub fps: bool,
    pub vulkan: bool,
}

/// Where something sits on screen, from 0 to 1, and how big it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub on: bool,
    pub turn: f32,
}

/// One kind of picture in a skin: moved, resized or turned off.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub dx: f32,
    pub dy: f32,
    pub size: f32,
    pub height: f32,
    pub off: bool,
}

impl Default for Group {
    fn default() -> Self {
        Group {
            dx: 0.,
            dy: 0.,
            size: 100.,
            height: 100.,
            off: false,
        }
    }
}

/// How the play screen looks. Every skin has one of these per key count, and so does the plain look.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub skinned: bool,
    pub lane: f32,
    pub x: f32,
    pub note: f32,
    pub line: f32,
    pub upscroll: bool,
    pub color: [u8; 3],
    pub hold: [u8; 3],
    pub ring: [u8; 3],
    pub lane_color: [u8; 3],
    /// How solid the background of the lanes is, from 0 to 100.
    pub lane_solid: f32,
    pub combo: Place,
    pub judge: Place,
    pub error: Place,
    pub score: Place,
    pub counts: Place,
    pub health: Place,
    /// What only another game shows, for the looks of skins you export: "points", "rating", "kps" and "time".
    pub extras: BTreeMap<String, Place>,
    pub groups: BTreeMap<String, Group>,
    pub slots: BTreeMap<String, Value>,
}

impl Default for Look {
    fn default() -> Self {
        let p = |x, y, s| Place {
            x,
            y,
            size: s,
            on: true,
            turn: 0.,
        };
        Look {
            skinned: false,
            lane: 88.,
            x: 0.5,
            note: 94.,
            line: 14.,
            upscroll: false,
            color: [255; 3],
            hold: [106; 3],
            ring: [110; 3],
            lane_color: [0; 3],
            lane_solid: 100.,
            combo: p(0.5, 0.34, 46.),
            judge: p(0.5, 0.41, 26.),
            error: p(0.5, 0.46, 200.),
            score: p(0.08, 0.06, 26.),
            counts: p(0.14, 0.55, 17.),
            health: p(0.5, 0.05, 260.),
            extras: BTreeMap::new(),
            groups: BTreeMap::new(),
            slots: BTreeMap::new(),
        }
    }
}

pub const MINES: [(&str, &str); 5] = [
    ("auto", "Match skin"),
    ("circle", "Circle"),
    ("arrow", "Arrow"),
    ("diamond", "Diamond"),
    ("bar", "Bar"),
];
pub const GROUPS: [(&str, &str); 12] = [
    ("notes", "Notes"),
    ("heads", "Hold heads"),
    ("bodies", "Hold bodies"),
    ("tails", "Hold tails"),
    ("keys", "Receptors"),
    ("left", "Stage left"),
    ("right", "Stage right"),
    ("bottom", "Stage bottom"),
    ("hint", "Hit line"),
    ("light", "Lane light"),
    ("flash", "Hit flash"),
    ("snd", "Sounds"),
];
/// 1: tied to its lane, moves only with the lanes. 2: can shift up and down, never sideways.
pub fn in_lane(g: &str) -> u8 {
    match g {
        "notes" | "heads" | "bodies" | "tails" => 1,
        "keys" | "hint" | "light" | "flash" => 2,
        _ => 0,
    }
}

fn hex(v: &Value, d: [u8; 3]) -> [u8; 3] {
    v.as_str()
        .and_then(|s| s.strip_prefix('#'))
        .filter(|s| s.len() == 6)
        .and_then(|s| u32::from_str_radix(s, 16).ok())
        .map_or(d, |n| [(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

fn unhex(c: [u8; 3]) -> Value {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]).into()
}

impl Look {
    pub fn group(&self, g: &str) -> Group {
        self.groups.get(g).cloned().unwrap_or_default()
    }

    /// Settings that lean on each other: resizing the notes takes the holds and receptors along, resizing hold heads
    /// takes the rest of the hold.
    pub fn resize(&mut self, g: &str, v: f32) {
        let q = self.groups.entry(g.into()).or_default();
        let z = v / q.size;
        q.size = v;
        let l: &[&str] = match g {
            "notes" => &["heads", "bodies", "tails", "keys"],
            "heads" => &["bodies", "tails"],
            _ => &[],
        };
        for f in l {
            let o = self.groups.entry(f.to_string()).or_default();
            o.size = ((o.size * z * 10.).round() / 10.).clamp(20., 250.)
        }
    }

    /// Moves the lanes closer together or apart. Everything in them stays as big as it is.
    pub fn space(&mut self, lane: f32) {
        let was = self.lane;
        if self.skinned {
            let size = self.group("notes").size;
            let lane = lane.max(was * size / 250.).min(was * size / 20.).clamp(20., 160.);
            self.lane = lane;
            self.resize("notes", size * was / lane)
        } else {
            self.lane = lane
                .max(was * self.note / 100.)
                .min(was * self.note / 40.)
                .clamp(20., 160.);
            self.note *= was / self.lane
        }
    }

    /// A saved look. Missing or impossible values go back to something that works.
    pub fn read(v: &Value, base: &Look) -> Look {
        let n = |v: &Value, a: f64, b: f64, d: f32| within(v, a, b, d as f64) as f32;
        let p = |k: &str, b: &Place, lo: f64, hi: f64| {
            let q = &v[k];
            Place {
                x: n(&q["x"], 0., 1., b.x),
                y: n(&q["y"], 0., 1., b.y),
                size: n(&q["s"], lo, hi, b.size),
                on: q["on"].as_bool().unwrap_or(b.on),
                turn: n(&q["turn"], -180., 180., b.turn),
            }
        };
        let mut l = Look {
            skinned: base.skinned,
            lane: n(&v["lanes"]["s"], 20., 160., base.lane),
            x: n(&v["lanes"]["x"], 0., 1., base.x),
            note: n(&v["note"], 40., 100., base.note),
            line: n(&v["line"], 0., 60., base.line),
            upscroll: v["up"].as_bool().unwrap_or(base.upscroll),
            color: hex(&v["color"], base.color),
            hold: hex(&v["hold"], base.hold),
            ring: hex(&v["ring"], base.ring),
            lane_color: hex(&v["bg"], base.lane_color),
            lane_solid: n(&v["bgSolid"], 0., 100., base.lane_solid),
            combo: p("combo", &base.combo, 16., 120.),
            judge: p("judge", &base.judge, 12., 80.),
            error: p("error", &base.error, 80., 600.),
            score: p("score", &base.score, 14., 90.),
            counts: p("counts", &base.counts, 12., 36.),
            health: p("health", &base.health, 80., 600.),
            extras: base
                .extras
                .iter()
                .map(|(k, x)| {
                    let saved = &v["extras"][k];
                    let place = Place {
                        x: n(&saved["x"], 0., 1., x.x),
                        y: n(&saved["y"], 0., 1., x.y),
                        size: n(&saved["s"], 8., 90., x.size),
                        on: saved["on"].as_bool().unwrap_or(x.on),
                        turn: 0.,
                    };
                    (k.clone(), place)
                })
                .collect(),
            groups: base.groups.clone(),
            slots: base.slots.clone(),
        };
        if !l.skinned {
            return l;
        }
        if let Some(o) = v["groups"].as_object() {
            for (k, q) in o {
                if !GROUPS.iter().any(|g| g.0 == k) || !q.is_object() {
                    continue;
                }
                let i = in_lane(k);
                l.groups.insert(
                    k.clone(),
                    Group {
                        dx: if i > 0 { 0. } else { n(&q["dx"], -900., 900., 0.) },
                        dy: match i {
                            1 => 0.,
                            2 => n(&q["dy"], -200., 200., 0.),
                            _ => n(&q["dy"], -480., 480., 0.),
                        },
                        size: n(&q["s"], 20., 250., 100.),
                        height: n(&q["h"], 40., 200., 100.),
                        off: q["off"].as_bool().unwrap_or(false),
                    },
                );
            }
        }
        if let Some(o) = v["slots"].as_object() {
            l.slots = o.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
        }
        l
    }

    pub fn write(&self) -> Value {
        let p = |q: &Place| {
            let mut v = json!({ "x": q.x, "y": q.y, "s": q.size, "on": q.on });
            if q.turn != 0. {
                v["turn"] = q.turn.into()
            }
            v
        };
        let mut o = json!({
            "lanes": { "x": self.x, "s": self.lane },
            "line": self.line,
            "note": self.note,
            "up": self.upscroll,
            "color": unhex(self.color),
            "hold": unhex(self.hold),
            "ring": unhex(self.ring),
            "bg": unhex(self.lane_color),
            "bgSolid": self.lane_solid,
            "combo": p(&self.combo),
            "judge": p(&self.judge),
            "error": p(&self.error),
            "score": p(&self.score),
            "counts": p(&self.counts),
            "health": p(&self.health),
        });
        if !self.extras.is_empty() {
            o["extras"] = Value::Object(self.extras.iter().map(|(k, x)| (k.clone(), p(x))).collect())
        }
        if self.skinned {
            o["slots"] = Value::Object(self.slots.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
            o["groups"] = Value::Object(
                self.groups
                    .iter()
                    .map(|(k, g)| {
                        let mut q = json!({ "dx": g.dx, "dy": g.dy, "s": g.size });
                        if g.height != 100. {
                            q["h"] = g.height.into()
                        }
                        if g.off {
                            q["off"] = true.into()
                        }
                        (k.clone(), q)
                    })
                    .collect(),
            )
        }
        o
    }
}

#[derive(Clone)]
pub struct Settings {
    pub speed: f64,
    pub rate: f64,
    pub judge: usize,
    pub timed_releases: bool,
    pub offset: f64,
    pub volume: u32,
    pub menu_song: bool,
    pub back_menu: u32,
    /// Songs from Friday Night Funkin' mods look like they do there.
    pub singers: bool,
    pub back_wide: bool,
    pub back_play: u32,
    pub keys: BTreeMap<usize, Vec<String>>,
    pub mods: Mods,
    pub look: Look,
    pub layout_name: String,
    /// What this layout is before anyone changes it.
    untouched: Look,
    /// How wide the panel in Customize is, and whether it is on the left.
    pub panel: (f32, bool),
    /// Previews go through every judgment.
    pub show_judges: bool,
    /// Look for new versions at the start.
    pub updates: bool,
    /// The new version you didn't want.
    pub not_now: String,
    pub skin: String,
    pub even_holds: bool,
    pub line_up: bool,
    pub mine: usize,
    pub boxes: bool,
    /// Writes performance.txt.
    pub perf: bool,
    pub keep_pitch: bool,
    pub no_win: bool,
    pub osu_acc: bool,
    pub best_osu: BTreeMap<String, f64>,
    pub etterna: bool,
    pub video: Video,
    pub starred: Vec<String>,
    pub pinned: Vec<String>,
    pub folders: Vec<String>,
    pub folder_of: HashMap<String, String>,
    /// Songs that came as one: which song they belong to, and what all of them are called. Folders, stars and pins
    /// are kept for that one.
    pub together: HashMap<String, (String, String)>,
    pub open: String,
    pub song: String,
    pub pick: usize,
    pub best: BTreeMap<String, f64>,
    /// Everything else in the file, with the looks of every skin. Shared, because settings are copied every frame.
    pub rest: Arc<Map<String, Value>>,
}

impl Default for Settings {
    fn default() -> Self {
        let k = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        Settings {
            speed: 24.,
            rate: 1.,
            judge: 4,
            timed_releases: false,
            offset: 0.,
            volume: 70,
            menu_song: true,
            back_menu: 60,
            back_wide: false,
            singers: false,
            back_play: 25,
            keys: [
                (4, k(&["KeyD", "KeyF", "KeyJ", "KeyK"])),
                (5, k(&["KeyD", "KeyF", "Space", "KeyJ", "KeyK"])),
                (6, k(&["KeyS", "KeyD", "KeyF", "KeyJ", "KeyK", "KeyL"])),
                (7, k(&["KeyS", "KeyD", "KeyF", "Space", "KeyJ", "KeyK", "KeyL"])),
            ]
            .into(),
            mods: Mods::default(),
            look: Look::default(),
            layout_name: "plain".into(),
            untouched: Look::default(),
            panel: (392., false),
            show_judges: true,
            updates: true,
            not_now: String::new(),
            skin: String::new(),
            even_holds: true,
            line_up: true,
            mine: 0,
            boxes: false,
            perf: false,
            etterna: false,
            keep_pitch: false,
            no_win: false,
            osu_acc: false,
            best_osu: Default::default(),
            video: Video {
                screen: Screen::Windowed,
                monitor: 0,
                mode: String::new(),
                sync: Sync::Unlimited,
                cap: 0,
                menu_cap: 240,
                zoom: 100,
                fps: false,
                vulkan: false,
            },
            starred: vec![],
            pinned: vec![],
            folders: vec![],
            folder_of: HashMap::new(),
            together: HashMap::new(),
            open: String::new(),
            song: String::new(),
            pick: 1,
            best: BTreeMap::new(),
            rest: Default::default(),
        }
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default()
}

fn within(v: &Value, a: f64, b: f64, d: f64) -> f64 {
    v.as_f64().filter(|x| x.is_finite()).map_or(d, |x| x.clamp(a, b))
}

impl Settings {
    /// Reads the settings file. Anything missing or impossible keeps its normal value.
    pub fn read(&mut self, v: &Value) {
        let Some(o) = v.as_object() else { return };
        let s = self;
        s.speed = within(&v["speed"], 10., 45., s.speed);
        s.rate = within(&v["rate"], 0.5, 2., s.rate);
        s.judge = within(&v["judge"], 1., 9., s.judge as f64) as usize;
        s.offset = within(&v["offset"], -200., 200., s.offset);
        s.volume = within(&v["vol"], 0., 100., s.volume as f64) as u32;
        s.timed_releases = v["rel"].as_bool().unwrap_or(s.timed_releases);
        s.back_menu = within(&v["backTitle"], 0., 100., s.back_menu as f64) as u32;
        s.singers = v["singers"].as_bool().unwrap_or(s.singers);
        s.back_wide = v["backWide"].as_bool().unwrap_or(s.back_wide);
        s.back_play = within(&v["backPlay"], 0., 100., s.back_play as f64) as u32;
        s.menu_song = v["menuSong"].as_bool().unwrap_or(s.menu_song);
        for k in 4usize..=7 {
            let l = strings(&v["keys"][k.to_string()]);
            if l.len() == k && l.iter().all(|x| crate::input::code_of(x) != 0) {
                s.keys.insert(k, l);
            }
        }
        if let Some(m) = v["mods"].as_object() {
            s.mods = Mods::default();
            for (k, x) in m {
                if k == "cover" {
                    s.mods.cover = x.as_f64().unwrap_or(0.).clamp(0., 80.) as u8
                } else if x.as_bool().unwrap_or(false) {
                    s.mods.set(k, true)
                }
            }
        }
        for (k, x) in o {
            Arc::make_mut(&mut s.rest).insert(k.clone(), x.clone());
        }
        s.even_holds = v["even"].as_bool().unwrap_or(s.even_holds);
        s.line_up = v["fit"].as_bool().unwrap_or(s.line_up);
        s.boxes = v["boxes"].as_bool().unwrap_or(s.boxes);
        s.perf = v["perf"].as_bool().unwrap_or(s.perf);
        s.keep_pitch = v["keepPitch"].as_bool().unwrap_or(s.keep_pitch);
        s.osu_acc = v["accuracy"].as_str().map_or(s.osu_acc, |x| x == "osu");
        s.no_win = v["blockWindowsKey"].as_bool().unwrap_or(s.no_win);
        s.panel = (
            within(&v["panelWide"], 340., 900., 392.) as f32,
            v["panelLeft"].as_bool().unwrap_or(false),
        );
        s.show_judges = v["showJudges"].as_bool().unwrap_or(s.show_judges);
        s.updates = v["updates"].as_bool().unwrap_or(s.updates);
        s.not_now = v["notNow"].as_str().unwrap_or(&s.not_now).into();
        s.etterna = v["difficulty"].as_str().map_or(s.etterna, |x| x == "etterna");
        if let Some(i) = v["mine"].as_str().and_then(|x| MINES.iter().position(|m| m.0 == x)) {
            s.mine = i
        }
        if let Some(x) = v["skin"].as_str() {
            s.skin = x.into()
        }
        if v["looks"].is_object() || v["ui"].is_object() {
            s.layout_name = "plain".into();
            s.look = Look::read(
                if v["looks"]["plain"].is_object() {
                    &v["looks"]["plain"]
                } else if v["skin"].as_str().unwrap_or("").is_empty() {
                    &v["ui"]
                } else {
                    &Value::Null
                },
                &Look::default(),
            )
        }
        let d = &v["video"];
        if d.is_object() {
            let o = &mut s.video;
            o.screen = match d["screen"].as_str() {
                Some("borderless") => Screen::Borderless,
                Some("fullscreen") => Screen::Fullscreen,
                Some(_) => Screen::Windowed,
                None => o.screen,
            };
            o.monitor = d["monitor"].as_u64().unwrap_or(0) as usize;
            o.mode = d["mode"].as_str().unwrap_or("").into();
            o.sync = if d["vsync"].as_bool().unwrap_or(false) {
                Sync::VSync
            } else {
                Sync::Unlimited
            };
            o.cap = within(&d["cap"], 0., 2000., 0.) as u32;
            o.menu_cap = within(&d["menuCap"], 0., 2000., o.menu_cap as f64) as u32;
            o.zoom = within(&d["zoom"], 60., 200., 100.) as u32;
            o.fps = d["fps"].as_bool().unwrap_or(o.fps);
            o.vulkan = d["vulkan"].as_bool().unwrap_or(o.vulkan)
        }
        if let Some(b) = v["bestOsu"].as_object() {
            for (k, x) in b {
                if let Some(x) = x.as_f64() {
                    let e = s.best_osu.entry(k.clone()).or_insert(0.);
                    *e = e.max(x)
                }
            }
        }
        s.sorting(v);
        if let Some(b) = v["best"].as_object() {
            for (k, x) in b {
                if let Some(x) = x.as_f64() {
                    let e = s.best.entry(k.clone()).or_insert(0.);
                    *e = e.max(x)
                }
            }
        }
        if let Some(x) = v["song"].as_str() {
            s.song = x.into();
            s.pick = v["pick"].as_u64().unwrap_or(0) as usize
        }
    }

    /// Switches to the look saved for a skin and key count, or to that skin's own if nothing was saved.
    pub fn use_look(&mut self, key: &str, base: Look) {
        self.keep_look();
        let v = self.rest.get("looks").map_or(Value::Null, |l| l[key].clone());
        self.untouched = base.clone();
        self.look = if v.is_object() { Look::read(&v, &base) } else { base };
        self.layout_name = key.into()
    }

    /// The layout saved for a skin, without switching to it.
    pub fn look_of(&self, key: &str, base: Look) -> Look {
        if key == self.layout_name {
            return self.look.clone();
        }
        match self.rest.get("looks").map(|l| &l[key]) {
            Some(v) if v.is_object() => Look::read(v, &base),
            _ => base,
        }
    }

    fn keep_look(&mut self) {
        let mut looks = Arc::make_mut(&mut self.rest).remove("looks").unwrap_or(json!({}));
        if !looks.is_object() {
            looks = json!({})
        }
        Self::note_look(&mut looks, self);
        Arc::make_mut(&mut self.rest).insert("looks".into(), looks);
    }

    /// A look you didn't touch isn't saved, so trying hundreds of skins doesn't fill the file.
    fn note_look(looks: &mut Value, s: &Settings) {
        if s.layout_name != "plain" && s.look == s.untouched {
            if let Some(l) = looks.as_object_mut() {
                l.remove(&s.layout_name);
            }
        } else {
            looks[&s.layout_name] = s.look.write()
        }
    }

    /// Back to the skin's own layout.
    pub fn reset_look(&mut self, base: Look) {
        self.look = base
    }

    pub fn sorting(&mut self, v: &Value) {
        for (l, k) in [
            (&mut self.starred, "star"),
            (&mut self.pinned, "pin"),
            (&mut self.folders, "folders"),
        ] {
            for x in strings(&v[k]) {
                if !l.contains(&x) {
                    l.push(x)
                }
            }
        }
        if let Some(w) = v["where"].as_object() {
            for (k, x) in w {
                if let Some(x) = x.as_str() {
                    self.folder_of.entry(k.clone()).or_insert(x.into());
                }
            }
        }
        if let Some(w) = v["together"].as_object() {
            for (k, x) in w {
                if let (Some(a), Some(b)) = (x[0].as_str(), x[1].as_str()) {
                    self.together.entry(k.clone()).or_insert((a.into(), b.into()));
                }
            }
        }
        if let Some(x) = v["open"].as_str() {
            if self.open.is_empty() {
                self.open = x.into()
            }
        }
    }

    pub fn write(&self) -> Value {
        let mut o = (*self.rest).clone();
        let mut m = Map::new();
        for (k, _, _) in crate::game::MODS {
            if self.mods.get(k) {
                m.insert(k.into(), true.into());
            }
        }
        if self.mods.cover > 0 {
            m.insert("cover".into(), self.mods.cover.into());
        }
        let mut looks = o.remove("looks").unwrap_or(json!({}));
        if !looks.is_object() {
            looks = json!({})
        }
        Self::note_look(&mut looks, self);
        o.remove("ui");
        let d = &self.video;
        let add = json!({ "speed": self.speed, "rate": self.rate, "judge": self.judge, "rel": self.timed_releases, "offset": self.offset, "vol": self.volume, "menuSong": self.menu_song, "backTitle": self.back_menu, "backWide": self.back_wide, "singers": self.singers, "backPlay": self.back_play, "keys": self.keys.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<Map<_, _>>(), "mods": m, "looks": looks, "skin": self.skin, "even": self.even_holds, "fit": self.line_up, "boxes": self.boxes, "perf": self.perf, "keepPitch": self.keep_pitch, "blockWindowsKey": self.no_win, "panelWide": self.panel.0, "panelLeft": self.panel.1, "showJudges": self.show_judges, "updates": self.updates, "notNow": self.not_now, "accuracy": if self.osu_acc { "osu" } else { "etterna" }, "bestOsu": self.best_osu, "difficulty": if self.etterna { "etterna" } else { "osu" }, "mine": MINES[self.mine].0, "star": self.starred, "pin": self.pinned, "folders": self.folders, "where": self.folder_of, "together": self.together, "open": self.open, "song": self.song, "pick": self.pick, "best": self.best,
            "video": { "screen": match d.screen { Screen::Windowed => "windowed", Screen::Borderless => "borderless", Screen::Fullscreen => "fullscreen" }, "monitor": d.monitor, "mode": d.mode, "vsync": d.sync == Sync::VSync, "cap": d.cap, "menuCap": d.menu_cap, "zoom": d.zoom, "fps": d.fps, "vulkan": d.vulkan } });
        for (k, v) in add.as_object().unwrap() {
            o.insert(k.clone(), v.clone());
        }
        Value::Object(o)
    }
}

/// One finished run, with every hit.
#[derive(Clone, Debug, Default)]
pub struct Record {
    pub at: f64,
    pub wife: f64,
    pub osu: f64,
    pub rate: f64,
    pub judge: usize,
    pub timed_releases: bool,
    pub counts: [u32; 6],
    /// The same in osu!'s judgments, and the overall difficulty they go by. Runs from before 1.0.31 have neither.
    pub osu_counts: [u32; 6],
    pub od: Option<f64>,
    pub best_combo: u32,
    pub drops: u32,
    pub mean: f64,
    pub spread: f64,
    pub windows: [f64; 5],
    pub end: f64,
    pub hits: Vec<(f64, Option<f64>)>,
    pub tails: Vec<(f64, Option<f64>)>,
    pub mods: Mods,
    pub failed: Option<f64>,
    /// What you did, for the replay. Runs from before 1.0.27 have none.
    pub keys: Vec<crate::replay::Key>,
    pub seed: u64,
}

fn pack(l: &[(f64, Option<f64>)]) -> String {
    let mut b = Vec::with_capacity(l.len() * 8);
    for (t, d) in l {
        b.extend((*t as f32).to_le_bytes());
        b.extend(d.map_or(f32::NAN, |x| x as f32).to_le_bytes())
    }
    base64::engine::general_purpose::STANDARD.encode(b)
}

fn unpack(v: &Value) -> Vec<(f64, Option<f64>)> {
    let b = v
        .as_str()
        .and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok())
        .unwrap_or_default();
    b.chunks_exact(8)
        .map(|c| {
            let f = |i: usize| f32::from_le_bytes([c[i], c[i + 1], c[i + 2], c[i + 3]]) as f64;
            (f(0), Some(f(4)).filter(|x| !x.is_nan()))
        })
        .collect()
}

impl Record {
    pub fn shown(&self, osu: bool) -> f64 {
        if osu {
            self.osu
        } else {
            self.wife
        }
    }

    /// osu! accuracy for a run from before it was kept, worked out from its hits.
    fn old_osu(&self, od: f64) -> f64 {
        let l: Vec<f64> = self
            .hits
            .iter()
            .chain(&self.tails)
            .map(|x| {
                x.1.map_or(0., |d| crate::game::OSU_VALUES[crate::game::osu_note(d, od)])
            })
            .collect();
        if l.is_empty() {
            return 0.;
        }
        let lost = if self.timed_releases {
            0.
        } else {
            self.drops as f64 * 300.
        };
        ((l.iter().sum::<f64>() - lost) / (l.len() as f64 * 300.) * 100.).clamp(0., 100.)
    }

    pub fn of(r: &Run, at: f64) -> Record {
        let d: Vec<f64> = r.hits.iter().filter_map(|x| x.1).collect();
        let n = d.len().max(1) as f64;
        let mean = d.iter().sum::<f64>() / n;
        let sd = (d.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n).sqrt();
        Record {
            at,
            wife: r.wife(),
            osu: r.osu(),
            rate: r.rate,
            judge: r.judge,
            timed_releases: r.timed_releases,
            counts: r.counts,
            osu_counts: r.osu_counts,
            od: Some(r.od),
            best_combo: r.best_combo,
            drops: r.drops,
            mean,
            spread: sd,
            windows: r.windows.limits,
            end: r.end,
            hits: r.hits.clone(),
            tails: r.tails.clone(),
            mods: r.mods,
            failed: r.failed,
            keys: r.keys.clone(),
            seed: r.seed,
        }
    }

    pub(crate) fn write(&self) -> Value {
        let mut m = Map::new();
        for (k, _, _) in crate::game::MODS {
            if self.mods.get(k) {
                m.insert(k.into(), true.into());
            }
        }
        if self.mods.cover > 0 {
            m.insert("cover".into(), self.mods.cover.into());
        }
        let mut v = json!({
            "at": self.at,
            "p": self.wife,
            "osu": self.osu,
            "rate": self.rate,
            "judge": self.judge,
            "rel": self.timed_releases,
            "counts": self.counts,
            "max": self.best_combo,
            "drops": self.drops,
            "mean": self.mean,
            "sd": self.spread,
            "win": self.windows,
            "end": self.end,
            "hits": pack(&self.hits),
            "tails": pack(&self.tails),
            "mods": m,
        });
        if let Some(od) = self.od {
            v["od"] = od.into();
            v["osuCounts"] = json!(self.osu_counts)
        }
        if let Some(f) = self.failed {
            v["failed"] = f.into()
        }
        if !self.keys.is_empty() {
            v["keys"] = base64::engine::general_purpose::STANDARD
                .encode(crate::replay::pack(&self.keys))
                .into();
            v["seed"] = self.seed.into()
        }
        v
    }

    pub(crate) fn read(v: &Value) -> Option<Record> {
        if !v.is_object() {
            return None;
        }
        let n = |k: &str| v[k].as_f64().unwrap_or(0.);
        let mut s = Settings::default();
        s.read(&json!({ "mods": v["mods"] }));
        let mut r = Record {
            at: n("at"),
            wife: n("p"),
            osu: v["osu"].as_f64().unwrap_or(-1.),
            rate: n("rate").max(0.1),
            judge: n("judge") as usize,
            timed_releases: v["rel"].as_bool().unwrap_or(false),
            best_combo: n("max") as u32,
            drops: n("drops") as u32,
            mean: n("mean"),
            spread: n("sd"),
            end: n("end").max(1.),
            hits: unpack(&v["hits"]),
            tails: unpack(&v["tails"]),
            mods: s.mods,
            failed: v["failed"].as_f64(),
            od: v["od"].as_f64(),
            keys: v["keys"]
                .as_str()
                .and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok())
                .map_or(vec![], |b| crate::replay::unpack(&b)),
            seed: v["seed"].as_u64().unwrap_or(0),
            ..Default::default()
        };
        for i in 0..6 {
            r.counts[i] = v["counts"][i].as_u64().unwrap_or(0) as u32;
            r.osu_counts[i] = v["osuCounts"][i].as_u64().unwrap_or(0) as u32
        }
        for i in 0..5 {
            r.windows[i] = v["win"][i].as_f64().unwrap_or(0.18)
        }
        Some(r)
    }
}

/// Never rounded up, so only a perfect run reads 100.
fn down3(p: f64) -> f64 {
    (p * 1000. + 1e-6).floor() / 1000.
}

pub fn safe(s: &str) -> String {
    let t: String = s
        .chars()
        .filter(|c| !"<>:\"/\\|?*".contains(*c) && !c.is_control())
        .take(60)
        .collect();
    let t = t.trim().trim_end_matches('.').to_string();
    if t.is_empty() {
        "Song".into()
    } else {
        t
    }
}

/// The same for a file, which keeps its ending however long the name is.
fn safe_file(s: &str) -> String {
    match s.rsplit_once('.') {
        Some((name, end)) if !end.is_empty() && end.len() < 6 => format!("{}.{}", safe(name), safe(end)),
        _ => safe(s),
    }
}

pub(crate) fn hash(s: &str) -> u64 {
    hash_bytes(s.as_bytes())
}

pub(crate) fn hash_bytes(b: &[u8]) -> u64 {
    b.iter()
        .fold(0xcbf29ce484222325, |h, b| (h ^ *b as u64).wrapping_mul(0x100000001b3))
}

/// Written beside the old file first, so a crash can't leave half a file.
pub(crate) fn put(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?
    }
    let t = path.with_extension("new");
    fs::write(&t, data)?;
    fs::rename(&t, path)
}

/// Saves can overtake each other when they run beside the game. An older one never replaces a newer one.
#[derive(Clone, Default)]
struct Saving {
    count: Arc<std::sync::atomic::AtomicU64>,
    done: Arc<parking_lot::Mutex<u64>>,
}

struct Turn(u64, Saving);

impl Saving {
    fn next(&self) -> Turn {
        let n = self.count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        Turn(n, self.clone())
    }

    fn write(&self, dir: &Path, s: &Settings) {
        self.next().put(dir, s)
    }
}

impl Turn {
    fn put(&self, dir: &Path, s: &Settings) {
        let Ok(b) = serde_json::to_vec_pretty(&s.write()) else {
            return;
        };
        let mut done = self.1.done.lock();
        if self.0 < *done {
            return;
        }
        if let Err(e) = put(&dir.join("settings.json"), &b) {
            eprintln!("settings: {e}")
        }
        *done = self.0
    }
}

pub struct Store {
    saving: Saving,
    pub dir: PathBuf,
    pub settings: Settings,
    /// Shared, because the menu holds on to the one you are on.
    pub songs: Vec<Arc<Song>>,
    pub skins: Vec<Arc<Skin>>,
    pub opened: bool,
    pub(crate) runs: HashMap<String, Option<Record>>,
    /// Every run there is, once something needs them.
    pub(crate) past: Option<Vec<crate::history::Line>>,
    od_cache: std::cell::RefCell<HashMap<String, f64>>,
    /// From before osu! accuracy was kept.
    old: bool,
}

/// Reads many at once, for people with hundreds of them, and keeps them in order.
fn side_by_side<T: Send>(l: &[PathBuf], read: impl Fn(&PathBuf) -> Option<T> + Send + std::marker::Sync) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(8);
    let next = AtomicUsize::new(0);
    let mut out: Vec<(usize, T)> = std::thread::scope(|scope| {
        let work = || {
            let mut mine = vec![];
            loop {
                let i = next.fetch_add(1, Relaxed);
                let Some(p) = l.get(i) else { return mine };
                mine.extend(read(p).map(|x| (i, x)))
            }
        };
        let all: Vec<_> = (0..threads.min(l.len())).map(|_| scope.spawn(work)).collect();
        all.into_iter().flat_map(|x| x.join().unwrap_or_default()).collect()
    });
    out.sort_by_key(|x| x.0);
    out.into_iter().map(|x| x.1).collect()
}

impl Store {
    pub fn open() -> Store {
        let mut s = Self::start();
        s.read_all(&AtomicUsize::new(0), &AtomicUsize::new(0));
        s
    }

    /// Only the settings, which the window needs. `read_all` does the rest.
    pub fn start() -> Store {
        let dir = std::env::var_os("FEATHERKEY_HOME")
            .map(PathBuf::from)
            .or_else(|| dirs::data_dir().map(|d| d.join("Featherkey")))
            .unwrap_or("Featherkey".into());
        let _ = fs::create_dir_all(&dir);
        let mut s = Store {
            settings: Settings::default(),
            songs: vec![],
            skins: vec![],
            saving: Default::default(),
            opened: false,
            old: false,
            runs: HashMap::new(),
            past: None,
            od_cache: Default::default(),
            dir,
        };
        if let Some(v) = fs::read(s.dir.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        {
            s.old = !v["bestOsu"].is_object();
            s.settings.read(&v)
        }
        s
    }

    /// Your songs and skins. Counts the songs that are done, and all of them.
    pub fn read_all(&mut self, done: &AtomicUsize, all: &AtomicUsize) {
        let s = self;
        s.load(done, all);
        if std::mem::take(&mut s.old) {
            s.fill_osu()
        }
        // 1.0.21 missed files with long names, and before 1.0.25 they got a folder
        if s.settings.rest.get("sets").and_then(|x| x.as_u64()) != Some(3) {
            Arc::make_mut(&mut s.settings.rest).insert("sets".into(), 3.into());
            s.tidy_sets();
            s.save()
        }
    }

    pub fn save(&self) {
        self.saving.write(&self.dir, &self.settings)
    }

    /// The same, but nothing waits for the disk.
    pub fn save_soon(&self) {
        let (saving, dir, settings) = (self.saving.next(), self.dir.clone(), self.settings.clone());
        std::thread::spawn(move || saving.put(&dir, &settings));
    }

    fn load(&mut self, done: &AtomicUsize, all: &AtomicUsize) {
        let mut first = chart::parse(include_str!("../assets/race.txt"));
        first.id = format!("built-in:{}", first.title);
        self.songs = vec![first.into()];
        let mut l: Vec<PathBuf> = fs::read_dir(self.dir.join("songs"))
            .map(|d| {
                d.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.join("song.json").exists())
                    .collect()
            })
            .unwrap_or_default();
        l.sort();
        all.store(l.len(), Relaxed);
        let songs = side_by_side(&l, |p| {
            let s = Self::load_song(p);
            done.fetch_add(1, Relaxed);
            s
        });
        let mut added = vec![];
        for s in songs {
            if s.id.starts_with("built-in:") {
                added.push(s)
            } else {
                self.songs.push(s.into())
            }
        }
        // charts you added to a built-in song, also when that song is one of your own by now
        for s in added {
            let base = &s.id["built-in:".len()..];
            if let Some(h) = self.songs.iter_mut().find(|x| x.title == base).map(Arc::make_mut) {
                for c in s.charts {
                    if !h.charts.iter().any(|x| x.keys == c.keys && x.name == c.name) {
                        h.charts.push(c)
                    }
                }
            }
        }
        self.load_skins()
    }

    /// Scroll changes and mines, read from the file the chart came from.
    pub fn extras(&self, s: &Song, c: &chart::Chart) -> crate::game::Extras {
        let mut x = self.source(s, c, false).unwrap_or_default();
        x.od = Some(self.od(s, c));
        x
    }

    /// The overall difficulty osu! accuracy goes by: the chart's own when it came from osu!, otherwise 8.
    pub fn od(&self, s: &Song, c: &chart::Chart) -> f64 {
        let k = format!("{}|{}|{}", s.id, c.keys, c.name);
        if let Some(x) = self.od_cache.borrow().get(&k) {
            return *x;
        }
        let x = self.source(s, c, true).and_then(|x| x.od).unwrap_or(8.);
        self.od_cache.borrow_mut().insert(k, x);
        x
    }

    fn source(&self, s: &Song, c: &chart::Chart, osu: bool) -> Option<crate::game::Extras> {
        let mut l: Vec<PathBuf> = fs::read_dir(self.song_dir(&s.id).join("source"))
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        l.sort();
        if osu {
            l.retain(|p| p.extension().map_or(false, |x| x.eq_ignore_ascii_case("osu")))
        }
        let mut named = None;
        let pack = |q: &crate::import::Read1| {
            let mut mines: Vec<(f64, usize)> = q
                .mines
                .iter()
                .filter(|m| m.1 >= 0 && m.1 < c.keys as i64)
                .map(|m| (m.0, m.1 as usize))
                .collect();
            mines.sort_by(|a, b| a.0.total_cmp(&b.0));
            crate::game::Extras {
                sv: q.sv.clone(),
                mines,
                od: q.od,
            }
        };
        for p in l {
            let Ok(b) = fs::read(&p) else { continue };
            for q in crate::import::read(&p.to_string_lossy(), &String::from_utf8_lossy(&b)).charts {
                if q.keys != c.keys {
                    continue;
                }
                let n = crate::import::tidy_notes(q.notes.clone(), q.keys);
                let near = n.len() == c.notes.len()
                    && [0, n.len() / 2, n.len().max(1) - 1].iter().all(|&i| {
                        n.get(i)
                            .zip(c.notes.get(i))
                            .map_or(false, |(a, b)| a.lane == b.lane && (a.time - b.time).abs() < 0.002)
                    });
                if near {
                    return Some(pack(&q));
                }
                if q.name == c.name {
                    named = Some(pack(&q))
                }
            }
        }
        named
    }

    #[allow(dead_code)]
    pub fn drop_song(&mut self, i: usize) {
        let d = self.song_dir(&self.songs[i].id);
        let _ = fs::remove_dir_all(d);
        self.songs.remove(i);
    }

    /// Takes away one chart, and the song with it when that was its only one.
    pub fn drop_chart(&mut self, i: usize, c: usize) -> bool {
        if !self.songs[i].charts[c].editable {
            return false;
        }
        Arc::make_mut(&mut self.songs[i]).charts.remove(c);
        if self.songs[i].charts.is_empty() {
            self.drop_song(i);
            return true;
        }
        let mut s = Song::clone(&self.songs[i]);
        if s.charts.iter().any(|c| c.editable) {
            let _ = self.keep_song(&mut s, None, &[]);
        } else {
            for f in ["chart.txt", "song.json"] {
                let _ = fs::remove_file(self.song_dir(&s.id).join(f));
            }
        }
        false
    }

    pub fn skin_dir(&self, id: &str) -> PathBuf {
        self.dir.join("skins").join(format!("{:016x}", hash(id)))
    }

    pub fn song_dir(&self, id: &str) -> PathBuf {
        self.dir.join("songs").join(format!("{:016x}", hash(id)))
    }

    /// Saves a song. A built-in song only stores the charts you added to it.
    pub fn keep_song(&self, s: &mut Song, audio: Option<&[u8]>, from: &[(String, Vec<u8>)]) -> std::io::Result<()> {
        let d = self.song_dir(&s.id);
        let old = fs::read_dir(d.join("source")).map_or(0, |x| x.count());
        for (i, (p, b)) in from.iter().enumerate() {
            put(
                &d.join("source").join(format!(
                    "{} {}",
                    old + i + 1,
                    safe_file(p.rsplit('/').next().unwrap_or("source.txt"))
                )),
                b,
            )?
        }
        if let Some(a) = audio {
            put(&d.join("audio"), a)?;
            s.audio = Some(d.join("audio"))
        }
        put(
            &d.join("chart.txt"),
            chart::write(s, s.id.starts_with("built-in:")).as_bytes(),
        )?;
        put(
            &d.join("song.json"),
            json!({ "id": s.id, "title": s.title, "preview": s.preview, "pack": s.pack, "was": s.original_title })
                .to_string()
                .as_bytes(),
        )
    }

    /// Keeps the background and banner of a song, unless it already has them. True when something was new.
    pub fn keep_art(&self, id: &str, get: impl Fn(usize) -> Option<Vec<u8>>) -> bool {
        let d = self.song_dir(id);
        let mut new = false;
        for (n, f) in ["back", "card"].iter().enumerate() {
            let p = d.join(f);
            if p.exists() {
                continue;
            }
            if let Some(b) = get(n).filter(|b| crate::art::fine(b)) {
                new |= put(&p, &b).is_ok()
            }
        }
        new
    }

    /// Your own background for a song.
    pub fn set_back(&self, id: &str, b: &[u8]) -> Result<(), String> {
        if !crate::art::fine(b) {
            return Err("Only PNG, JPG and BMP are supported.".into());
        }
        put(&self.song_dir(id).join("back"), b).map_err(|e| e.to_string())
    }

    pub fn load_skins(&mut self) {
        let dirs: Vec<PathBuf> = fs::read_dir(self.dir.join("skins"))
            .map(|d| d.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        self.skins = side_by_side(&dirs, |p| Skin::open(p.clone()).map(Arc::new));
        self.skins.sort_by_key(|s| s.name.to_lowercase())
    }

    pub fn load_song(p: &Path) -> Option<Song> {
        let v: Value = serde_json::from_slice(&fs::read(p.join("song.json")).ok()?).ok()?;
        let mut s = chart::parse(&fs::read_to_string(p.join("chart.txt")).ok()?);
        for c in &mut s.charts {
            c.editable = true
        }
        s.id = v["id"].as_str()?.into();
        s.preview = v["preview"].as_f64().unwrap_or(0.);
        s.pack = v["pack"].as_str().unwrap_or("").into();
        s.original_title = v["was"].as_str().unwrap_or("").into();
        let a = p.join("audio");
        s.audio = a.exists().then_some(a);
        Some(s)
    }

    pub fn audio(&self, s: &Song) -> Result<Vec<u8>, String> {
        match &s.audio {
            Some(p) => fs::read(p).map_err(|e| e.to_string()),
            None => Ok(include_bytes!("../assets/race.ogg").to_vec()),
        }
    }

    pub fn folder_of(&self, s: &Song) -> String {
        let l = &self.settings.folder_of;
        l.get(self.whole(&s.id))
            .or(l.get(&s.id))
            .cloned()
            .unwrap_or(s.pack.clone())
    }

    /// The song this one is a part of. Most are their own.
    pub fn whole<'a>(&'a self, id: &'a str) -> &'a str {
        self.settings.together.get(id).map_or(id, |x| &x.0)
    }

    /// Every song that came together with this one, and itself.
    pub fn members(&self, i: usize) -> Vec<usize> {
        let whole = self.whole(&self.songs[i].id);
        (0..self.songs.len())
            .filter(|&j| self.whole(&self.songs[j].id) == whole)
            .collect()
    }

    /// The title in the list, which songs that came together share.
    pub fn big_title<'a>(&'a self, s: &'a Song) -> &'a str {
        self.settings.together.get(&s.id).map_or(&s.title, |x| &x.1)
    }
    // ---- scores
    /// The game a song came from, by the files it was made of: 0 yours or built in, 1 osu!, 2 Etterna, 3 Quaver.
    pub fn from(&self, s: &Song) -> u8 {
        fs::read_dir(self.song_dir(&s.id).join("source"))
            .ok()
            .and_then(|d| {
                d.flatten()
                    .find_map(|e| match e.path().extension()?.to_str()?.to_lowercase().as_str() {
                        "osu" => Some(1),
                        "sm" | "ssc" => Some(2),
                        "qua" => Some(3),
                        _ => None,
                    })
            })
            .unwrap_or(0)
    }

    pub fn played(&self, s: &Song) -> bool {
        (0..s.charts.len()).any(|c| {
            let k = Self::key(s, c) + "|";
            self.settings
                .best
                .range(k.clone()..)
                .next()
                .map_or(false, |x| x.0.starts_with(&k))
        })
    }

    pub fn key(s: &Song, c: usize) -> String {
        let c = &s.charts[c];
        format!("{}|{}|{}", s.title, c.keys, c.name)
    }

    pub fn best(&self, s: &Song, c: usize, m: Mods) -> f64 {
        let (k, tag) = (Self::key(s, c) + "|", m.key());
        let all = if self.settings.osu_acc {
            &self.settings.best_osu
        } else {
            &self.settings.best
        };
        all.range(k.clone()..)
            .take_while(|x| x.0.starts_with(&k))
            .filter(|x| x.0.split_once("|m:").map_or("", |y| y.1) == tag)
            .fold(0., |a, x| a.max(*x.1))
    }

    pub(crate) fn run_path(&self, id: &str) -> PathBuf {
        self.dir.join("runs").join(format!("{:016x}.json", hash(id)))
    }

    pub fn run(&mut self, id: &str) -> Option<&Record> {
        if !self.runs.contains_key(id) {
            let r = fs::read(self.run_path(id))
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .and_then(|v| Record::read(&v["run"]));
            self.runs.insert(id.into(), r);
        }
        self.runs[id].as_ref()
    }

    /// Gives every run from before osu! accuracy one, and collects the best of them.
    fn fill_osu(&mut self) {
        let ods: HashMap<String, (usize, usize)> = self
            .songs
            .iter()
            .enumerate()
            .flat_map(|(i, s)| (0..s.charts.len()).map(move |c| (Self::key(s, c), (i, c))))
            .collect();
        for e in fs::read_dir(self.dir.join("runs")).into_iter().flatten().flatten() {
            let Some(v) = fs::read(e.path())
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            else {
                continue;
            };
            let (Some(id), Some(mut r)) = (v["id"].as_str(), Record::read(&v["run"])) else {
                continue;
            };
            let base = ["|last", "|best", "|osu"]
                .iter()
                .find_map(|x| id.strip_suffix(x))
                .unwrap_or(id);
            let k = base.split("|m:").next().unwrap().to_string();
            if r.osu < 0. {
                let od = ods
                    .get(&k)
                    .map_or(8., |&(i, c)| self.od(&self.songs[i], &self.songs[i].charts[c]));
                r.osu = r.old_osu(od);
                self.put_run(id.into(), r.clone())
            }
            if r.failed.is_none() {
                let id = format!(
                    "{k}|{}|{}{}{}",
                    r.rate,
                    r.judge,
                    if r.timed_releases { "|rel" } else { "" },
                    r.mods.tag()
                );
                let b = self.settings.best_osu.entry(id).or_insert(0.);
                *b = b.max(down3(r.osu))
            }
        }
    }

    fn put_run(&mut self, id: String, r: Record) {
        let _ = put(
            &self.run_path(&id),
            json!({ "id": id, "run": r.write() }).to_string().as_bytes(),
        );
        self.runs.insert(id, Some(r));
    }

    /// Keeps a finished run. Returns true for a new best.
    pub fn finish(&mut self, song: usize, chart: usize, r: &Record) -> bool {
        let s = &self.songs[song];
        let k = Self::key(s, chart);
        self.keep(vec![(k.clone(), r.clone())]);
        self.put_run(k.clone() + "|last", r.clone());
        if r.failed.is_some() {
            return false;
        }
        let id = format!(
            "{k}|{}|{}{}{}",
            r.rate,
            r.judge,
            if r.timed_releases { "|rel" } else { "" },
            r.mods.tag()
        );
        let new = r.wife > *self.settings.best.get(&id).unwrap_or(&0.);
        if new {
            self.settings.best.insert(id.clone(), (r.wife * 1000.).round() / 1000.);
        }
        let base = k + &r.mods.tag();
        let b = format!("{base}|best");
        let old = self.run(&b).map(|x| x.wife);
        if old.map_or(true, |o| r.wife >= o) {
            // an old best without details never stands in the way
            self.put_run(b, r.clone())
        }
        let new_osu = r.osu > *self.settings.best_osu.get(&id).unwrap_or(&-1.);
        if new_osu {
            self.settings.best_osu.insert(id, down3(r.osu));
        }
        let b = format!("{base}|osu");
        if self.run(&b).map_or(true, |x| r.osu >= x.osu) {
            self.put_run(b, r.clone())
        }
        self.save();
        if self.settings.osu_acc {
            new_osu
        } else {
            new
        }
    }
    // ---- backup
    /// Adds what is missing. Yours wins when both have something, except settings, which are the point of loading them.
    pub fn load_backup(&mut self, path: &Path, say: &mut dyn FnMut(String)) -> Result<String, String> {
        let f = fs::File::open(path).map_err(|e| e.to_string())?;
        let mut z =
            zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|_| "That is not a .zip file.".to_string())?;
        let mut get = |n: &str| -> Option<Vec<u8>> {
            let mut e = z.by_name(n).ok()?;
            let mut b = Vec::with_capacity(e.size().min(64 << 20) as usize);
            e.read_to_end(&mut b).ok()?;
            Some(b)
        };
        let book: Value = get("featherkey.json")
            .and_then(|b| serde_json::from_slice(&b).ok())
            .ok_or("That is not a Featherkey backup.")?;
        if book["featherkey"] != 1 {
            return Err("That backup is from a newer version.".into());
        }
        let (mut songs, mut had, mut scores, mut skins) = (0, 0, 0, 0);
        let mut same: HashMap<String, String> = HashMap::new();
        let empty = vec![];
        let l = book["songs"].as_array().unwrap_or(&empty);
        for (i, r) in l.iter().enumerate() {
            if i % 4 == 0 {
                say(format!("Songs, {} of {}", i + 1, l.len()))
            }
            let (Some(id), Some(text)) = (r["id"].as_str(), r["text"].as_str().and_then(&mut get)) else {
                continue;
            };
            let mut text = String::from_utf8_lossy(&text).to_string();
            let mut s = chart::parse(&text);
            let base = r["base"].as_str();
            let was = r["was"].as_str().unwrap_or("").to_string();
            let audio = r["audio"].as_str().and_then(&mut get);
            if base.is_none() && audio.is_none() {
                continue;
            }
            let size = audio.as_ref().map_or(0, |a| a.len() as u64);
            if self
                .dir
                .join("songs")
                .join(format!("{:016x}", hash(id)))
                .join("song.json")
                .exists()
            {
                had += 1;
                for (k, f) in [("back", "back"), ("card", "card")] {
                    let p = self.song_dir(id).join(f);
                    if !p.exists() {
                        if let Some(b) = r[k].as_str().and_then(&mut get) {
                            let _ = put(&p, &b);
                        }
                    }
                }
                continue;
            }
            let real = |x: &Song| {
                if x.original_title.is_empty() {
                    x.title.clone()
                } else {
                    x.original_title.clone()
                }
            };
            if base.is_none() {
                let mine = if was.is_empty() { s.title.clone() } else { was.clone() };
                if let Some(t) = self.songs.iter().find(|x| {
                    x.audio
                        .as_ref()
                        .and_then(|a| fs::metadata(a).ok())
                        .map_or(false, |m| m.len() == size)
                        && real(x) == mine
                }) {
                    same.insert(id.into(), t.id.clone());
                    had += 1;
                    continue;
                }
            }
            let mut was2 = was;
            if base.is_none() && self.songs.iter().any(|x| x.title == s.title) {
                let mut n = 2;
                while self.songs.iter().any(|x| x.title == format!("{} {n}", s.title)) {
                    n += 1
                }
                if was2.is_empty() {
                    was2 = s.title.clone()
                }
                let t = format!("{} {n}", s.title);
                text = text.replacen(&format!("title {}", s.title), &format!("title {t}"), 1);
                s.title = t
            }
            let src = r["from"].as_array().unwrap_or(&empty);
            let mut preview = 0.;
            let mut pack = String::new();
            let d = self.dir.join("songs").join(format!("{:016x}", hash(id)));
            for (j, x) in src.iter().enumerate() {
                let p = x[0].as_str().unwrap_or("").to_string();
                if j == 0 {
                    let seg: Vec<&str> = p.split('/').collect();
                    if seg.len() > 2 {
                        pack = seg[seg.len() - 3].into()
                    }
                }
                if let Some(b) = x[1].as_str().and_then(&mut get) {
                    let t = String::from_utf8_lossy(&b);
                    if preview == 0. {
                        preview = chart::preview_point(&t)
                    }
                    let _ = put(
                        &d.join("source").join(format!(
                            "{} {}",
                            j + 1,
                            safe_file(p.rsplit('/').next().unwrap_or("source.txt"))
                        )),
                        &b,
                    );
                }
            }
            for k in ["back", "card"] {
                if let Some(b) = r[k].as_str().and_then(&mut get) {
                    let _ = put(&d.join(k), &b);
                }
            }
            let r = put(&d.join("chart.txt"), text.as_bytes())
                .and_then(|_| audio.map_or(Ok(()), |a| put(&d.join("audio"), &a)))
                .and_then(|_| {
                    put(
                        &d.join("song.json"),
                        json!({ "id": id, "title": s.title, "preview": preview, "pack": pack, "was": was2 })
                            .to_string()
                            .as_bytes(),
                    )
                });
            r.map_err(|e| format!("Could not save songs: {e}"))?;
            if let Some(x) = Self::load_song(&d) {
                if let Some(b) = base {
                    let own = format!("built-in:{b}");
                    if let Some(h) = self.songs.iter_mut().find(|y| y.id == own).map(Arc::make_mut) {
                        h.charts.extend(x.charts)
                    }
                } else {
                    self.songs.push(x.into())
                }
            }
            songs += 1;
        }
        for x in book["pictures"].as_array().unwrap_or(&empty) {
            let Some(id) = x[0].as_str() else { continue };
            let p = self.song_dir(id).join("back");
            if !p.exists() {
                if let Some(b) = x[1].as_str().and_then(&mut get) {
                    let _ = put(&p, &b);
                }
            }
        }
        let id = |x: &str| same.get(x).cloned().unwrap_or(x.into());
        let mut sort = book["sorting"].clone();
        for k in ["star", "pin"] {
            if let Some(l) = sort[k].as_array_mut() {
                for x in l {
                    if let Some(s) = x.as_str() {
                        *x = id(s).into()
                    }
                }
            }
        }
        if let Some(w) = sort["where"].as_object() {
            sort["where"] = Value::Object(w.iter().map(|(k, v)| (id(k), v.clone())).collect())
        }
        if let Some(w) = sort["together"].as_object() {
            let new = |(k, v): (&String, &Value)| (id(k), json!([id(v[0].as_str().unwrap_or("")), v[1]]));
            sort["together"] = Value::Object(w.iter().map(new).collect())
        }
        self.settings.sorting(&sort);
        for (i, r) in book["skins"].as_array().unwrap_or(&empty).iter().enumerate() {
            say(format!("Skins, {}", i + 1));
            let Some(sid) = r["meta"]["id"].as_str() else { continue };
            let d = self.dir.join("skins").join(format!("{:016x}", hash(sid)));
            if fs::read(d.join("skin.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                .map_or(false, |v| v["v"] == 2)
            {
                continue;
            }
            let mut files = vec![];
            for (j, x) in r["files"].as_array().unwrap_or(&empty).iter().enumerate() {
                if let (Some(p), Some(b)) = (x[0].as_str(), x[1].as_str().and_then(&mut get)) {
                    let n = format!("{j:04}");
                    if put(&d.join(&n), &b).is_ok() {
                        files.push(json!([p, n]))
                    }
                }
            }
            let _ = put(
                &d.join("skin.json"),
                json!({ "v": 2, "meta": r["meta"], "files": files })
                    .to_string()
                    .as_bytes(),
            );
            skins += 1
        }
        if let Some(b) = book["best"].as_object() {
            for (k, v) in b {
                if let Some(v) = v.as_f64() {
                    let e = self.settings.best.entry(k.clone()).or_insert(0.);
                    if v > *e {
                        *e = v;
                        scores += 1
                    }
                }
            }
        }
        for r in book["runs"].as_array().unwrap_or(&empty) {
            let Some(k) = r["id"].as_str() else { continue };
            let base = k.trim_end_matches("|last").to_string();
            if let Some(x) = Record::read(&r["last"]) {
                let id = base.split("|m:").next().unwrap().to_string() + "|last";
                if self.run(&id).map_or(true, |o| x.at > o.at) {
                    self.put_run(id, x)
                }
            }
            if let Some(x) = Record::read(&r["osu"]) {
                let id = format!("{base}|osu");
                if self.run(&id).map_or(true, |o| x.osu > o.osu) {
                    self.put_run(id, x)
                }
            }
            if let Some(x) = Record::read(&r["best"]) {
                let id = base + "|best";
                if self.run(&id).map_or(true, |o| x.wife > o.wife) {
                    self.put_run(id, x)
                }
            }
        }
        let more = self.unpack_past(&book["history"]);
        if scores == 0 {
            scores = more
        }
        if book["settings"].is_object() {
            let v = self.settings.video.clone();
            self.settings.read(&book["settings"]);
            self.settings.video = v
        }
        self.tidy_sets();
        self.fill_osu();
        self.load_skins();
        self.save();
        let many = |n: usize, w: &str| (n > 0).then(|| format!("{n} {w}{}", if n == 1 { "" } else { "s" }));
        let did: Vec<String> = [
            many(songs, "song"),
            many(skins, "skin"),
            many(scores, "score"),
            book["settings"].is_object().then(|| "your settings".into()),
        ]
        .into_iter()
        .flatten()
        .collect();
        Ok(if did.is_empty() {
            "You have everything already.".into()
        } else {
            format!(
                "Loaded {}.{}",
                did.join(", "),
                if had > 0 {
                    format!(" {had} you already had.")
                } else {
                    String::new()
                }
            )
        })
    }

    /// Every folder, parents included.
    pub fn all_folders(&self) -> Vec<String> {
        let mut o = HashSet::new();
        for p in self
            .songs
            .iter()
            .map(|s| self.folder_of(s))
            .chain(self.settings.folders.iter().cloned())
        {
            let mut q = p.as_str();
            while !q.is_empty() {
                o.insert(q.to_string());
                q = q.rsplit_once('/').map_or("", |x| x.0)
            }
        }
        let mut l: Vec<String> = o.into_iter().collect();
        l.sort_by_key(|x| x.to_lowercase());
        l
    }
}
