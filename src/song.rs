//! The song editor. Notes are never changed in place: every edit makes a new list, so undo is just the old list.
use super::*;
use crate::chart::{seg_at, Chart, Note, Tempo};

pub const SNAPS: [usize; 6] = [1, 2, 3, 4, 6, 8];
const MAP: f32 = 54.; // width of the overview strip
const PANEL_W: f32 = 296.;
type Key = (u64, usize);

fn key(n: &Note) -> Key {
    (n.time.to_bits(), n.lane)
}

fn order(mut l: Vec<Note>) -> Vec<Note> {
    l.sort_by(|a, b| a.time.total_cmp(&b.time).then(a.lane.cmp(&b.lane)));
    l
}

fn last(n: &Note) -> f64 {
    if n.end > 0. {
        n.end
    } else {
        n.time
    }
}

/// New notes win over what they land on.
pub fn merge(old: &[Note], fresh: &[Note]) -> Vec<Note> {
    let mut l: Vec<Note> = old
        .iter()
        .filter(|n| {
            !fresh
                .iter()
                .any(|f| f.lane == n.lane && n.time <= last(f) + 0.002 && last(n) >= f.time - 0.002)
        })
        .copied()
        .collect();
    l.extend(fresh);
    order(l)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Draw,
    Select,
    Erase,
}

struct Act {
    tool: Tool,
    before: Vec<Note>,
    map: bool,
    fresh: Option<Note>,
    tail: Option<Note>,
    moving: Vec<Note>,
    anchor: f64,
    from: f64,
    lane: i64,
    boxed: Option<(f32, f64)>,
    base: HashSet<Key>,
    done: bool,
}

struct Held {
    rec: Option<f64>,
    note: Option<Note>,
}

pub struct Compose {
    pub song: usize,
    pub chart: usize,
    pub keys: usize,
    pub notes: Vec<Note>,
    pub tempo: Vec<Tempo>,
    own_tempo: bool,
    own_song: bool,
    pub selected: HashSet<Key>,
    past: Vec<Vec<Note>>,
    future: Vec<Vec<Note>>,
    pub snap: usize,
    pub tool: Tool,
    pub cursor: f64,
    pub playing: bool,
    /// Pixels for a second.
    zoom: f64,
    /// The space between notes, compared to playing.
    share: f64,
    /// How big everything is drawn: lanes, notes and the space between them.
    size: f64,
    rate: f64,
    tick: bool,
    metro: bool,
    held: HashMap<usize, Held>,
    wave: Vec<f32>,
    pub length: f64,
    taps: Vec<f64>,
    drag: Option<Act>,
    hover: Option<(usize, f64)>,
    clip: Vec<Note>,
    dirty: Option<Instant>,
    pub message: String,
    scroll: f32,
    scroll_to: f32,
    end: f32,
    names: [String; 3],
    help: bool,
}

struct G {
    lanes: usize,
    lane_width: f32,
    left: f32,
    line: f32,
    radius: f32,
    height: f32,
}

impl Compose {
    fn seg(&self, t: f64) -> usize {
        seg_at(&self.tempo, t)
    }

    pub fn snap_t(&self, t: f64) -> f64 {
        let i = self.seg(t);
        let Tempo { at: s, bpm: b, beat: p } = self.tempo[i];
        let n = self.snap as f64;
        let v = s + ((((t - s) * b / 60. + p) * n + 0.5).floor() / n - p) * 60. / b;
        let next = self.tempo.get(i + 1).map_or(f64::INFINITY, |x| x.at);
        (if i > 0 && v < s {
            s
        } else if v > next {
            next
        } else {
            v
        })
        .max(0.)
    }

    fn step(&self, t: f64) -> f64 {
        60. / self.tempo[self.seg(t)].bpm / self.snap as f64
    }

    fn apply(&mut self, notes: Vec<Note>, sel: HashSet<Key>, before: Vec<Note>) {
        self.past.push(before);
        if self.past.len() > 300 {
            self.past.remove(0);
        }
        self.future.clear();
        self.notes = notes;
        self.selected = sel;
        self.changed()
    }

    fn changed(&mut self) {
        self.dirty = Some(Instant::now());
        self.message = "Saving".into()
    }

    pub fn undo(&mut self, forward: bool) {
        let (a, b) = if forward {
            (&mut self.future, &mut self.past)
        } else {
            (&mut self.past, &mut self.future)
        };
        let Some(x) = a.pop() else { return };
        b.push(std::mem::replace(&mut self.notes, x));
        self.selected.clear();
        self.changed()
    }

    fn seek(&mut self, t: f64) {
        self.cursor = t.clamp(0., self.length);
        if !self.playing {
            let l: Vec<usize> = self.held.keys().copied().collect();
            for c in l {
                self.stretch(c)
            }
        }
    }

    /// One step up or down the grid, stopping at tempo changes.
    fn nudge(&mut self, d: f64) {
        let l = self.step(self.cursor + if d < 0. { -1e-4 } else { 1e-4 });
        let next = self.tempo.get(self.seg(self.cursor) + 1).map(|x| x.at);
        if d > 0. && next.map_or(false, |n| n <= self.cursor + l + 1e-6) {
            return self.seek(next.unwrap());
        }
        let t = self.snap_t(self.cursor + d * l);
        let to = if d < 0. && t > self.cursor - 1e-4 {
            self.cursor - l
        } else {
            t
        };
        self.seek(to)
    }

    /// Hold a lane key and move forward to pull the note into a hold.
    fn stretch(&mut self, c: usize) {
        let cur = self.cursor;
        let Some(n) = self.held.get(&c).and_then(|h| h.note) else {
            return;
        };
        if self.held[&c].rec.is_some() {
            return;
        }
        let f = Note {
            end: if cur > n.time + 0.01 { cur } else { 0. },
            ..n
        };
        let rest: Vec<Note> = self.notes.iter().filter(|x| **x != n).copied().collect();
        self.notes = merge(&rest, &[f]);
        self.held.get_mut(&c).unwrap().note = Some(f);
        self.changed()
    }

    /// A lane key went down: writes a note at the line, or takes away the one that is there.
    pub fn lane_down(&mut self, c: usize, at: Option<f64>) {
        if self.held.contains_key(&c) || c >= self.keys {
            return;
        }
        let before = self.notes.clone();
        if let Some(t) = at {
            let n = Note {
                time: self.snap_t(t),
                lane: c,
                end: 0.,
            };
            self.held.insert(
                c,
                Held {
                    rec: Some(t),
                    note: Some(n),
                },
            );
            return self.apply(merge(&before, &[n]), HashSet::new(), before);
        }
        let cur = self.cursor;
        let hit = self
            .notes
            .iter()
            .find(|n| n.lane == c && (n.time - cur).abs() < 0.002)
            .or(self
                .notes
                .iter()
                .find(|n| n.lane == c && n.end > 0. && n.time < cur && n.end > cur - 0.002))
            .copied();
        if let Some(h) = hit {
            self.held.insert(c, Held { rec: None, note: None });
            let l = self.notes.iter().filter(|n| **n != h).copied().collect();
            self.apply(l, HashSet::new(), before)
        } else {
            let n = Note {
                time: cur,
                lane: c,
                end: 0.,
            };
            self.held.insert(
                c,
                Held {
                    rec: None,
                    note: Some(n),
                },
            );
            self.apply(merge(&before, &[n]), HashSet::new(), before)
        }
    }

