//! Customize: the game keeps playing itself while you drag things about.
use super::*;
use crate::skin::{Skin, Slot, Slots, Spec};
use std::{cell::RefCell, collections::BTreeSet};

pub const PARTS: [(&str, &str, f32, f32); 7] = [
    ("lanes", "Lanes and notes", 20., 160.),
    ("combo", "Combo", 16., 120.),
    ("judge", "Hit name", 12., 80.),
    ("error", "Timing bar", 80., 600.),
    ("score", "Score", 14., 90.),
    ("health", "Health bar", 80., 600.),
    ("counts", "Hit counts", 12., 36.),
];
const COLORS: [(&str, &str); 4] = [
    ("color", "Notes"),
    ("hold", "Hold tails"),
    ("ring", "Rings"),
    ("bg", "Lane background"),
];
type Box4 = (f32, f32, f32, f32); // center and size
struct Drag {
    dx: f32,
    dy: f32,
    at: (f32, f32),
    from: (f32, f32),
    spin: bool,
}

/// Turns a point around another, clockwise in degrees.
fn around(x: f32, y: f32, b: &Box4, deg: f32) -> (f32, f32) {
    let (s, c) = deg.to_radians().sin_cos();
    let (dx, dy) = (x - b.0, y - b.1);
    (b.0 + dx * c - dy * s, b.1 + dx * s + dy * c)
}

/// Where the handle for turning sits: above the part, or below when there is no room.
fn knob(b: &Box4, deg: f32) -> ((f32, f32), f32) {
    let r = b.3 / 2. + 26.;
    let up = if b.1 - r < 10. { -1. } else { 1. };
    (around(b.0, b.1 - r * up, b, deg), up)
}

pub struct Edit {
    pub run: Run,
    /// It plays a small chart of our own, without music.
    demo: bool,
    pub(super) from: f64,
    pub(super) clock: Instant,
    pub selected: String,
    drag: Option<Drag>,
    past: Vec<(Look, f64)>,
    was: (Look, f64),
    left: bool,
    scroll: f32,
    scroll_to: f32,
    end: f32,
    chosen: BTreeSet<String>,
    all: bool,
    tint: Option<&'static str>,
    wheel: Option<Instant>,
    boxes: Vec<(&'static str, Box4)>,
    size: (f32, f32),
    for_: Option<(String, usize)>,
    base: Slots,
    sorted: Vec<(Spec, &'static str)>,
    thumbs: HashMap<String, Option<(u32, [f32; 6])>>,
    job: u64,
    pub first: Vec<u32>,
    reset: Option<Instant>,
}

fn part<'a>(l: &'a mut Look, id: &str) -> Option<&'a mut Place> {
    Some(match id {
        "combo" => &mut l.combo,
        "judge" => &mut l.judge,
        "error" => &mut l.error,
        "score" => &mut l.score,
        "health" => &mut l.health,
        "counts" => &mut l.counts,
        _ => return l.extras.get_mut(id),
    })
}

fn is_part(id: &str) -> bool {
    PARTS.iter().any(|p| p.0 == id) || matches!(id, "points" | "rating" | "kps" | "time")
}

fn color<'a>(l: &'a mut Look, id: &str) -> &'a mut [u8; 3] {
    match id {
        "color" => &mut l.color,
        "hold" => &mut l.hold,
        "ring" => &mut l.ring,
        _ => &mut l.lane_color,
    }
}

/// The jobs a section covers, and what kind of picture fits them.
fn jobs(id: &str, k: usize) -> (Vec<String>, &'static str) {
    let lanes = |l: &[&str]| {
        l.iter()
            .flat_map(|s| (0..k).map(move |c| format!("{s}{c}")))
            .collect::<Vec<_>>()
    };
    let one = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    match id {
        "notes" => (lanes(&["note"]), "note"),
        "heads" => (lanes(&["head"]), "note"),
        "bodies" => (lanes(&["body"]), "body"),
        "tails" => (lanes(&["tail"]), "tail"),
        "keys" => (lanes(&["key", "keyd"]), "key"),
        "left" | "right" | "bottom" | "hint" | "light" => (one(&[id]), "stage"),
        "flash" => (one(&["flashn", "flashl"]), "stage"),
        "snd" => (one(&["sndhit", "sndbreak"]), "sound"),
        "judge" => (
            one(&["hit300g", "hit300", "hit200", "hit100", "hit50", "hit0"]),
            "judge",
        ),
        "combo" => ((0..10).map(|i| format!("combo{i}")).collect(), "digits"),
        "score" => (
            (0..10)
                .map(|i| format!("score{i}"))
                .chain(one(&["score.", "score%"]))
                .collect(),
            "digits",
        ),
        _ => (vec![], ""),
    }
}

fn job_name(s: &str) -> String {
    for (p, n) in [
        ("keyd", "Pressed "),
        ("note", "Lane "),
        ("head", "Lane "),
        ("body", "Lane "),
        ("tail", "Lane "),
        ("key", "Lane "),
    ] {
        if let Some(c) = s.strip_prefix(p).and_then(|x| x.parse::<usize>().ok()) {
            return format!("{n}{}", c + 1);
        }
    }
    match s {
        "hit300g" => "Marvelous",
        "hit300" => "Perfect",
        "hit200" => "Great",
        "hit100" => "Good",
        "hit50" => "Bad",
        "hit0" => "Miss",
        "flashn" => "Note",
        "flashl" => "Hold",
        "sndhit" => "Hit",
        "sndbreak" => "Combo break",
        "left" => "Left",
        "right" => "Right",
        "bottom" => "Bottom",
        "hint" => "Hit line",
        "light" => "Light",
        x => x.trim_start_matches("combo").trim_start_matches("score"),
    }
    .to_string()
}

fn short(f: &str) -> String {
    let n = f.rsplit('/').next().unwrap();
    let n = n.rsplit_once('.').map_or(n, |x| x.0).trim_end_matches("@2x");
    let mut o = String::new();
    let mut deep = 0;
    for c in n.chars() {
        match c {
            '(' => deep += 1,
            ')' => deep = 0.max(deep - 1),
            c if deep == 0 => o.push(c),
            _ => {}
        }
    }
    o.replace(" 1x1", "").trim().to_string()
}

impl Edit {
    /// Another look came in, so there is nothing to undo.
    pub(super) fn start_over(&mut self, look: Look, speed: f64) {
        self.past.clear();
        self.was = (look, speed)
    }
}

impl Core {
    /// What you can move here, with its name and the sizes it can have.
    fn parts(&self) -> Vec<(&'static str, &'static str, f32, f32)> {
        match &self.target {
            Some(t) => super::target::parts(t.game),
            None => PARTS.to_vec(),
        }
    }

    fn sizes(&self, id: &str) -> (f32, f32) {
        self.parts()
            .iter()
            .find(|x| x.0 == id)
            .map_or((8., 90.), |x| (x.2, x.3))
    }

    /// Plays the chart you are on, or a small one of our own for another key count.
    pub(super) fn edit_run(&mut self, keys: usize) {
        let own = {
            let st = self.st();
            let chart = &st.songs[self.song].charts[st.settings.pick];
            (chart.keys == keys).then(|| self.chart_run())
        };
        let demo = own.is_none();
        let mut run = own.unwrap_or_else(|| super::peek::demo(keys, self.cfg().show_judges));
        let from = if run.end > 30. {
            20f64.max(run.start - 1.)
        } else {
            run.start - 1.
        };
        run.skip_to(from);
        let e = self.edit.as_mut().unwrap();
        (e.run, e.from, e.demo, e.clock) = (run, from, demo, Instant::now());
        e.boxes.clear()
    }