    pub fn lane_up(&mut self, c: usize, at: Option<f64>) {
        let Some(h) = self.held.remove(&c) else { return };
        let (Some(from), Some(n), Some(t)) = (h.rec, h.note, at) else {
            return;
        };
        if t - from > 0.22 && self.notes.contains(&n) {
            let e = self.snap_t(t);
            if e > n.time {
                let rest: Vec<Note> = self.notes.iter().filter(|x| **x != n).copied().collect();
                self.notes = merge(&rest, &[Note { end: e, ..n }]);
                self.changed()
            }
        }
    }

    fn picked(&self) -> Vec<Note> {
        self.notes
            .iter()
            .filter(|n| self.selected.contains(&key(n)))
            .copied()
            .collect()
    }

    fn unpicked(&self) -> Vec<Note> {
        self.notes
            .iter()
            .filter(|n| !self.selected.contains(&key(n)))
            .copied()
            .collect()
    }

    pub fn all(&mut self) {
        self.selected = self.notes.iter().map(key).collect()
    }

    pub fn copy(&mut self) {
        let l = self.picked();
        if l.is_empty() {
            return;
        }
        let t = l[0].time;
        self.clip = l
            .iter()
            .map(|n| Note {
                time: n.time - t,
                lane: n.lane,
                end: if n.end > 0. { n.end - t } else { 0. },
            })
            .collect();
        self.message = format!("Copied {}. Move the line and paste.", l.len())
    }

    pub fn remove(&mut self) {
        if !self.selected.is_empty() {
            let (l, b) = (self.unpicked(), self.notes.clone());
            self.apply(l, HashSet::new(), b)
        }
    }

    pub fn paste(&mut self) {
        let at = if self.playing {
            self.snap_t(self.cursor)
        } else {
            self.cursor
        };
        let f: Vec<Note> = self
            .clip
            .iter()
            .filter(|n| n.lane < self.keys && at + n.time <= self.length)
            .map(|n| Note {
                time: at + n.time,
                lane: n.lane,
                end: if n.end > 0. { at + n.end } else { 0. },
            })
            .collect();
        if !f.is_empty() {
            let b = self.notes.clone();
            self.apply(merge(&b, &f), f.iter().map(key).collect(), b)
        }
    }

    pub fn mirror(&mut self) {
        if self.selected.is_empty() {
            return;
        }
        let k = self.keys;
        let f: Vec<Note> = self
            .picked()
            .into_iter()
            .map(|n| Note {
                lane: k - 1 - n.lane,
                ..n
            })
            .collect();
        let b = self.notes.clone();
        self.apply(merge(&self.unpicked(), &f), f.iter().map(key).collect(), b)
    }

    /// Changes the tempo the line is in.
    fn timing(&mut self, bpm: f64, first: f64) -> bool {
        if !(20. ..=600.).contains(&bpm) || !first.is_finite() {
            return false;
        }
        let i = self.seg(self.cursor);
        if (i > 0 && first <= self.tempo[i - 1].at) || self.tempo.get(i + 1).map_or(false, |n| first >= n.at) {
            self.message = "That would run into the next tempo change.".into();
            return false;
        }
        self.tempo[i].at = first;
        self.tempo[i].bpm = bpm;
        self.changed();
        true
    }

    fn cut(&mut self) {
        let i = self.seg(self.cursor);
        if self.cursor <= 0. {
            self.message = "Move the line to where the tempo changes first.".into();
            return;
        }
        if (self.tempo[i].at - self.cursor).abs() < 0.002 {
            self.message = "There is a tempo change here already.".into();
            return;
        }
        let b = self.tempo[i].bpm;
        self.tempo.insert(
            i + 1,
            Tempo {
                at: self.cursor,
                bpm: b,
                beat: 0.,
            },
        );
        self.changed();
        self.message = "Now set the new BPM.".into()
    }

    /// Works out the tempo from your taps.
    fn tap(&mut self, t: f64) {
        self.taps.push(t);
        let n = self.taps.len();
        if n < 8 {
            self.message = format!("{} more tap{}", 8 - n, if n == 7 { "" } else { "s" });
            return;
        }
        let mi = (n - 1) as f64 / 2.;
        let mt = self.taps.iter().sum::<f64>() / n as f64;
        let l = self
            .taps
            .iter()
            .enumerate()
            .map(|(i, t)| (i as f64 - mi) * (t - mt))
            .sum::<f64>()
            / (0..n).map(|i| (i as f64 - mi).powi(2)).sum::<f64>();
        let b = 60. / l;
        let first = if self.tempo.len() > 1 {
            self.tempo[self.seg(self.cursor)].at
        } else {
            (mt - mi * l).rem_euclid(l)
        };
        if self.timing((b * 100.).round() / 100., (first * 1e4).round() / 1e4) {
            self.message = format!("{b:.1} BPM from {n} taps")
        }
    }

    fn geo(&self, w: f32, h: f32) -> G {
        let k = self.keys;
        let wide = w - PANEL_W - MAP;
        let lw = Self::lane(wide, k) * self.size as f32;
        G {
            lanes: k,
            lane_width: lw,
            left: PANEL_W + (wide - lw * k as f32) / 2.,
            line: h * 0.8,
            radius: lw / 2. - 3.,
            height: h,
        }
    }

    /// How wide a lane is at 100%, with this much room.
    fn lane(room: f32, keys: usize) -> f32 {
        ((room - 24.) / keys as f32).min(72.)
    }

    /// How far it zooms in until the lanes fill the room. The time beside them still fits.
    fn most(&self, w: f32) -> f64 {
        let room = w - PANEL_W - MAP;
        ((room - 170.) / self.keys as f32 / Self::lane(room, self.keys)).clamp(1., 4.) as f64
    }

    fn y(&self, t: f64, g: &G) -> f32 {
        g.line - ((t - self.cursor) * self.zoom) as f32
    }

    fn t(&self, y: f32, g: &G) -> f64 {
        self.cursor + (g.line - y) as f64 / self.zoom
    }

    fn note_at(&self, x: f32, y: f32, g: &G) -> Option<Note> {
        let c = ((x - g.left) / g.lane_width).floor();
        let reach = ((self.step(self.cursor) * self.zoom * 0.5) as f32)
            .min(g.radius)
            .max(9.);
        let (mut best, mut bd) = (None, f32::MAX);
        for n in &self.notes {
            if n.lane as f32 != c {
                continue;
            }
            let y1 = self.y(n.time, g);
            let d = (y - y1).abs();
            if d <= reach && d < bd {
                best = Some(*n);
                bd = d
            } else if best.is_none() && n.end > 0. && y < y1 && y > self.y(n.end, g) - 12. {
                best = Some(*n)
            }
        }
        best
    }

    fn erase(&mut self, n: Note) {
        self.notes.retain(|x| *x != n);
        self.selected.remove(&key(&n));
    }

    fn press(&mut self, x: f32, y: f32, g: &G, w: f32, right: bool, shift: bool) {
        let mut a = Act {
            tool: if right {
                Tool::Erase
            } else if shift {
                Tool::Select
            } else {
                self.tool
            },
            before: self.notes.clone(),
            map: x > w - MAP,
            fresh: None,
            tail: None,
            moving: vec![],
            anchor: 0.,
            from: 0.,
            lane: 0,
            boxed: None,
            base: HashSet::new(),
            done: false,
        };
        if a.map {
            self.drag = Some(a);
            return;
        }
        let c = ((x - g.left) / g.lane_width).floor() as i64;
        let n = self.note_at(x, y, g);
        let inside = c >= 0 && c < g.lanes as i64;
        let mine = n.map_or(false, |n| self.selected.contains(&key(&n)));
        match (a.tool, n) {
            (Tool::Erase, n) => {
                if let Some(n) = n {
                    self.erase(n)
                }
            }
            (t, Some(n)) if (t == Tool::Draw || mine) && !shift => {
                if n.end > 0. && (y - self.y(n.end, g)).abs() < 14. {
                    a.tail = Some(n)
                } else {
                    if !mine {
                        self.selected = [key(&n)].into()
                    }
                    a.moving = self.picked();
                    a.anchor = n.time;
                    a.from = self.t(y, g);
                    a.lane = c
                }
            }
            (Tool::Select, Some(n)) => {
                if !self.selected.remove(&key(&n)) {
                    self.selected.insert(key(&n));
                }
                a.done = true
            }
            (Tool::Select, None) => {
                a.boxed = Some((x, self.t(y, g)));
                if !shift {
                    self.selected.clear()
                }
                a.base = self.selected.clone()
            }
            (_, None) if inside && self.t(y, g) > -0.05 => {
                let f = Note {
                    time: self.snap_t(self.t(y, g)),
                    lane: c as usize,
                    end: 0.,
                };
                self.selected.clear();
                self.notes = merge(&self.notes, &[f]);
                a.fresh = Some(f)
            }
            _ => self.selected.clear(),
        }
        self.drag = Some(a)
    }

    fn drag(&mut self, x: f32, y: f32, g: &G) {
        let Some(a) = self.drag.take() else { return };
        let t = self.snap_t(self.t(y, g));
        if a.map {
            let to = ((g.height - y) / g.height) as f64 * self.length;
            self.seek(to)
        } else if a.tool == Tool::Erase {
            if let Some(n) = self.note_at(x, y, g) {
                self.erase(n)
            }
        } else if let Some(o) = a.fresh.or(a.tail) {
            let n = Note {
                end: if t > o.time + 0.002 { t } else { 0. },
                ..o
            };
            let rest: Vec<Note> = a.before.iter().filter(|q| Some(**q) != a.tail).copied().collect();
            self.notes = merge(&rest, &[n])
        } else if !a.moving.is_empty() {
            let dt = self.snap_t(a.anchor + self.t(y, g) - a.from) - a.anchor;
            let (lo, hi) = a
                .moving
                .iter()
                .fold((9i64, 0i64), |q, n| (q.0.min(n.lane as i64), q.1.max(n.lane as i64)));
            let dc = (((x - g.left) / g.lane_width).floor() as i64 - a.lane).clamp(-lo, g.lanes as i64 - 1 - hi);
            if a.moving.iter().all(|n| n.time + dt >= 0.) {
                if dt == 0. && dc == 0 {
                    self.notes = a.before.clone();
                    self.selected = a.moving.iter().map(key).collect()
                } else {
                    let f: Vec<Note> = a
                        .moving
                        .iter()
                        .map(|n| Note {
                            time: n.time + dt,
                            lane: (n.lane as i64 + dc) as usize,
                            end: if n.end > 0. { n.end + dt } else { 0. },
                        })
                        .collect();
                    let rest: Vec<Note> = a.before.iter().filter(|n| !a.moving.contains(n)).copied().collect();
                    self.notes = merge(&rest, &f);
                    self.selected = f.iter().map(key).collect()
                }
            }
        } else if let Some((bx, bt)) = a.boxed {
            let now = self.t(y, g);
            let (t0, t1, l, r) = (bt.min(now), bt.max(now), bx.min(x), bx.max(x));
            self.selected = a.base.clone();
            for n in &self.notes {
                let nx = g.left + (n.lane as f32 + 0.5) * g.lane_width;
                if n.time >= t0 && n.time <= t1 && nx > l - g.radius && nx < r + g.radius {
                    self.selected.insert(key(n));
                }
            }
        }
        self.drag = Some(a)
    }

    fn drop_(&mut self) {
        if let Some(a) = self.drag.take() {
            if self.notes != a.before {
                let now = std::mem::replace(&mut self.notes, a.before.clone());
                let s = std::mem::take(&mut self.selected);
                self.apply(now, s, a.before)
            }
        }
    }

    /// Every moment that should click, in seconds, for the sound mixer. 0 is a note, 1 a bar, 2 a beat.
    fn clicks(&self) -> Vec<(f64, u8)> {
        let mut o: Vec<(f64, u8)> = vec![];
        if self.tick {
            let mut p = -1.;
            for n in &self.notes {
                if n.time != p {
                    o.push((n.time, 0));
                    p = n.time
                }
            }
        }
        if self.metro {
            for (i, s) in self.tempo.iter().enumerate() {
                let end = self.tempo.get(i + 1).map_or(self.length, |n| n.at);
                let l = 60. / s.bpm;
                if l < 0.05 {
                    continue;
                }
                let mut k = if i > 0 {
                    (s.beat - 1e-6).ceil()
                } else {
                    (-s.at / l + s.beat - 1e-6).ceil()
                };
                loop {
                    let t = s.at + (k - s.beat) * l;
                    if t >= end - 1e-6 {
                        break;
                    }
                    o.push((t, if (k as i64).rem_euclid(4) == 0 { 1 } else { 2 }));
                    k += 1.
                }
            }
        }
        o.sort_by(|a, b| a.0.total_cmp(&b.0));
        o
    }
}

/// Finds the tempo: which steady pulse lines up best with the loud attacks, then where that pulse starts.
pub fn find_beat(p: &Pcm) -> (f64, f64) {
    let hop = (p.rate / 200.).round() as usize;
    let dt = hop as f64 / p.rate;
    let n = p.data.len() / hop;
    if n < 400 {
        return (120., 0.);
    }
    let mut env = vec![0f32; n];
    let (mut px, mut pe) = (0f32, -9f32);
    for i in 0..n {
        let mut s = 0f32;
        for j in i * hop..(i + 1) * hop {
            let x = p.data[j][0];
            s += (x - px).powi(2);
            px = x
        }
        let v = (s / hop as f32 + 1e-7).ln();
        env[i] = (v - pe).max(0.);
        pe = v
    }
    let m = env.iter().sum::<f32>() / n as f32;
    for v in &mut env {
        *v = (*v - m).max(0.)
    }
    let wave = |hz: f64, a: usize, b: usize| {
        let w = std::f64::consts::TAU * hz * dt;
        let (sw, cw) = w.sin_cos();
        let (mut s, mut c) = (w * (a as f64 + 0.5)).sin_cos();
        let (mut x, mut y) = (0., 0.);
        for i in a..b {
            let e = env[i] as f64;
            x += e * c;
            y += e * s;
            let q = c * cw - s * sw;
            s = s * cw + c * sw;
            c = q
        }
        (x, y)
    };
    let fit = |b: f64, i: usize, j: usize| {
        [1., 2., 4.]
            .iter()
            .map(|k| {
                let (x, y) = wave(b / 60. * k, i, j);
                x.hypot(y)
            })
            .sum::<f64>()
    };
    let best = |lo: f64, hi: f64, st: f64, i: usize, j: usize| {
        let (mut bb, mut bs, mut b) = (lo, -1., lo);
        while b <= hi + 1e-9 {
            let s = fit(b, i, j);
            if s > bs {
                bs = s;
                bb = b
            }
            b += st
        }
        bb
    };
    let mid = n / 2;
    let half = mid.min((20. / dt) as usize);
    let b = best(80., 200., 0.25, mid - half, mid + half);
    let b = best(
        b - 0.5,
        b + 0.5,
        0.02,
        mid.saturating_sub(half * 3),
        n.min(mid + half * 3),
    );
    let mut b = best(b - 0.03, b + 0.03, 0.002, 0, n);
    if (b - b.round()).abs() < 0.03 {
        b = b.round()
    }
    b = (b * 1000.).round() / 1000.;
    let (x, y) = wave(b / 15., 0, n);
    let sub = 15. / b;
    let ph = (y.atan2(x) / std::f64::consts::TAU * sub).rem_euclid(sub);
    let (mut top, mut ts) = (0, -1f32);
    for k in 0..4 {
        let mut s = 0.;
        let mut t = ph + k as f64 * sub;
        while t < n as f64 * dt {
            let i = (t / dt) as usize;
            s += [i.wrapping_sub(1), i, i + 1]
                .iter()
                .map(|j| env.get(*j).copied().unwrap_or(0.))
                .fold(0., f32::max);
            t += sub * 4.
        }
        if s > ts {
            ts = s;
            top = k
        }
    }
    let mut f = ph + top as f64 * sub;
    if 60. / b - f < 0.004 {
        f = 0.
    }
    (b, (f * 1e4).round() / 1e4)
}