    fn chart_run(&self) -> Run {
        let st = self.st();
        let song = &st.songs[self.song];
        let mut run = Run::new(
            song,
            &song.charts[st.settings.pick],
            true,
            st.settings.rate,
            4,
            false,
            Mods::default(),
            7,
            &Extras::default(),
        );
        run.osu_on = st.settings.osu_acc;
        run.show = st.settings.show_judges.then_some(0.6);
        run
    }

    pub(super) fn customize(&mut self) {
        let st = self.st();
        let s = &st.songs[self.song];
        let c = &s.charts[st.settings.pick];
        if c.notes.is_empty() {
            self.message = "This chart is empty.".into();
            return;
        }
        let mut run = self.chart_run();
        let from = if run.end > 30. {
            20f64.max(run.start - 1.)
        } else {
            run.start - 1.
        };
        let now = self.music_at().filter(|_| self.going());
        let go = now
            .map(|t| t - st.settings.offset / 1000.)
            .filter(|t| *t > run.start - 3. && *t < run.end - 1.);
        run.skip_to(go.unwrap_or(from));
        let was = (st.settings.look.clone(), st.settings.speed);
        self.edit = Some(Box::new(Edit {
            run,
            demo: false,
            from,
            clock: Instant::now(),
            selected: "lanes".into(),
            drag: None,
            past: vec![],
            was,
            left: st.settings.panel.1,
            scroll: 0.,
            scroll_to: 0.,
            end: 0.,
            chosen: BTreeSet::new(),
            all: false,
            tint: None,
            wheel: None,
            boxes: vec![],
            size: (0., 0.),
            for_: None,
            base: Slots::new(),
            sorted: vec![],
            thumbs: HashMap::new(),
            job: 0,
            first: vec![],
            reset: None,
        }));
        self.popup = Popup::None;
        self.preview = false;
        self.typing = false;
        self.skin_query.clear();
        self.skin_typing = false;
        self.show_skin();
        self.scene = Scene::Edit;
        if self.cfg().menu_song && go.is_none() {
            self.audio.stop();
            self.music(Some(from))
        }
    }

    /// Scrolls the list of skins to the one in use. It has two beside each other, under the plain look.
    fn show_skin(&mut self) {
        let skin = &self.cfg().skin;
        let at = self.st().skins.iter().position(|s| s.id == *skin).map_or(0, |i| i + 1);
        self.skin_to = ((at / 2) as f32 - 2.).max(0.) * 44.
    }

    pub(super) fn customize_done(&mut self) {
        self.skin_typing = false;
        self.keep_edit();
        if let Some(e) = self.edit.take() {
            self.old_thumbs.extend(e.first)
        }
        self.save();
        let back = self.target.as_ref().map_or(false, |t| t.back);
        self.leave_target();
        self.show_pull(false);
        if back {
            return self.customize();
        }
        self.menu()
    }

    /// Remembers the last state for Undo, once a change is finished.
    pub(super) fn keep_edit(&mut self) {
        let now = (self.cfg().look.clone(), self.cfg().speed);
        let e = self.edit.as_mut().unwrap();
        if now != e.was {
            let old = std::mem::replace(&mut e.was, now);
            e.past.push(old);
            if e.past.len() > 100 {
                e.past.remove(0);
            }
            self.save()
        }
    }

    fn undo(&mut self) {
        self.keep_edit();
        let e = self.edit.as_mut().unwrap();
        let Some(x) = e.past.pop() else { return };
        e.was = x.clone();
        let s = self.set();
        let swap = s.look.slots != x.0.slots;
        s.look = x.0;
        s.speed = x.1;
        if swap {
            self.redress()
        }
        self.save()
    }
    pub(super) fn edit_key(&mut self, name: &str, _again: bool) {
        let ctrl = self.mods_down.0;
        let m = if self.mods_down.1 { 10. } else { 1. };
        if self.skin_typing {
            match name {
                "Escape" => self.skin_typing = false,
                "Backspace" => {
                    self.skin_query.pop();
                }
                _ => {}
            }
            return;
        }
        if name == "KeyZ" && ctrl {
            return self.undo();
        }
        if name == "Escape" {
            return self.customize_done();
        }
        let (dx, dy) = match name {
            "ArrowLeft" => (-m, 0.),
            "ArrowRight" => (m, 0.),
            "ArrowUp" => (0., -m),
            "ArrowDown" => (0., m),
            _ => return,
        };
        let e = self.edit.as_ref().unwrap();
        let (sel, (w, h)) = (e.selected.clone(), e.size);
        let u = &mut self.set().look;
        let up = if u.upscroll { -1. } else { 1. };
        let id = if in_lane(&sel) == 1 { "lanes" } else { &sel };
        if id == "lanes" {
            shift_lanes(u, (u.x + dx / w).clamp(0., 1.), w, h);
            u.line = (u.line - dy.signum() * dy.abs() * up).clamp(0., 60.)
        } else if let Some(p) = part(u, id) {
            p.x = (p.x + dx / w).clamp(0., 1.);
            p.y = (p.y + dy / h).clamp(0., 1.)
        } else {
            let z = h / 480.;
            let g = u.groups.entry(id.into()).or_default();
            if in_lane(id) == 0 {
                g.dx += dx / z
            }
            g.dy += dy * up / z
        }
        self.keep_edit()
    }

    /// The picked skin, when there is one.
    pub(super) fn my_skin(&self) -> Option<Arc<Skin>> {
        let id = &self.cfg().skin;
        self.st().skins.iter().find(|s| s.id == *id).cloned()
    }

    /// The buttons for the key counts. Gives the one that was clicked, unless it is on already.
    pub(super) fn pick_keys(&mut self, p: &mut Pen, x: f32, y: f32, w: f32, keys: usize) -> Option<usize> {
        self.ui
            .pick(p, x, y, w, &["4K", "5K", "6K", "7K"], keys - 4)
            .map(|i| i + 4)
            .filter(|k| *k != keys)
    }

    fn edit_box(&self, id: &str) -> Option<Box4> {
        let e = self.edit.as_ref().unwrap();
        let u = &self.cfg().look;
        let k = e.run.lanes.len();
        let skin = self
            .ready
            .as_ref()
            .filter(|r| r.0.key_count == k)
            .map(|r| r.0.setup.kind);
        let g = field::geo(u, k, skin, e.size.0, e.size.1);
        let (lift, tall) = self.lift(&g);
        let y = g.hit_y - lift;
        let lanes = (
            g.left + g.lane_width * k as f32 / 2.,
            if u.upscroll { e.size.1 - y } else { y },
            g.lane_width * k as f32,
            tall,
        );
        if id == "lanes" || in_lane(id) == 1 {
            return Some(lanes);
        }
        e.boxes.iter().rev().find(|b| b.0 == id).map(|b| b.1)
    }

    fn can_turn(&self, id: &str) -> bool {
        id != "lanes" && (self.target.is_none() || id == "judge")
    }

    fn angle(&self, id: &str) -> f32 {
        part(&mut self.cfg().look.clone(), id).map_or(0., |p| p.turn)
    }