/// The furthest the chart editor zooms out.
const LEAST: f64 = 0.4;

impl Core {
    fn game_zoom(&self, h: f32) -> f64 {
        let s = self.cfg();
        (h as f64 * (1. - s.look.line as f64 / 100.) / (11.485 / s.speed)).max(120.)
    }

    /// Opens a chart. One that came with the game is copied first, so the original stays.
    pub(super) fn compose(&mut self, chart: usize) {
        let Some(p) = self.pcm.clone() else { return };
        let i = self.song;
        let s = &self.st().songs[i];
        let (mut c, mut own_song) = (s.charts[chart].clone(), !s.id.starts_with("built-in:"));
        let mut at = chart;
        if !c.editable {
            let mut n = 2;
            let base = format!("{} edit", c.name);
            c.name = base.clone();
            while s.charts.iter().any(|q| q.keys == c.keys && q.name == c.name) {
                c.name = format!("{base} {n}");
                n += 1
            }
            c.editable = true;
            at = s.charts.len();
            own_song = false
        }
        let tempo = s.tempo_of(&c).to_vec();
        let names = [c.name.clone(), s.title.clone(), s.artist.clone()];
        let step = (p.rate / 200.).round() as usize;
        let wave = p
            .data
            .chunks(step)
            .map(|x| x.iter().fold(0f32, |a, v| a.max(v[0].abs())))
            .collect();
        let share = self.ed_zoom;
        if at == s.charts.len() {
            Arc::make_mut(&mut self.store.as_mut().unwrap().songs[i])
                .charts
                .push(c.clone())
        }
        self.set().pick = at;
        self.left_at = if self.scene == Scene::Menu {
            self.music_at().filter(|_| self.going())
        } else {
            None
        };
        self.audio.stop();
        while self.input.keys.try_recv().is_ok() {}
        self.compose = Some(Box::new(Compose {
            song: i,
            chart: at,
            keys: c.keys,
            own_tempo: c.tempo.is_some(),
            own_song,
            notes: c.notes,
            tempo,
            selected: HashSet::new(),
            past: vec![],
            future: vec![],
            snap: 4,
            tool: Tool::Draw,
            cursor: 0.,
            playing: false,
            zoom: 400.,
            share,
            size: self.ed_size,
            rate: 1.,
            tick: true,
            metro: false,
            held: HashMap::new(),
            wave,
            length: p.seconds(),
            taps: vec![],
            drag: None,
            hover: None,
            clip: std::mem::take(&mut self.ed_clip),
            dirty: None,
            message: format!("{}K. Saves by itself.", c.keys),
            scroll: 0.,
            scroll_to: 0.,
            end: 0.,
            names,
            help: false,
        }));
        self.popup = Popup::None;
        self.preview = false;
        self.typing = false;
        self.field = None;
        self.scene = Scene::Compose
    }
    pub(super) fn new_chart(&mut self, k: usize) {
        let i = self.song;
        if self.pcm.is_none() {
            return;
        }
        let s = Arc::make_mut(&mut self.store.as_mut().unwrap().songs[i]);
        let mut n = 1;
        let mut name = "New chart".to_string();
        while s.charts.iter().any(|q| q.keys == k && q.name == name) {
            n += 1;
            name = format!("New chart {n}")
        }
        s.charts.push(Chart {
            keys: k,
            name,
            notes: vec![],
            tempo: None,
            editable: true,
        });
        let at = s.charts.len() - 1;
        self.compose(at)
    }