    /// Turns the picked part so its handle points at the mouse. It catches on straight, 45 and 90 degrees.
    fn spin_to(&mut self, x: f32, y: f32) {
        let sel = self.edit.as_ref().unwrap().selected.clone();
        let Some(b) = self.edit_box(&sel) else { return };
        let up = knob(&b, 0.).1;
        let a = ((x - b.0) * up).atan2((b.1 - y) * up).to_degrees();
        let near = (a / 45.).round() * 45.;
        let a = if (a - near).abs() < 3. { near } else { a.round() };
        if let Some(p) = part(&mut self.set().look, &sel) {
            p.turn = if a <= -180. { 180. } else { a }
        }
    }

    /// How far above the line a skin's notes sit, and how tall they are.
    fn lift(&self, g: &field::Geo) -> (f32, f32) {
        // Etterna puts notes in the middle of the line
        if matches!(&self.target, Some(t) if t.game == crate::forge::To::Etterna) {
            return (0., g.lane_width);
        }
        match &self.ready {
            Some((r, _)) if self.cfg().look.skinned => {
                let s = &r.setup;
                let t = r.note_h * g.lane_width / (s.column + s.spacing);
                if s.kind == Kind::Sm {
                    (0., g.lane_width)
                } else {
                    (t / 2., t.max(12.))
                }
            }
            _ => (0., g.note_radius * 2. + 8.),
        }
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<String> {
        let e = self.edit.as_ref().unwrap();
        let inside = |id: &str| {
            self.edit_box(id).map_or(false, |b| {
                let (x, y) = around(x, y, &b, -self.angle(id));
                (x - b.0).abs() <= b.2 / 2. + 6. && (y - b.1).abs() <= b.3 / 2. + 6.
            })
        };
        let l = self.edit_box("lanes")?;
        for p in self.parts().iter().rev().filter(|p| p.0 != "lanes") {
            if inside(p.0) {
                return Some(p.0.into());
            }
        }
        if !is_part(&e.selected) && inside(&e.selected) {
            return Some(e.selected.clone());
        }
        for id in ["bottom", "left", "right"] {
            if (x - l.0).abs() > l.2 / 2. && inside(id) {
                return Some(id.into());
            }
        }
        ((x - l.0).abs() <= l.2 / 2.).then(|| "lanes".into())
    }

    fn drag_to(&mut self, x: f32, y: f32) {
        let e = self.edit.as_ref().unwrap();
        let Some(d) = &e.drag else { return };
        let ((w, h), at, from, k) = (e.size, d.at, d.from, e.run.lanes.len());
        let id = if in_lane(&e.selected) == 1 {
            "lanes".to_string()
        } else {
            e.selected.clone()
        };
        let lanes = self.edit_box("lanes").unwrap();
        let lift = self
            .lift(&field::geo(
                &self.cfg().look,
                k,
                self.ready.as_ref().map(|r| r.0.setup.kind),
                w,
                h,
            ))
            .0;
        let unit = self
            .ready
            .as_ref()
            .map_or(1., |r| lanes.2 / k as f32 / (r.0.setup.column + r.0.setup.spacing));
        let u = &mut self.set().look;
        let x = if (x - w / 2.).abs() < 10. { w / 2. } else { x };
        if id == "lanes" {
            let half = lanes.2 / 2.;
            let to = x.min((w - half).max(w / 2.)).max(half.min(w / 2.));
            shift_lanes(u, to / w, w, h);
            u.line = ((1. - (if u.upscroll { h - y } else { y } + lift) / h) * 100.)
                .round()
                .clamp(0., 60.)
        } else if let Some(p) = part(u, &id) {
            p.x = (x / w).clamp(0., 1.);
            p.y = (y / h).clamp(0., 1.)
        } else {
            let i = in_lane(&id);
            let z = if i > 0 { unit } else { h / 480. };
            let up = if u.upscroll { -1. } else { 1. };
            let g = u.groups.entry(id).or_default();
            if i == 0 {
                g.dx = (from.0 + (x - at.0).round() / z).clamp(-900., 900.)
            }
            let m = if i > 0 { 200. } else { 480. };
            g.dy = (from.1 + up * (y - at.1).round() / z).clamp(-m, m)
        }
    }

    fn resize_sel(&mut self, up: bool) {
        let sel = self.edit.as_ref().unwrap().selected.clone();
        if self.mods_down.1 && self.can_turn(&sel) {
            if let Some(p) = part(&mut self.set().look, &sel) {
                let a = p.turn + if up { 5. } else { -5. };
                p.turn = if a > 180. {
                    a - 360.
                } else if a <= -180. {
                    a + 360.
                } else {
                    a
                };
                self.edit.as_mut().unwrap().wheel = Some(Instant::now());
                return;
            }
        }
        let go = |v: f32, a: f32, b: f32| {
            (v * if up { 1.05 } else { 0.95 } + if up { 0.5 } else { -0.5 })
                .round()
                .clamp(a, b)
        };
        let (least, most) = self.sizes(&sel);
        let u = &mut self.set().look;
        if sel == "lanes" {
            u.lane = go(u.lane, 20., 160.)
        } else if let Some(p) = part(u, &sel) {
            p.size = go(p.size, least, most)
        } else if sel != "snd" {
            let v = go(u.group(&sel).size, 20., 250.);
            u.resize(&sel, v)
        }
        self.edit.as_mut().unwrap().wheel = Some(Instant::now())
    }

    /// Where the panel is and how wide. Its edge can be pulled, like the edge of a window.
    fn pull_panel(&mut self, full: f32, h: f32) -> (f32, f32) {
        const PULL: u64 = 70;
        let left = self.edit.as_ref().unwrap().left;
        let most = (full * 0.6).clamp(340., 900.);
        let mut wide = self.cfg().panel.0.min(most);
        let edge = if left { wide } else { full - wide };
        let near = self.ui.over(edge - 6., 0., 12., h) && self.edit.as_ref().unwrap().drag.is_none();
        if near && self.ui.pressed {
            self.ui.drag = Some(PULL);
            self.ui.pressed = false
        }
        let pulled = self.ui.drag == Some(PULL);
        if pulled {
            wide = if left { self.ui.x } else { full - self.ui.x }
                .round()
                .clamp(340., most);
            self.set().panel.0 = wide;
            if !self.ui.held {
                self.save()
            }
        }
        self.show_pull(near && self.ui.drag.is_none() || pulled && self.ui.held);
        (if left { 0. } else { full - wide }, wide)
    }

    fn show_pull(&mut self, on: bool) {
        if self.pulling != on {
            self.pulling = on;
            self.win.set_cursor(if on {
                winit::window::CursorIcon::EwResize
            } else {
                winit::window::CursorIcon::Default
            })
        }
    }

    pub(super) fn edit_screen(&mut self, p: &mut Pen, dt: f32) {
        let (full, h) = (p.width(), p.height());
        let (px, pw) = self.pull_panel(full, h);
        let mouse = (self.ui.x, self.ui.y);
        // another game gets its whole screen beside the panel, since things sit in all of its corners
        let small = self.target.as_ref().map(|_| {
            let wide = h * 16. / 9.;
            let scale = ((full - pw) / wide).min(1.);
            let x = if px > 0. { 0. } else { pw } + (full - pw - wide * scale) / 2.;
            (x, (h - h * scale) / 2., scale)
        });
        let w = if small.is_some() { h * 16. / 9. } else { full };
        if let Some((x, y, scale)) = small {
            p.rect(0., 0., full, h, PANEL);
            p.clip(x, y, w * scale, h * scale);
            p.place(x, y, scale);
            p.rect(0., 0., w, h, BLACK);
            self.ui.x = (mouse.0 - x) / scale;
            self.ui.y = (mouse.1 - y) / scale
        }
        self.edit_pictures();
        let auto = self
            .audio
            .playing()
            .then(|| self.audio.at(Instant::now(), self.cfg().rate))
            .flatten()
            .filter(|_| !self.edit.as_ref().unwrap().demo);
        let offset = self.cfg().offset / 1000.;
        let rate = self.cfg().rate;
        {
            let e = self.edit.as_mut().unwrap();
            e.size = (w, h);
            let mut t = auto.map_or(e.from + e.clock.elapsed().as_secs_f64() * rate, |t| t - offset);
            if t > e.run.end + 0.5 || t < e.run.now - 0.2 {
                let k = self.song;
                let _ = k;
                t = e.from;
                e.clock = Instant::now();
                e.run.rewind(e.from);
                if auto.is_some() {
                    let f = e.from;
                    self.audio.stop();
                    self.music(Some(f))
                }
            }
            let e = self.edit.as_mut().unwrap();
            e.run.rate = rate;
            e.run.update(t);
        }
        let still = !self.ui.held && self.ui.drag.is_none();
        self.target_tick(p, still);
        let boxes = RefCell::new(vec![]);
        let set = self.cfg().clone();
        if let Some(b) = self.back.filter(|_| set.back_play > 0) {
            b.cover(p, 0., 0., w, h, set.back_play as f32 / 100.)
        }
        {
            let e = self.edit.as_ref().unwrap();
            let own = self.ready.as_ref().map(|x| &*x.0);
            let around = self.target.as_ref().map(|t| (t.game, own));
            // the exported skin itself, or ours while it is still being made
            let view = self.target_view();
            let exported = view.is_some();
            let (skin, look) = match view {
                Some((ready, look)) => (Some(ready), look),
                None => (own, set.look.clone()),
            };
            field::draw(
                p,
                &field::Frame {
                    run: &e.run,
                    look: &look,
                    skin,
                    even: set.even_holds && !exported,
                    line_up: set.line_up && !exported,
                    speed: set.speed,
                    mine: set.mine,
                    hitboxes: set.boxes,
                    note_shape: self.art,
                    keys: None,
                    mini: false,
                    edit: true,
                    game: around,
                    boxes: Some(&boxes),
                },
                w,
                h,
            )
        }
        self.edit.as_mut().unwrap().boxes = boxes.into_inner();
        // the picked part gets an outline, and a line down the middle while it is centered
        let (sel, dragging) = {
            let e = self.edit.as_ref().unwrap();
            (e.selected.clone(), e.drag.is_some())
        };
        let gone = if sel == "lanes" {
            false
        } else if let Some(q) = part(&mut set.look.clone(), &sel) {
            !q.on
        } else {
            set.look.group(&sel).off
        };
        if !gone {
            if let Some(b) = self.edit_box(&sel) {
                let (x, y) = (b.0 - b.2 / 2., b.1 - b.3 / 2.);
                let a = self.angle(&sel);
                p.turned(b.0, b.1, a);
                p.outline(x - 1., y - 1., b.2 + 2., b.3 + 2., 0., 4., BLACK);
                p.outline(x, y, b.2, b.3, 0., 2., WHITE);
                p.straight();
                if is_part(&sel) && self.can_turn(&sel) {
                    let ((kx, ky), _) = knob(&b, a);
                    p.disc(kx, ky, 9., BLACK);
                    p.disc(kx, ky, 7., WHITE);
                    if self.edit.as_ref().unwrap().drag.as_ref().map_or(false, |d| d.spin) {
                        p.loud(&format!("{a:.0}°"), kx, ky - 24., 16., WHITE, Align::Center)
                    }
                }
                if dragging
                    && !self.edit.as_ref().unwrap().drag.as_ref().map_or(false, |d| d.spin)
                    && (b.0 - w / 2.).abs() < 1.
                {
                    p.rect(w / 2. - 0.5, 0., 1., h, SOFT)
                }
            }
        }
        let on_panel = !dragging
            && match small {
                Some(_) => !self.ui.over(0., 0., w, h),
                None => self.ui.over(px, 0., pw, h),
            };
        if dragging {
            let (x, y) = {
                let d = self.edit.as_ref().unwrap().drag.as_ref().unwrap();
                (self.ui.x + d.dx, self.ui.y + d.dy)
            };
            let spin = self.edit.as_ref().unwrap().drag.as_ref().unwrap().spin;
            if self.ui.held {
                if spin {
                    self.spin_to(self.ui.x, self.ui.y)
                } else {
                    self.drag_to(x, y)
                }
            } else {
                self.edit.as_mut().unwrap().drag = None;
                self.keep_edit()
            }
        } else if !on_panel && self.ui.drag.is_none() {
            let on_knob = is_part(&sel)
                && self.can_turn(&sel)
                && !gone
                && self.edit_box(&sel).map_or(false, |b| {
                    let ((kx, ky), _) = knob(&b, self.angle(&sel));
                    (self.ui.x - kx).hypot(self.ui.y - ky) < 15.
                });
            if self.ui.pressed && on_knob {
                self.edit.as_mut().unwrap().drag = Some(Drag {
                    dx: 0.,
                    dy: 0.,
                    at: (0., 0.),
                    from: (0., 0.),
                    spin: true,
                })
            } else if self.ui.pressed {
                if let Some(id) = self.hit_test(self.ui.x, self.ui.y) {
                    if let Some(b) = self.edit_box(&id) {
                        let g = set.look.group(&id);
                        let (x, y) = (self.ui.x, self.ui.y);
                        let e = self.edit.as_mut().unwrap();
                        if e.selected != id {
                            e.selected = id;
                            e.chosen.clear()
                        }
                        e.drag = Some(Drag {
                            dx: b.0 - x,
                            dy: b.1 - y,
                            at: (b.0, b.1),
                            from: (g.dx, g.dy),
                            spin: false,
                        })
                    }
                }
            }
            if self.ui.wheel != 0. {
                let up = self.ui.wheel > 0.;
                self.resize_sel(up)
            }
        }
        if self
            .edit
            .as_ref()
            .unwrap()
            .wheel
            .map_or(false, |t| t.elapsed() > Duration::from_millis(250))
        {
            self.edit.as_mut().unwrap().wheel = None;
            self.keep_edit()
        }
        if small.is_some() {
            p.unplace();
            p.unclip();
            (self.ui.x, self.ui.y) = mouse
        }
        p.fade = if dragging && small.is_none() { 0.12 } else { 1. };
        self.ui.off = dragging;
        self.edit_panel(p, px, pw, h, dt);
        self.ui.off = false;
        p.fade = 1.;
        if self.scene == Scene::Edit && self.ui.released && !dragging {
            self.keep_edit()
        }
    }

    fn edit_panel(&mut self, p: &mut Pen, px: f32, pw: f32, h: f32, dt: f32) {
        let set = self.cfg().clone();
        let u = set.look.clone();
        p.rect(px, 0., pw, h, PANEL);
        p.rect(if px > 0. { px } else { pw - 1. }, 0., 1., h, LINE);
        let (x, w) = (px + 16., pw - 32.);
        let half = (w - 8.) / 2.;
        if self.ui.button(p, x, 14., half, 44., "Done", true) {
            return self.customize_done();
        }
        let can = !self.edit.as_ref().unwrap().past.is_empty();
        if self.ui.button(
            p,
            x + half + 8.,
            14.,
            half,
            44.,
            if can { "Undo" } else { "Nothing to undo" },
            false,
        ) && can
        {
            self.undo()
        }
        let sure = self
            .edit
            .as_ref()
            .unwrap()
            .reset
            .map_or(false, |t| t.elapsed() < Duration::from_secs(3));
        if self.ui.button(
            p,
            x,
            66.,
            half,
            40.,
            if sure { "Really reset?" } else { "Reset look" },
            false,
        ) {
            if sure {
                let keys = self.edit.as_ref().unwrap().run.lanes.len();
                let game = self.target.as_ref().map(|t| t.game);
                let base = self
                    .my_skin()
                    .map_or(Look::default(), |s| crate::forge::first_look(self.st(), &s, keys, game));
                let swap = u.slots != base.slots;
                let s = self.set();
                s.look = base;
                if game.is_none() {
                    s.speed = 24.
                }
                if swap {
                    self.redress()
                }
                self.keep_edit();
                self.edit.as_mut().unwrap().reset = None
            } else {
                self.edit.as_mut().unwrap().reset = Some(Instant::now())
            }
        }
        if self.ui.button(p, x + half + 8., 66., half, 40., "Move panel", false) {
            let e = self.edit.as_mut().unwrap();
            e.left = !e.left;
            let left = e.left;
            self.set().panel.1 = left;
            self.save()
        }
        // the frame rate goes in the last few lines of the screen
        let foot = if self.my_skin().is_some() { 78. } else { 0. };
        let (top, view) = (118., h - 118. - foot);
        {
            let over = self.ui.over(px, top, pw, view);
            let d = self.ui.wheel;
            let inner = std::mem::take(&mut self.list_over);
            let e = self.edit.as_mut().unwrap();
            if over && !inner {
                e.scroll_to -= d
            }
            let end = (e.end - view).max(0.);
            e.scroll_to = e.scroll_to.clamp(0., end);
            e.scroll += (e.scroll_to - e.scroll) * (1. - (-dt * 18.).exp());
            if (e.scroll_to - e.scroll).abs() < 0.4 {
                e.scroll = e.scroll_to
            }
            e.scroll = e.scroll.clamp(0., end)
        }
        p.clip(px, top, pw, view);
        let was = (self.ui.x, self.ui.y);
        if self.ui.y < top || self.ui.y > top + view {
            self.ui.y = -9999.
        }
        let start = top - (self.edit.as_ref().unwrap().scroll * p.zoom).round() / p.zoom;
        let mut y = start;
        if self.target.is_some() {
            y = self.target_panel(p, x, y, w)
        } else {
            let keys = self.skin_keys();
            if let Some(k) = self.pick_keys(p, x, y, w, keys) {
                self.keep_edit();
                self.edit_run(k)
            }
            y += 50.;
            y = self.skin_picker(p, x, y, w, (px, px + pw))
        }
        let judges = set.show_judges;
        let hint = "Off: previews only hit Marvelous";
        if self.ui.toggle(p, x, y, w, "Show every judgment", hint, judges) {
            self.set().show_judges = !judges;
            let e = self.edit.as_mut().unwrap();
            let long = if e.demo { 0.4 } else { 0.6 };
            e.run.show = (!judges).then_some(long);
            e.run.rewind(e.run.now);
            self.save()
        }
        y += 60.;
        // parts
        p.text(
            "Drag to move, scroll to resize, pull the dot to turn.",
            x,
            y + 8.,
            14.,
            false,
            SOFT,
            Align::Left,
        );
        y += 24.;
        let k = self.edit.as_ref().unwrap().run.lanes.len();
        let game = self.target.as_ref().map(|t| t.game);
        let parts = self.parts();
        let mut l: Vec<(&str, &str)> = parts.iter().map(|p| (p.0, p.1)).collect();
        if u.skinned {
            l.extend(
                GROUPS
                    .iter()
                    .filter(|g| game.map_or(true, |game| super::target::has_group(game, g.0))),
            )
        }
        let sel = self.edit.as_ref().unwrap().selected.clone();
        if !l.iter().any(|x| x.0 == sel) {
            self.edit.as_mut().unwrap().selected = "lanes".into()
        }
        let across = ((w + 8.) / 180.).floor().clamp(2., 4.) as usize;
        let cell = (w - 8. * (across - 1) as f32) / across as f32;
        for (i, (id, name)) in l.iter().enumerate() {
            let (bx, by) = (x + (i % across) as f32 * (cell + 8.), y + (i / across) as f32 * 42.);
            let on = *id == sel;
            // osu! always shows the score
            let eye = *id != "lanes" && !(game == Some(crate::forge::To::Osu) && *id == "score");
            let bw = cell - if eye { 40. } else { 0. };
            let hit = self.ui.click(bx, by, bw, 36.);
            p.round(
                bx,
                by,
                bw,
                36.,
                6.,
                if on {
                    WHITE
                } else if self.ui.over(bx, by, bw, 36.) {
                    LINE
                } else {
                    MID
                },
            );
            let n = if u.skinned {
                let (j, cat) = jobs(id, k);
                if j.is_empty() {
                    0
                } else {
                    self.pool(cat, false).len()
                }
            } else {
                0
            };
            let ns = if n > 0 { n.to_string() } else { String::new() };
            let nw = p.text_width(&ns, 13., false);
            p.text_in(
                name,
                bx + 10.,
                by + 18.,
                bw - 20. - nw,
                14.5,
                on,
                if on { BLACK } else { WHITE },
            );
            p.text(
                &ns,
                bx + bw - 8.,
                by + 18.,
                13.,
                false,
                if on { grey(90) } else { SOFT },
                Align::Right,
            );
            if hit {
                let e = self.edit.as_mut().unwrap();
                if e.selected != *id {
                    e.selected = id.to_string();
                    e.chosen.clear();
                    e.tint = None
                }
            }
            if eye {
                let shown = part(&mut u.clone(), id).map_or(!u.group(id).off, |p| p.on);
                if self.icon(
                    p,
                    bx + bw + 4.,
                    by,
                    36.,
                    36.,
                    if shown { Icon::Eye } else { Icon::Shut },
                    false,
                    true,
                ) {
                    let q = &mut self.set().look;
                    if let Some(p) = part(q, id) {
                        p.on = !p.on
                    } else {
                        let g = q.groups.entry(id.to_string()).or_default();
                        g.off = !g.off
                    }
                    if *id == "snd" {
                        self.redress()
                    }
                    self.edit.as_mut().unwrap().selected = id.to_string();
                    self.keep_edit()
                }
            }
        }
        y += l.len().div_ceil(across) as f32 * 42. + 12.;
        // the picked part
        let sel = self.edit.as_ref().unwrap().selected.clone();
        let name = parts
            .iter()
            .find(|x| x.0 == sel)
            .map(|x| x.1)
            .or(GROUPS.iter().find(|x| x.0 == sel).map(|x| x.1))
            .unwrap_or("");
        p.rect(x, y, w, 1., LINE);
        y += 26.;
        p.text(name, x, y, 20., true, WHITE, Align::Left);
        y += 24.;
        if sel == "lanes" && game == Some(crate::forge::To::Etterna) {
            p.text(
                "Etterna sets the lanes itself.",
                x,
                y + 4.,
                14.,
                false,
                SOFT,
                Align::Left,
            );
            y += 30.
        } else if sel == "lanes" {
            if game.is_none() {
                if let Some(n) = self.ui.slider(
                    p,
                    51,
                    x,
                    y,
                    w,
                    "Scroll speed",
                    &format!("{:.0}", set.speed),
                    set.speed,
                    (10., 45., 1.),
                ) {
                    self.set().speed = n
                }
                y += 56.;
            }
            if let Some(n) = self.ui.slider(
                p,
                52,
                x,
                y,
                w,
                "Lane width",
                &format!("{:.0}", u.lane),
                u.lane as f64,
                (20., 160., 1.),
            ) {
                self.set().look.lane = n as f32
            }
            y += 56.;
            if let Some(n) = self.ui.slider(
                p,
                65,
                x,
                y,
                w,
                "Lane spacing, same note size",
                &format!("{:.0}", u.lane),
                u.lane as f64,
                (20., 160., 1.),
            ) {
                self.set().look.space(n as f32)
            }
            y += 56.;
            if !u.skinned {
                if let Some(n) = self.ui.slider(
                    p,
                    53,
                    x,
                    y,
                    w,
                    "Note size",
                    &format!("{:.0}%", u.note),
                    u.note as f64,
                    (40., 100., 1.),
                ) {
                    self.set().look.note = n as f32
                }
                y += 56.
            }
            if let Some(n) = self.ui.slider(
                p,
                54,
                x,
                y,
                w,
                "Hit line height",
                &format!("{:.0}%", u.line),
                u.line as f64,
                (0., 60., 1.),
            ) {
                self.set().look.line = n as f32
            }
            y += 58.;
            let mut l = COLORS.to_vec();
            if u.skinned {
                l = vec![COLORS[3]]
            }
            let open = self.edit.as_ref().unwrap().tint;
            for (id, name) in l {
                let c = *color(&mut u.clone(), id);
                let col = [c[0] as f32 / 255., c[1] as f32 / 255., c[2] as f32 / 255., 1.];
                let hit = self.ui.click(x, y, w, 36.);
                if self.ui.over(x, y, w, 36.) {
                    p.round(x - 6., y, w + 12., 36., 6., MID)
                }
                p.text(name, x, y + 18., 16., false, WHITE, Align::Left);
                p.round(x + w - 56., y + 4., 56., 28., 5., col);
                p.outline(x + w - 56., y + 4., 56., 28., 5., 1.5, grey(120));
                y += 40.;
                if hit {
                    self.edit.as_mut().unwrap().tint = if open == Some(id) { None } else { Some(id) }
                }
                if open == Some(id) {
                    let even = c[0] == c[1] && c[1] == c[2];
                    if let Some(n) = self.ui.slider(
                        p,
                        60,
                        x,
                        y,
                        w,
                        "Brightness",
                        &if even { format!("{}", c[0]) } else { "mixed".into() },
                        (c[0] as f64 + c[1] as f64 + c[2] as f64) / 3.,
                        (0., 255., 1.),
                    ) {
                        *color(&mut self.set().look, id) = [n as u8; 3]
                    }
                    y += 54.;
                    for (j, t) in ["Red", "Green", "Blue"].iter().enumerate() {
                        if let Some(n) = self.ui.slider(
                            p,
                            61 + j as u64,
                            x,
                            y,
                            w,
                            t,
                            &c[j].to_string(),
                            c[j] as f64,
                            (0., 255., 1.),
                        ) {
                            color(&mut self.set().look, id)[j] = n as u8
                        }
                        y += 50.
                    }
                    y += 6.
                }
            }
            y += 6.;
            let clear = 100. - u.lane_solid;
            let show = if clear >= 100. {
                "invisible".to_string()
            } else {
                format!("{clear:.0}%")
            };
            if let Some(n) = self.ui.slider(
                p,
                66,
                x,
                y,
                w,
                "Lane background see-through",
                &show,
                clear as f64,
                (0., 100., 1.),
            ) {
                self.set().look.lane_solid = 100. - n as f32
            }
            y += 60.;
            if self.ui.button(p, x, y, half, 42., "Center it", false) {
                let (w, h) = self.edit.as_ref().unwrap().size;
                shift_lanes(&mut self.set().look, 0.5, w, h)
            }
            // Quaver has its own setting for that
            let turns = game != Some(crate::forge::To::Quaver);
            let text = if u.upscroll { "Scroll down" } else { "Scroll up" };
            if turns && self.ui.button(p, x + half + 8., y, half, 42., text, false) {
                flip(&mut self.set().look)
            }
            y += 56.;
        } else if let Some(q) = part(&mut u.clone(), &sel) {
            let (least, most) = self.sizes(&sel);
            if let Some(n) = self.ui.slider(
                p,
                55,
                x,
                y,
                w,
                "Size",
                &format!("{:.0}", q.size),
                q.size as f64,
                (least as f64, most as f64, 1.),
            ) {
                part(&mut self.set().look, &sel).unwrap().size = n as f32
            }
            y += 56.;
            let turns = self.can_turn(&sel);
            if turns {
                if let Some(n) = self.ui.slider(
                    p,
                    58,
                    x,
                    y,
                    w,
                    "Rotation",
                    &format!("{:.0}°", q.turn),
                    q.turn as f64,
                    (-180., 180., 1.),
                ) {
                    part(&mut self.set().look, &sel).unwrap().turn = if n.abs() < 3. { 0. } else { n as f32 }
                }
                y += 58.;
            }
            if turns && self.ui.button(p, x + half + 8., y, half, 42., "Straighten", false) {
                part(&mut self.set().look, &sel).unwrap().turn = 0.
            }
            if self.ui.button(p, x, y, half, 42., "Center it", false) {
                let to = if (q.x - u.x).abs() < 0.2 { u.x } else { 0.5 };
                part(&mut self.set().look, &sel).unwrap().x = to
            }
            y += 56.;
        } else {
            let g = u.group(&sel);
            if sel != "snd" {
                if let Some(n) = self.ui.slider(
                    p,
                    56,
                    x,
                    y,
                    w,
                    "Size",
                    &format!("{:.0}%", g.size),
                    g.size as f64,
                    (20., 250., 1.),
                ) {
                    self.set().look.resize(&sel, n as f32)
                }
                y += 56.
            }
            if sel == "keys" {
                if let Some(n) = self.ui.slider(
                    p,
                    57,
                    x,
                    y,
                    w,
                    "Height",
                    &format!("{:.0}%", g.height),
                    g.height as f64,
                    (40., 200., 1.),
                ) {
                    self.set().look.groups.entry(sel.clone()).or_default().height = n as f32
                }
                y += 56.
            }
            if sel != "snd" {
                y += 2.;
                if self.ui.button(p, x, y, w, 42., "Put it back", false) {
                    self.set().look.groups.insert(
                        sel.clone(),
                        Group {
                            off: g.off,
                            ..Group::default()
                        },
                    );
                }
                y += 56.
            } else {
                p.text(
                    if g.off {
                        "Enable to hear assets from the skin."
                    } else {
                        "Disable to not hear assets from the skin."
                    },
                    x,
                    y + 6.,
                    14.,
                    false,
                    SOFT,
                    Align::Left,
                );
                y += 28.
            }
        }
        // its pictures
        let (list, cat) = jobs(&sel, k);
        if u.skinned && !list.is_empty() {
            {
                let e = self.edit.as_mut().unwrap();
                if !e.chosen.iter().any(|c| list.contains(c)) {
                    e.chosen = if list.len() == 1 || matches!(sel.as_str(), "notes" | "heads" | "bodies" | "tails") {
                        list.iter().cloned().collect()
                    } else {
                        [list[0].clone()].into()
                    }
                }
            }
            let chosen = self.edit.as_ref().unwrap().chosen.clone();
            let sound = cat == "sound";
            p.text(
                if sound { "Sounds in use" } else { "Pictures in use" },
                x,
                y + 8.,
                16.,
                true,
                WHITE,
                Align::Left,
            );
            y += 28.;
            let now: Vec<Option<Spec>> = list.iter().map(|s| self.in_use(s)).collect();
            let mut pick = None;
            y = self.tiles(
                p,
                x,
                y,
                w,
                sound,
                &list
                    .iter()
                    .zip(&now)
                    .map(|(s, f)| (f.clone(), job_name(s), chosen.contains(s)))
                    .collect::<Vec<_>>(),
                &mut pick,
            );
            if let Some(i) = pick {
                let many = self.mods_down.0 || self.mods_down.1;
                let e = self.edit.as_mut().unwrap();
                if many {
                    if !e.chosen.remove(&list[i]) {
                        e.chosen.insert(list[i].clone());
                    }
                } else {
                    e.chosen = [list[i].clone()].into()
                }
            }
            if self.ui.button(p, x, y, half, 40., "Select all", false) {
                self.edit.as_mut().unwrap().chosen = list.iter().cloned().collect()
            }
            if self.ui.button(p, x + half + 8., y, half, 40., "Use nothing", false) {
                self.swap(Some(serde_json::json!({ "off": true })))
            }
            y += 48.;
            if self.ui.button(p, x, y, half, 40., "Skin's own", false) {
                self.swap(None)
            }
            if !sound && self.ui.button(p, x + half + 8., y, half, 40., "Use my picture", false) {
                self.ask_picture()
            }
            y += 58.;
            let all = self.edit.as_ref().unwrap().all;
            let pool = self.pool(cat, all);
            p.text(
                &format!(
                    "Swap for: {} {}{}",
                    pool.len(),
                    if sound { "sound" } else { "picture" },
                    if pool.len() == 1 { "" } else { "s" }
                ),
                x,
                y + 8.,
                16.,
                true,
                WHITE,
                Align::Left,
            );
            y += 28.;
            let cur: Vec<String> = list
                .iter()
                .zip(&now)
                .filter(|(s, _)| chosen.contains(*s))
                .filter_map(|(_, f)| f.as_ref().map(|f| f.key()))
                .collect();
            let mut pick = None;
            y = self.tiles(
                p,
                x,
                y,
                w,
                sound,
                &pool
                    .iter()
                    .enumerate()
                    .map(|(i, f)| {
                        (
                            Some(f.clone()),
                            format!("{}. {}", i + 1, short(&f.file)),
                            cur.contains(&f.key()),
                        )
                    })
                    .collect::<Vec<_>>(),
                &mut pick,
            );
            if let Some(i) = pick {
                let f = pool[i].text();
                self.swap(Some(serde_json::json!({ "file": f })))
            }
            if !sound {
                if self.ui.button(
                    p,
                    x,
                    y,
                    w,
                    40.,
                    if all {
                        "Only matching pictures"
                    } else {
                        "Show every picture"
                    },
                    false,
                ) {
                    let e = self.edit.as_mut().unwrap();
                    e.all = !e.all
                }
                y += 54.
            }
        }
        p.unclip();
        self.ui.x = was.0;
        self.ui.y = was.1;
        if let Some(e) = &mut self.edit {
            e.end = y - start + 16.
        }
        if foot > 0. {
            let fy = h - foot;
            p.rect(px, fy, pw, foot, PANEL);
            p.rect(px, fy, pw, 1., LINE);
            if self.target.is_some() {
                self.target_buttons(p, x, fy + 10., w)
            } else if self.ui.button(p, x, fy + 10., w, 40., "Export", true) {
                self.export_from_here()
            }
        }
    }

    /// The skin you use: one back, one on, or any from the list. Gives back where it ends.
    fn skin_picker(&mut self, p: &mut Pen, x: f32, mut y: f32, w: f32, clear: (f32, f32)) -> f32 {
        let set = self.cfg().clone();
        let count = self.st().skins.len() + 1;
        let at = self
            .st()
            .skins
            .iter()
            .position(|s| s.id == set.skin)
            .map_or(0, |i| i + 1);
        // the plain look comes first
        let skin = |st: &Store, i: usize| match i.checked_sub(1) {
            Some(i) => (st.skins[i].id.clone(), st.skins[i].name.clone()),
            None => (String::new(), "Plain".to_string()),
        };
        p.text("Skin", x, y + 10., 15., false, SOFT, Align::Left);
        p.text(
            &format!("{} of {}", at + 1, count),
            x + w,
            y + 10.,
            14.,
            false,
            SOFT,
            Align::Right,
        );
        y += 24.;
        let mut to = None;
        if self.icon(p, x, y, 44., 42., Icon::Left, false, true) {
            to = Some((at + count - 1) % count)
        }
        if count > 1 && !self.ui.off {
            for (bx, i) in [(x, at + count - 1), (x + w - 44., at + 1)] {
                if self.ui.over(bx, y, 44., 42.) {
                    self.peek_at(&skin(self.st(), i % count).0, clear.0, clear.1)
                }
            }
        }
        if self.icon(p, x + w - 44., y, 44., 42., Icon::Right, false, true) {
            to = Some((at + 1) % count)
        }
        let name = skin(self.st(), at).1;
        let tw = p.text_width(&name, 17., true);
        if tw < w - 104. {
            p.text(&name, x + w / 2., y + 21., 17., true, WHITE, Align::Center)
        } else {
            p.text_in(&name, x + 52., y + 21., w - 104., 17., true, WHITE)
        }
        if let Some(i) = to {
            self.keep_edit();
            self.set().skin = skin(self.st(), i).0;
            self.skin_query.clear();
            self.show_skin();
            self.save()
        }
        y += 52.;
        let high = 48. + (count.div_ceil(2) as f32 * 44. - 6.).min(214.);
        if let Some(id) = self.skin_list(p, x, y, w - 8., high, 2, &set.skin, false, clear) {
            if id != set.skin {
                self.keep_edit();
                self.set().skin = id;
                self.save()
            }
        }
        y += high + 14.;
        y
    }

    fn tiles(
        &mut self,
        p: &mut Pen,
        x: f32,
        mut y: f32,
        w: f32,
        sound: bool,
        l: &[(Option<Spec>, String, bool)],
        pick: &mut Option<usize>,
    ) -> f32 {
        let n = if sound { 2 } else { 4 };
        let tw = (w - 8. * (n - 1) as f32) / n as f32;
        let th = if sound { 40. } else { tw + 22. };
        let h = p.height();
        for (i, (f, name, on)) in l.iter().enumerate() {
            let bx = x + (i % n) as f32 * (tw + 8.);
            let by = y + (i / n) as f32 * (th + 8.);
            if by > h || by + th < 0. {
                continue;
            }
            if self.ui.click(bx, by, tw, th) {
                *pick = Some(i)
            }
            p.round(
                bx,
                by,
                tw,
                th,
                6.,
                if self.ui.over(bx, by, tw, th) { LINE } else { MID },
            );
            if *on {
                p.outline(bx, by, tw, th, 6., 2., WHITE)
            }
            p.text_in(
                name,
                bx + 6.,
                by + th - 13.,
                tw - 12.,
                12.,
                false,
                if *on { WHITE } else { SOFT },
            );
            if sound {
                continue;
            }
            if let Some(Some((tex, [a, b, u0, v0, u1, v1]))) = f
                .as_ref()
                .and_then(|f| self.edit.as_ref().unwrap().thumbs.get(&f.key()))
                .copied()
            {
                let cut = if b > a * 4. { a * 1.5 / b } else { 1. };
                let b2 = b * cut;
                let z = ((tw - 10.) / a).min((tw - 10.) / b2).min(3.);
                let (iw, ih) = (a * z, b2 * z);
                p.picture(
                    tex,
                    bx + (tw - iw) / 2.,
                    by + 5. + (tw - 10. - ih) / 2.,
                    iw,
                    ih,
                    Put {
                        texture_area: {
                            let (m, r) = ((v0 + v1) / 2., (v1 - v0) * cut / 2.);
                            [u0, m - r, u1, m + r]
                        },
                        color: WHITE,
                        light: false,
                        tile: false,
                        joins: false,
                    },
                )
            } else if f.is_none() {
                p.text(
                    "Empty",
                    bx + tw / 2.,
                    by + tw / 2.,
                    13.,
                    false,
                    grey(110),
                    Align::Center,
                )
            }
        }
        y += l.len().div_ceil(n) as f32 * (th + 8.) + 6.;
        y
    }

    fn in_use(&self, s: &str) -> Option<Spec> {
        let e = &self.cfg().look.slots.get(s).cloned().unwrap_or_default();
        if e["off"].as_bool().unwrap_or(false) {
            return None;
        }
        if let Some(f) = e["file"].as_str() {
            return Some(Spec::parse(f));
        }
        match self.edit.as_ref()?.base.get(s)? {
            Slot::Has(l) => l.first().cloned(),
            _ => None,
        }
    }

    /// Every picture that could go in a section. Sharp and plain copies of one picture count once.
    fn pool(&self, cat: &str, all: bool) -> Vec<Spec> {
        self.edit
            .as_ref()
            .unwrap()
            .sorted
            .iter()
            .filter(|(_, c)| {
                if cat == "sound" {
                    *c == "sound"
                } else if all {
                    *c != "sound"
                } else {
                    *c == cat || *c == "mine"
                }
            })
            .map(|x| x.0.clone())
            .collect()
    }

    fn swap(&mut self, to: Option<serde_json::Value>) {
        let l = self.edit.as_ref().unwrap().chosen.clone();
        let u = &mut self.set().look;
        for s in l {
            match &to {
                Some(v) => {
                    u.slots.insert(s, v.clone());
                }
                None => {
                    u.slots.remove(&s);
                }
            }
        }
        self.keep_edit();
        self.redress()
    }

    /// Sorts the skin's pictures and loads small ones for the picker, beside the game.
    fn edit_pictures(&mut self) {
        let k = self.edit.as_ref().unwrap().run.lanes.len();
        let key = Some((self.cfg().skin.clone(), k));
        if self.edit.as_ref().unwrap().for_ == key {
            return;
        }
        let skin = self.my_skin();
        if self.edit.as_ref().unwrap().for_.is_some() {
            let now = (self.cfg().look.clone(), self.cfg().speed);
            let e = self.edit.as_mut().unwrap();
            e.past.clear();
            e.was = now
        }
        let e = self.edit.as_mut().unwrap();
        e.for_ = key;
        e.job += 1;
        e.chosen.clear();
        self.old_thumbs.append(&mut e.first);
        e.thumbs.clear();
        e.sorted.clear();
        e.base = Slots::new();
        let Some(s) = skin else { return };
        e.base = s.slots(k);
        e.sorted = s.sorted(k, &e.base);
        let want: Vec<Spec> = e
            .sorted
            .iter()
            .filter(|x| x.1 != "sound")
            .map(|x| x.0.clone())
            .chain(
                e.base
                    .iter()
                    .filter(|x| !x.0.starts_with("snd"))
                    .filter_map(|x| x.1.has())
                    .map(|l| l[0].clone()),
            )
            .collect();
        let (tx, job) = (self.news.0.clone(), self.edit.as_ref().unwrap().job);
        std::thread::spawn(move || {
            let mut seen = HashSet::new();
            for f in want {
                let key = f.key();
                if !seen.insert(key.clone()) {
                    continue;
                }
                if tx.send(News::Thumb(job, key, skin::thumb(&s, &f))).is_err() {
                    return;
                }
            }
        });
    }
    pub(super) fn thumb(&mut self, p: &mut Pen, job: u64, key: String, t: Option<(skin::Image, [f32; 6])>) {
        let Some(e) = self.edit.as_mut().filter(|e| e.job == job) else {
            return;
        };
        let v = t.map(|(i, b)| {
            let id = p.add_pictures(vec![i]);
            e.first.push(id);
            (id, b)
        });
        e.thumbs.insert(key, v);
    }

    fn ask_picture(&self) {
        #[cfg(windows)]
        {
            let tx = self.news.0.clone();
            std::thread::spawn(move || {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter("Picture", &["png", "jpg", "jpeg"])
                    .pick_file()
                {
                    let _ = tx.send(News::Mine(p));
                }
            });
        }
    }

    /// Your own picture joins the skin's files, then goes where you picked.
    pub(super) fn my_picture(&mut self, f: &std::path::Path) {
        if self.edit.is_none() {
            return;
        }
        let Some(s) = self.my_skin() else { return };
        let sel = self.edit.as_ref().unwrap().selected.clone();
        let (l, cat) = jobs(&sel, 4);
        if l.is_empty() || cat == "sound" {
            return;
        }
        let spec = match s.add_picture(f) {
            Ok(x) => x,
            Err(e) => {
                self.edit_say(e);
                return;
            }
        };
        let id = s.id.clone();
        if let Some(n) = Skin::open(s.dir.clone()) {
            let l = &mut self.store.as_mut().unwrap().skins;
            if let Some(q) = l.iter_mut().find(|q| q.id == id) {
                *q = Arc::new(n)
            }
        }
        let e = self.edit.as_mut().unwrap();
        let keep = e.chosen.clone();
        let past = std::mem::take(&mut e.past);
        e.for_ = None;
        self.edit_pictures();
        let e = self.edit.as_mut().unwrap();
        e.chosen = keep;
        e.past = past;
        self.swap(Some(serde_json::json!({ "file": spec.text() })))
    }

    fn edit_say(&mut self, t: String) {
        eprintln!("{t}");
        self.message = t
    }
    pub(super) fn edit_script(&mut self, a: &str) {
        let e = self.edit.as_mut().unwrap();
        e.selected = a.into();
        e.chosen.clear()
    }
    pub(super) fn edit_scroll(&mut self, v: f32) {
        self.edit.as_mut().unwrap().scroll_to = v
    }
}

/// Moves the lanes sideways, and whatever sits on them comes along.
fn shift_lanes(u: &mut Look, x: f32, w: f32, h: f32) {
    let half = if u.skinned { u.lane * h / 480. } else { u.lane } * 2.;
    let (d, old) = (x - u.x, u.x);
    for q in [
        &mut u.combo,
        &mut u.judge,
        &mut u.error,
        &mut u.score,
        &mut u.health,
        &mut u.counts,
    ] {
        if ((q.x - old) * w).abs() <= half {
            q.x = (q.x + d).clamp(0., 1.)
        }
    }
    u.x = x
}
pub(super) fn flip(l: &mut Look) {
    let x = l.x;
    for q in [&mut l.combo, &mut l.judge, &mut l.error] {
        if (q.x - x).abs() < 0.15 {
            q.y = 1. - q.y
        }
    }
    l.upscroll = !l.upscroll
}