    /// Writes the chart into its song and saves it.
    fn compose_save(&mut self) {
        let Some(e) = &mut self.compose else { return };
        if e.dirty.take().is_none() {
            return;
        }
        let st = self.store.as_mut().unwrap();
        let taken: Vec<String> = st
            .songs
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != e.song)
            .map(|(_, s)| s.title.clone())
            .collect();
        let s = Arc::make_mut(&mut st.songs[e.song]);
        let c = &mut s.charts[e.chart];
        c.notes = e.notes.clone();
        if !e.names[0].trim().is_empty() {
            c.name = e.names[0].trim().into()
        }
        if e.own_tempo {
            c.tempo = Some(e.tempo.clone())
        } else if e.own_song {
            s.tempo = e.tempo.clone()
        }
        if e.own_song {
            let t = e.names[1].trim().to_string();
            if !t.is_empty() && !taken.contains(&t) {
                if st.settings.song == s.title {
                    st.settings.song = t.clone()
                }
                s.title = t
            }
            s.artist = e.names[2].trim().into();
            if s.length == 0. {
                s.length = e.length.ceil()
            }
        }
        let mut s = s.clone();
        let r = st.keep_song(&mut s, None, &[]);
        e.message = match r {
            Ok(_) => format!(
                "Saved. {} note{}",
                e.notes.len(),
                if e.notes.len() == 1 { "" } else { "s" }
            ),
            Err(x) => format!("Could not save. {x}"),
        }
    }
    pub(super) fn compose_done(&mut self) {
        self.compose_stop(false);
        self.field_done();
        self.compose_save();
        if let Some(e) = self.compose.take() {
            self.ed_clip = e.clip;
            self.set().pick = e.chart
        }
        self.save();
        self.at.clear();
        self.hard.clear();
        self.menu()
    }

    fn compose_play(&mut self) {
        let Some(p) = self.pcm.clone() else { return };
        let e = self.compose.as_mut().unwrap();
        if e.cursor >= e.length - 0.05 {
            e.cursor = 0.
        }
        e.playing = true;
        e.held.clear();
        let (at, rate, l) = (e.cursor, e.rate, e.clicks());
        self.audio.play(p, at, rate, 0., 0.);
        self.audio.clicks(&l)
    }

    fn compose_stop(&mut self, snap: bool) {
        let Some(e) = self.compose.as_mut() else { return };
        if !e.playing {
            return;
        }
        self.audio.stop();
        e.playing = false;
        e.held.clear();
        if snap {
            e.cursor = e.snap_t(e.cursor)
        }
    }

    fn compose_seek(&mut self, t: f64) {
        let on = self.compose.as_ref().unwrap().playing;
        self.compose_stop(false);
        self.compose.as_mut().unwrap().seek(t);
        if on {
            self.compose_play()
        }
    }

    fn compose_clicks(&mut self) {
        let e = self.compose.as_ref().unwrap();
        if e.playing {
            let l = e.clicks();
            self.audio.clicks(&l)
        }
    }
    pub(super) fn test_here(&mut self) {
        if self.skin_wait {
            return;
        }
        self.compose_stop(false);
        self.field_done();
        let e = self.compose.as_mut().unwrap();
        if !e.notes.iter().any(|n| n.time >= e.cursor) {
            e.message = "No notes after this point. Scroll back first.".into();
            return;
        }
        e.held.clear();
        let at = e.cursor;
        let c = Chart {
            keys: e.keys,
            name: String::new(),
            notes: e.notes.clone(),
            tempo: Some(e.tempo.clone()),
            editable: true,
        };
        let st = self.st();
        let s = &st.songs[self.song];
        let mut run = Run::new(
            s,
            &c,
            false,
            st.settings.rate,
            st.settings.judge,
            st.settings.timed_releases,
            Mods::default(),
            1,
            &Extras::default(),
        );
        run.osu_on = st.settings.osu_acc;
        run.skip_to(at);
        let rate = run.rate;
        run.now = at - 1.5 * rate;
        self.codes = st.settings.keys[&c.keys].iter().map(|k| input::code_of(k)).collect();
        self.run = Some(run);
        let Some(p) = self.pcm.clone() else { return };
        let off = self.cfg().offset / 1000.;
        self.audio.play(p, at - 1.5 * rate + off, rate, 0., 0.);
        while self.input.keys.try_recv().is_ok() {}
        self.scene = Scene::Play;
        self.meter = Meter::default();
        self.testing = true
    }
    pub(super) fn test_end(&mut self) {
        self.audio.stop();
        let r = self.run.take();
        self.testing = false;
        self.scene = Scene::Compose;
        while self.input.keys.try_recv().is_ok() {}
        if let (Some(r), Some(e)) = (r, self.compose.as_mut()) {
            if r.judged > 0 {
                e.message = format!("{:.2}% over {} notes", r.percent(), r.judged)
            }
        }
    }

    // ---- typing into a box
    fn field_done(&mut self) {
        let Some((id, t)) = self.field.take() else { return };
        let Some(e) = self.compose.as_mut() else { return };
        let v = t.trim().parse::<f64>();
        let i = e.seg(e.cursor);
        match id {
            0..=2 => {
                if e.names[id as usize] != t {
                    e.names[id as usize] = t;
                    e.changed()
                }
            }
            3 => {
                if let Ok(v) = v {
                    let f = e.tempo[i].at;
                    e.timing(v, f);
                }
            }
            _ => {
                if let Ok(v) = v {
                    let b = e.tempo[i].bpm;
                    e.timing(b, v / 1000.);
                }
            }
        }
        self.compose_clicks()
    }

    fn field(&mut self, p: &mut Pen, id: u8, x: f32, y: f32, w: f32, hint: &str, now: &str, on: bool) {
        let me = self.field.as_ref().map_or(false, |f| f.0 == id);
        if on && self.ui.click(x, y, w, 40.) && !me {
            self.field_done();
            self.field = Some((id, now.into()));
        } else if me && self.ui.pressed && !self.ui.over(x, y, w, 40.) {
            self.field_done()
        }
        let t = self
            .field
            .as_ref()
            .filter(|f| f.0 == id)
            .map_or(now.to_string(), |f| f.1.clone());
        p.round(x, y, w, 40., 6., BLACK);
        p.outline(
            x,
            y,
            w,
            40.,
            6.,
            if me { 2. } else { 1. },
            if me { WHITE } else { LINE },
        );
        let c = if on { WHITE } else { grey(110) };
        if t.is_empty() && !me {
            p.text_in(hint, x + 12., y + 20., w - 24., 15., false, grey(110));
            return;
        }
        p.clip(x + 6., y, w - 12., 40.);
        let tw = p.text_width(&t, 16., false);
        let tx = x + 12. - if me { (tw - w + 30.).max(0.) } else { 0. };
        if me {
            p.text(&t, tx, y + 20., 16., false, c, Align::Left);
            if self.frame / 60 % 2 == 0 {
                p.rect(tx + tw + 1., y + 11., 2., 18., WHITE)
            }
        } else {
            p.text_in(&t, tx, y + 20., w - 24., 16., false, c)
        }
        p.unclip()
    }

    pub(super) fn compose_key(&mut self, name: &str, again: bool) {
        if let Some((_, t)) = &mut self.field {
            match name {
                "Backspace" => {
                    t.pop();
                }
                "Enter" | "Escape" | "NumpadEnter" => self.field_done(),
                _ => {}
            }
            return;
        }
        let (ctrl, shift) = self.mods_down;
        let e = self.compose.as_mut().unwrap();
        if ctrl {
            match name {
                "KeyZ" => e.undo(shift),
                "KeyY" => e.undo(true),
                "KeyA" => e.all(),
                "KeyC" => e.copy(),
                "KeyX" => {
                    e.copy();
                    e.remove()
                }
                "KeyV" => e.paste(),
                "Enter" if !again => return self.test_here(),
                _ => return,
            }
            return self.compose_clicks();
        }
        let lane = self.cfg().keys[&self.compose.as_ref().unwrap().keys]
            .iter()
            .any(|k| k == name);
        if lane {
            return;
        }
        let e = self.compose.as_mut().unwrap();
        let bar = 240. / e.tempo[e.seg(e.cursor)].bpm;
        match name {
            "Space" | "Enter" if !again => {
                if e.playing {
                    self.compose_stop(true)
                } else {
                    self.compose_play()
                }
            }
            "ArrowUp" | "ArrowDown" => {
                let on = e.playing;
                self.compose_stop(false);
                self.compose
                    .as_mut()
                    .unwrap()
                    .nudge(if name == "ArrowUp" { 1. } else { -1. });
                if on {
                    self.compose_play()
                }
            }
            "ArrowRight" | "ArrowLeft" => {
                let i = SNAPS.iter().position(|s| *s == e.snap).unwrap_or(3);
                e.snap = SNAPS[if name == "ArrowRight" {
                    (i + 1).min(5)
                } else {
                    i.saturating_sub(1)
                }]
            }
            "PageUp" => {
                let t = e.snap_t(e.cursor + bar);
                self.compose_seek(t)
            }
            "PageDown" => {
                let t = e.snap_t(e.cursor - bar);
                self.compose_seek(t)
            }
            "Home" => self.compose_seek(0.),
            "End" => {
                let t = e.notes.last().map_or(0., |n| n.time);
                self.compose_seek(t)
            }
            "Delete" | "Backspace" => {
                e.remove();
                self.compose_clicks()
            }
            "Escape" => {
                if e.playing {
                    self.compose_stop(true)
                } else if !e.selected.is_empty() {
                    e.selected.clear()
                } else if !again {
                    self.compose_done()
                }
            }
            "Minus" | "NumpadSubtract" | "Equal" | "NumpadAdd" => {
                let d = if name.contains('M') || name == "NumpadSubtract" {
                    -1.
                } else {
                    1.
                };
                let s = self.set();
                s.speed = (s.speed + d).clamp(10., 45.)
            }
            _ => {}
        }
    }
    pub(super) fn compose_screen(&mut self, p: &mut Pen, dt: f32) {
        let (w, h) = (p.width(), p.height());
        let gz = self.game_zoom(h);
        let max = (gz * 2.).max(2400.);
        let offset = self.cfg().offset / 1000.;
        let rate = self.compose.as_ref().unwrap().rate;
        let song = |c: &Core, t: Instant| c.audio.at(t, rate).map(|x| x - offset);
        // lane keys, with the moment they were really pressed
        let codes: Vec<u16> = self.cfg().keys[&self.compose.as_ref().unwrap().keys]
            .iter()
            .map(|k| input::code_of(k))
            .collect();
        let mut wrote = false;
        while let Ok(k) = self.input.keys.try_recv() {
            if !self.focused || self.field.is_some() || self.mods_down.0 {
                continue;
            }
            let Some(c) = codes.iter().position(|x| *x == k.code) else {
                continue;
            };
            let playing = self.compose.as_ref().unwrap().playing;
            let at = if playing { song(self, k.at) } else { None };
            if playing && at.is_none() {
                continue;
            }
            let e = self.compose.as_mut().unwrap();
            let n = e.notes.len();
            if k.down {
                e.lane_down(c, at)
            } else {
                e.lane_up(c, at)
            }
            wrote |= e.notes.len() != n
        }
        if wrote && !self.compose.as_ref().unwrap().playing {
            self.compose_clicks()
        }
        if self.compose.as_ref().unwrap().playing {
            if let Some(t) = song(self, Instant::now()) {
                let e = self.compose.as_mut().unwrap();
                e.cursor = t.max(0.);
                if e.cursor >= e.length {
                    self.compose_stop(true)
                }
            }
        }
        if self
            .compose
            .as_ref()
            .unwrap()
            .dirty
            .map_or(false, |t| t.elapsed() > Duration::from_millis(500))
            && self.compose.as_ref().unwrap().drag.is_none()
        {
            self.compose_save()
        }
        let g = {
            let e = self.compose.as_mut().unwrap();
            e.size = e.size.clamp(LEAST, e.most(w));
            e.zoom = (gz * e.share).clamp(120., max) * e.size;
            e.geo(w, h)
        };
        let (x, y) = (self.ui.x, self.ui.y);
        let on = x > PANEL_W;
        // mouse
        if on && self.ui.drag.is_none() {
            if self.ui.pressed && self.compose.as_ref().unwrap().drag.is_none() {
                let (r, s) = (self.ui.right, self.mods_down.1);
                self.field_done();
                self.compose.as_mut().unwrap().press(x, y, &g, w, r, s)
            }
            if self.ui.wheel != 0. {
                let up = self.ui.wheel > 0.;
                let d = if up { 1. } else { -1. };
                if self.mods_down.1 {
                    let s = self.set();
                    s.speed = (s.speed + d).clamp(10., 45.)
                } else if self.mods_down.0 {
                    let e = self.compose.as_mut().unwrap();
                    e.size = (e.size * if up { 1.1 } else { 1. / 1.1 }).clamp(LEAST, e.most(w));
                    self.ed_size = e.size
                } else {
                    let playing = self.compose.as_ref().unwrap().playing;
                    self.compose_stop(false);
                    self.compose.as_mut().unwrap().nudge(d);
                    if playing {
                        self.compose_play()
                    }
                }
            }
        }
        {
            let map = self.compose.as_ref().unwrap().drag.as_ref().map(|a| (a.map, a.done));
            if let Some((map, done)) = map {
                if map {
                    let t = ((h - y) / h) as f64 * self.compose.as_ref().unwrap().length;
                    if self.ui.held {
                        self.compose_seek(t)
                    }
                } else if self.ui.held && !done {
                    self.compose.as_mut().unwrap().drag(x, y, &g)
                }
                if !self.ui.held {
                    self.compose.as_mut().unwrap().drop_();
                    self.compose_clicks()
                }
            }
        }
        {
            let shift = self.mods_down.1;
            let e = self.compose.as_mut().unwrap();
            let c = ((x - g.left) / g.lane_width).floor();
            e.hover = (on
                && e.drag.is_none()
                && e.tool == Tool::Draw
                && !shift
                && !e.playing
                && c >= 0.
                && c < g.lanes as f32
                && x < w - MAP
                && e.note_at(x, y, &g).is_none())
            .then(|| (c as usize, e.snap_t(e.t(y, &g))))
        }
        // a bit lighter than the lanes, so you see where they end
        p.rect(0., 0., w, h, grey(13));
        // the chart
        let e = self.compose.as_ref().unwrap();
        let wide = g.lane_width * g.lanes as f32;
        let (t0, t1) = (e.t(h, &g).max(0.), e.t(0., &g).min(e.length));
        p.rect(g.left, 0., wide, h, BLACK);
        let mut yy = 0.;
        while yy < h {
            let t = e.t(yy, &g);
            if t >= 0. && t <= e.length {
                let a = (t * 200.) as usize;
                let b = ((t + 2. / e.zoom) * 200.) as usize;
                let v = (a..=b.max(a)).fold(0f32, |m, i| m.max(e.wave.get(i).copied().unwrap_or(0.)));
                if v > 0.004 {
                    p.rect(g.left + wide / 2. - v * wide / 2., yy, v * wide, 2., grey(36))
                }
            }
            yy += 2.
        }
        let i0 = e.seg(t0);
        for n in i0..e.tempo.len() {
            let Tempo { at: s, bpm: b, beat: q } = e.tempo[n];
            if s > t1 {
                break;
            }
            let l = 60. / b;
            let end = e.tempo.get(n + 1).map_or(t1, |x| x.at.min(t1));
            let from = if n > 0 { t0.max(s) } else { t0 };
            let gap = l * e.zoom;
            let sn = if gap / e.snap as f64 >= 4. {
                e.snap
            } else if gap >= 4. {
                1
            } else {
                0
            };
            if sn > 0 {
                let mut i = (((from - s) / l + q) * sn as f64 - 1e-6).ceil();
                loop {
                    let t = s + (i / sn as f64 - q) * l;
                    if t > end {
                        break;
                    }
                    let j = i as i64;
                    let (beat, bar) = (j.rem_euclid(sn as i64) == 0, j.rem_euclid(sn as i64 * 4) == 0);
                    let y = e.y(t, &g);
                    p.rect(
                        g.left,
                        y - if bar { 1. } else { 0.5 },
                        wide,
                        if bar { 2. } else { 1. },
                        grey(if bar {
                            176
                        } else if beat {
                            106
                        } else {
                            54
                        }),
                    );
                    if bar && e.tempo.len() == 1 {
                        p.text(
                            &(j / sn as i64 / 4 + 1).to_string(),
                            g.left - 10.,
                            y,
                            14.,
                            false,
                            SOFT,
                            Align::Right,
                        )
                    }
                    i += 1.
                }
            }
            if e.tempo.len() > 1 && s >= t0 {
                let y = e.y(s, &g);
                p.rect(g.left - 8., y - 1., wide + 16., 2., WHITE);
                p.text(
                    &format!("{}", (b * 100.).round() / 100.),
                    g.left - 12.,
                    y,
                    14.,
                    false,
                    WHITE,
                    Align::Right,
                )
            }
        }
        for n in &e.notes {
            if n.time > t1 + 0.2 {
                break;
            }
            if last(n) < t0 - 0.2 {
                continue;
            }
            let x = g.left + (n.lane as f32 + 0.5) * g.lane_width;
            let y = e.y(n.time, &g);
            let on = e.selected.contains(&key(n));
            if n.end > 0. {
                let y2 = e.y(n.end, &g);
                p.round(
                    x - g.radius * 0.7,
                    y2 - g.radius * 0.7,
                    g.radius * 1.4,
                    y - y2 + g.radius * 0.7,
                    g.radius * 0.7,
                    grey(if on { 176 } else { 106 }),
                )
            }
            p.disc(
                x,
                y,
                g.radius,
                if e.playing && n.time < e.cursor {
                    grey(140)
                } else {
                    WHITE
                },
            );
            if on {
                p.ring(x, y, g.radius - 4., 4., BLACK)
            }
        }
        for c in 0..g.lanes {
            p.ring(
                g.left + (c as f32 + 0.5) * g.lane_width,
                g.line,
                g.radius + 1.,
                2.,
                WHITE,
            )
        }
        p.rect(g.left - 8., g.line - 1., wide + 16., 2., WHITE);
        if let Some((c, t)) = e.hover {
            p.disc(
                g.left + (c as f32 + 0.5) * g.lane_width,
                e.y(t, &g),
                g.radius,
                alpha(WHITE, 0.35),
            )
        }
        if let Some((bx, bt)) = e.drag.as_ref().and_then(|a| a.boxed) {
            let by = e.y(bt, &g);
            p.outline(bx.min(x), by.min(y), (x - bx).abs(), (y - by).abs(), 0., 1., WHITE)
        }
        p.loud(
            &format!("{}:{:05.2}", (e.cursor / 60.) as u32, e.cursor % 60.),
            g.left + wide + 12.,
            g.line,
            18.,
            WHITE,
            Align::Left,
        );
        // the whole song, start at the bottom
        let mut bins = [0f32; 150];
        for n in &e.notes {
            bins[((n.time / e.length * 150.) as usize).min(149)] += 1.
        }
        let top = bins.iter().fold(8f32, |a, b| a.max(*b));
        p.rect(w - MAP, 0., MAP, h, PANEL);
        for (i, b) in bins.iter().enumerate() {
            if *b > 0. {
                p.rect(
                    w - MAP + 4.,
                    h - (i + 1) as f32 * h / 150.,
                    b / top * (MAP - 8.),
                    h / 150. - 0.5,
                    grey(140),
                )
            }
        }
        p.rect(w - MAP, h - (e.cursor / e.length) as f32 * h - 1., MAP, 3., WHITE);
        self.compose_panel(p, h, dt, gz, max)
    }

    fn compose_panel(&mut self, p: &mut Pen, h: f32, dt: f32, gz: f64, max: f64) {
        p.rect(0., 0., PANEL_W, h, PANEL);
        p.rect(PANEL_W - 1., 0., 1., h, LINE);
        let (x, w) = (14., PANEL_W - 28.);
        let half = (w - 6.) / 2.;
        let third = (w - 12.) / 3.;
        let (say, playing, undo, redo) = {
            let e = self.compose.as_ref().unwrap();
            (e.message.clone(), e.playing, !e.past.is_empty(), !e.future.is_empty())
        };
        if self.ui.button(p, x, 12., half, 42., "Back", false) {
            return self.compose_done();
        }
        if self.ui.button(p, x + half + 6., 12., half, 42., "Test here", true) {
            return self.test_here();
        }
        if self
            .ui
            .button(p, x, 60., third, 38., if playing { "Stop" } else { "Play" }, playing)
        {
            if playing {
                self.compose_stop(true)
            } else {
                self.compose_play()
            }
        }
        for (i, (t, on)) in [("Undo", undo), ("Redo", redo)].iter().enumerate() {
            let bx = x + (i + 1) as f32 * (third + 6.);
            if *on {
                if self.ui.button(p, bx, 60., third, 38., t, false) {
                    self.compose.as_mut().unwrap().undo(i == 1);
                    self.compose_clicks()
                }
            } else {
                p.round(bx, 60., third, 38., 6., grey(32));
                p.text(t, bx + third / 2., 79., 16., false, grey(90), Align::Center)
            }
        }
        p.text_in(&say, x, 114., w, 14., false, SOFT);
        let (top, view) = (130., h - 130.);
        {
            let d = self.ui.wheel;
            let over = self.ui.over(0., top, PANEL_W, view);
            let e = self.compose.as_mut().unwrap();
            if over {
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
        p.clip(0., top, PANEL_W, view);
        let was = (self.ui.x, self.ui.y);
        if self.ui.y < top {
            self.ui.y = -9999.
        }
        let start = top - (self.compose.as_ref().unwrap().scroll * p.zoom).round() / p.zoom;
        let mut y = start;
        let head = |p: &mut Pen, y: &mut f32, t: &str| {
            p.text(t, x, *y + 14., 15., true, SOFT, Align::Left);
            *y += 30.
        };
        head(p, &mut y, "Mouse");
        let tool = self.compose.as_ref().unwrap().tool;
        for (i, (t, v)) in [("Draw", Tool::Draw), ("Select", Tool::Select), ("Erase", Tool::Erase)]
            .into_iter()
            .enumerate()
        {
            if self
                .ui
                .button(p, x + i as f32 * (third + 6.), y, third, 36., t, tool == v)
            {
                self.compose.as_mut().unwrap().tool = v
            }
        }
        y += 44.;
        head(p, &mut y, "Snap to");
        let snap = self.compose.as_ref().unwrap().snap;
        for (i, (t, v)) in [
            ("1/4", 1),
            ("1/8", 2),
            ("1/16", 4),
            ("1/12", 3),
            ("1/24", 6),
            ("1/32", 8),
        ]
        .into_iter()
        .enumerate()
        {
            if self.ui.button(
                p,
                x + (i % 3) as f32 * (third + 6.),
                y + (i / 3) as f32 * 42.,
                third,
                36.,
                t,
                snap == v,
            ) {
                self.compose.as_mut().unwrap().snap = v
            }
        }
        y += 86.;
        let n = self.compose.as_ref().unwrap().selected.len();
        head(
            p,
            &mut y,
            &if n > 0 {
                format!("Selected notes: {n}")
            } else {
                "Selected notes".into()
            },
        );
        let clip = !self.compose.as_ref().unwrap().clip.is_empty();
        for (i, (t, on)) in [
            ("Copy", n > 0),
            ("Paste here", clip),
            ("Mirror", n > 0),
            ("Delete", n > 0),
        ]
        .into_iter()
        .enumerate()
        {
            let (bx, by) = (x + (i % 2) as f32 * (half + 6.), y + (i / 2) as f32 * 42.);
            if !on {
                p.round(bx, by, half, 36., 6., grey(32));
                p.text(t, bx + half / 2., by + 18., 16., false, grey(90), Align::Center);
                continue;
            }
            if self.ui.button(p, bx, by, half, 36., t, false) {
                let e = self.compose.as_mut().unwrap();
                match i {
                    0 => e.copy(),
                    1 => e.paste(),
                    2 => e.mirror(),
                    _ => e.remove(),
                }
                self.compose_clicks()
            }
        }
        y += 90.;
        head(p, &mut y, "View and sound");
        let sp = self.cfg().speed;
        if let Some(v) = self
            .ui
            .slider(p, 71, x, y, w, "Scroll speed", &format!("{sp:.0}"), sp, (10., 45., 1.))
        {
            self.set().speed = v
        }
        y += 52.;
        let r = self.compose.as_ref().unwrap().rate;
        if let Some(v) = self.ui.slider(
            p,
            72,
            x,
            y,
            w,
            "Song speed",
            &format!("{:.0}%", r * 100.),
            r,
            (0.25, 1., 0.05),
        ) {
            let on = playing;
            self.compose_stop(false);
            self.compose.as_mut().unwrap().rate = v;
            if on {
                self.compose_play()
            }
        }
        y += 52.;
        let (size, most) = {
            let e = self.compose.as_ref().unwrap();
            (e.size, e.most(p.width()))
        };
        if let Some(v) = self.ui.slider(
            p,
            74,
            x,
            y,
            w,
            "Zoom",
            &format!("{:.0}%", size * 100.),
            size,
            (LEAST, most.max(1.01), 0.01),
        ) {
            self.compose.as_mut().unwrap().size = v;
            self.ed_size = v
        }
        y += 52.;
        let z = (gz * self.compose.as_ref().unwrap().share).clamp(120., max);
        if let Some(v) = self.ui.slider(
            p,
            73,
            x,
            y,
            w,
            "Note spacing",
            &format!("{:.0}%", z / gz * 100.),
            z,
            (120., max, 1.),
        ) {
            self.compose.as_mut().unwrap().share = v / gz;
            self.ed_zoom = v / gz
        }
        y += 54.;
        if self
            .ui
            .button(p, x, y, w, 36., "Spacing like in game", (z / gz - 1.).abs() < 0.005)
        {
            self.compose.as_mut().unwrap().share = 1.;
            self.ed_zoom = 1.
        }
        y += 42.;
        let (tick, metro) = {
            let e = self.compose.as_ref().unwrap();
            (e.tick, e.metro)
        };
        if self.ui.button(p, x, y, half, 36., "Note ticks", tick) {
            self.compose.as_mut().unwrap().tick = !tick;
            self.compose_clicks()
        }
        if self.ui.button(p, x + half + 6., y, half, 36., "Metronome", metro) {
            self.compose.as_mut().unwrap().metro = !metro;
            self.compose_clicks()
        }
        y += 48.;
        let (own, i, count, bpm, at, names) = {
            let e = self.compose.as_ref().unwrap();
            let i = e.seg(e.cursor);
            (
                e.own_song || e.own_tempo,
                i,
                e.tempo.len(),
                e.tempo[i].bpm,
                e.tempo[i].at,
                e.names.clone(),
            )
        };
        head(
            p,
            &mut y,
            &if count > 1 {
                format!("Timing, tempo {} of {count}", i + 1)
            } else {
                "Timing".into()
            },
        );
        p.text("BPM", x, y + 7., 13.5, false, SOFT, Align::Left);
        p.text(
            if i > 0 { "Starts at, ms" } else { "First beat, ms" },
            x + half + 6.,
            y + 7.,
            13.5,
            false,
            SOFT,
            Align::Left,
        );
        y += 20.;
        self.field(p, 3, x, y, half, "", &format!("{}", (bpm * 1000.).round() / 1000.), own);
        self.field(
            p,
            4,
            x + half + 6.,
            y,
            half,
            "",
            &format!("{}", (at * 10000.).round() / 10.),
            own,
        );
        y += 46.;
        if own {
            if self.ui.click(x, y, half, 36.) || (self.ui.over(x, y, half, 36.) && self.ui.pressed) {
                if self.ui.pressed {
                    if !playing {
                        self.compose.as_mut().unwrap().taps.clear();
                        self.compose_play();
                        self.compose.as_mut().unwrap().message = "Keep tapping this button on the beat.".into()
                    } else if let Some(t) = self.audio.at(Instant::now(), self.compose.as_ref().unwrap().rate) {
                        let t = t - self.cfg().offset / 1000.;
                        self.compose.as_mut().unwrap().tap(t)
                    }
                }
            }
            self.ui.button(p, x, y, half, 36., "Tap the beat", false);
            if self.ui.button(p, x + half + 6., y, half, 36., "Find it for me", false) {
                if count > 1 {
                    self.compose.as_mut().unwrap().message = "That only works with one tempo.".into()
                } else if let Some(s) = self.pcm.clone() {
                    let (b, f) = find_beat(&s);
                    let e = self.compose.as_mut().unwrap();
                    if e.timing(b, f) {
                        e.message = format!("Found {b} BPM. Check it with the metronome.")
                    }
                    self.compose_clicks()
                }
            }
            y += 42.;
            for (i, (t, m)) in [("Half BPM", 0.5), ("Double BPM", 2.)].into_iter().enumerate() {
                if self.ui.button(p, x + i as f32 * (half + 6.), y, half, 36., t, false) {
                    self.compose.as_mut().unwrap().timing(bpm * m, at);
                    self.compose_clicks()
                }
            }
            y += 42.;
            if self.ui.button(p, x, y, half, 36., "Change here", false) {
                self.compose_stop(true);
                self.compose.as_mut().unwrap().cut()
            }
            if count > 1 && self.ui.button(p, x + half + 6., y, half, 36., "Remove this", false) {
                let e = self.compose.as_mut().unwrap();
                e.tempo.remove(i);
                e.changed();
                self.compose_clicks()
            }
            y += 48.
        } else {
            p.text_in("Built-in songs keep their own timing.", x, y + 8., w, 13.5, false, SOFT);
            y += 28.
        }
        head(p, &mut y, "Names");
        let song = self.compose.as_ref().unwrap().own_song;
        self.field(p, 0, x, y, w, "Chart name", &names[0], true);
        y += 46.;
        self.field(p, 1, x, y, w, "Song title", &names[1], song);
        y += 46.;
        self.field(p, 2, x, y, w, "Artist", &names[2], song);
        y += 52.;
        let help = self.compose.as_ref().unwrap().help;
        if self.ui.button(p, x, y, w, 36., "Keys and mouse", help) {
            self.compose.as_mut().unwrap().help = !help
        }
        y += 48.;
        if help {
            for t in [
                "Your lane keys write a note at the line, or remove the one there. While the song plays, they record.",
                "Hold a lane key and scroll forward to make a hold.",
                "Mouse: click to add, drag to make a hold, drag a note to move it, right-click erases, Shift-drag selects.",
                "Scroll moves one step. With Ctrl it zooms, with Shift it changes scroll speed.",
                "Space plays. Left and Right change the snap. Page Up and Page Down move a bar.",
                "Ctrl+Z, Y, A, C, X and V work as usual. Ctrl+Enter tests from the line.",
            ] { for l in p.wrap(t, w, 13.5, false) { p.text(&l, x, y + 8., 13.5, false, SOFT, Align::Left); y += 19. } y += 7. }
        }
        p.unclip();
        self.ui.x = was.0;
        self.ui.y = was.1;
        if let Some(e) = &mut self.compose {
            e.end = y - start + 14.
        }
    }

    /// For the test script.
    pub(super) fn compose_state(&self) -> String {
        let Some(e) = &self.compose else {
            return "no editor".into();
        };
        format!(
            "{} notes, {} picked, line {:.3}, tempo {:?}, playing {}, \"{}\", first {:?}",
            e.notes.len(),
            e.selected.len(),
            e.cursor,
            e.tempo.iter().map(|t| (t.at, t.bpm)).collect::<Vec<_>>(),
            e.playing,
            e.message,
            e.notes
                .iter()
                .take(6)
                .map(|n| (n.time, n.lane, n.end))
                .collect::<Vec<_>>()
        )
    }
}
