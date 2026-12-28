//! One attempt at one chart: judging, holds, health and mods. No drawing and no sound in here, so it can be tested on its own.
use crate::chart::{beat_at, seg_at, Chart, Song, Tempo};

pub const NAMES: [&str; 6] = ["Marvelous", "Perfect", "Great", "Good", "Bad", "Miss"];
const SCALE: [f64; 10] = [0., 1.5, 1.33, 1.16, 1., 0.84, 0.66, 0.5, 0.33, 0.2]; // judge 4 is standard

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mods {
    pub mirror: bool,
    pub random: bool,
    pub noholds: bool,
    pub fullholds: bool,
    pub hidden: bool,
    pub fadein: bool,
    pub flash: bool,
    pub health: bool,
    pub sudden: bool,
    pub perfect: bool,
    pub sv: bool,
    pub mines: bool,
    pub cover: u8,
}

pub const MODS: [(&str, &str, &str); 12] = [
    ("mirror", "Mirror", "Mirrors the chart"),
    ("random", "Random lanes", "Randomizes note positions"),
    ("noholds", "No holds", "Holds become normal notes"),
    ("fullholds", "Full holds", "Normal notes become holds"),
    ("hidden", "Hidden", "Limited view from the bottom"),
    ("fadein", "Fade in", "Limited view from the top"),
    ("flash", "Flashlight", "Limited view, changes with your combo"),
    ("health", "Health", "Misses drain it, and you fail at zero"),
    ("sudden", "Sudden death", "Miss, then death"),
    ("perfect", "Perfect only", "Anything below Perfect ends the song"),
    ("sv", "Scroll changes (SV)", "SV, or song variability"),
    ("mines", "Mines", "Mines from Etterna (Etterna maps only)"),
];

impl Mods {
    pub fn slot(&mut self, k: &str) -> Option<&mut bool> {
        Some(match k {
            "mirror" => &mut self.mirror,
            "random" => &mut self.random,
            "noholds" => &mut self.noholds,
            "fullholds" => &mut self.fullholds,
            "hidden" => &mut self.hidden,
            "fadein" => &mut self.fadein,
            "flash" => &mut self.flash,
            "health" => &mut self.health,
            "sudden" => &mut self.sudden,
            "perfect" => &mut self.perfect,
            "sv" => &mut self.sv,
            "mines" => &mut self.mines,
            _ => return None,
        })
    }

    pub fn get(mut self, k: &str) -> bool {
        self.slot(k).map_or(false, |x| *x)
    }

    /// Turns a mod on or off. Two mods that contradict each other never stay on together.
    pub fn set(&mut self, k: &str, v: bool) {
        if let Some(x) = self.slot(k) {
            *x = v
        }
        if v {
            for p in [["noholds", "fullholds"], ["sudden", "perfect"]] {
                if p.contains(&k) {
                    for o in p {
                        if o != k {
                            *self.slot(o).unwrap() = false
                        }
                    }
                }
            }
        }
    }

    fn on(self) -> Vec<usize> {
        (0..MODS.len()).filter(|&i| self.get(MODS[i].0)).collect()
    }

    /// The same key the site uses, so scores carry over.
    pub fn key(self) -> String {
        let mut l: Vec<&str> = self.on().iter().map(|&i| MODS[i].0).collect();
        if self.cover > 0 {
            l.push("cover")
        }
        l.join(",")
    }

    pub fn tag(self) -> String {
        let k = self.key();
        if k.is_empty() {
            k
        } else {
            format!("|m:{k}")
        }
    }

    pub fn names(self) -> String {
        let mut l: Vec<String> = self.on().iter().map(|&i| MODS[i].1.replace(" (SV)", "")).collect();
        if self.cover > 0 {
            l.push(format!("Lane cover {}%", self.cover))
        }
        l.join(", ")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Waiting,
    Done,
    Missed,
    Holding,
    Dropped,
}

#[derive(Clone, Copy, Debug)]
pub struct Live {
    pub t: f64,
    pub end: f64,
    pub state: State,
    pub life: f64,
    pub row: u8,
    pub p: f64,
    pub pe: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Mine {
    pub t: f64,
    pub p: f64,
    pub done: bool,
}

/// What a chart's original file has beyond notes: scroll changes and mines.
#[derive(Clone, Default, Debug)]
pub struct Extras {
    pub sv: Vec<(f64, f64)>,
    pub mines: Vec<(f64, usize)>,
    pub od: Option<f64>,
}

/// Distance travelled at any time, when the scroll speed changes.
#[derive(Clone)]
pub struct Travel {
    l: Vec<(f64, f64)>,
    p: Vec<f64>,
}

impl Travel {
    pub fn new(l: Vec<(f64, f64)>) -> Travel {
        let mut p = vec![0.];
        for i in 1..l.len() {
            p.push(p[i - 1] + (l[i].0 - l[i - 1].0) * l[i - 1].1)
        }
        Travel { l, p }
    }

    pub fn at(&self, t: f64) -> f64 {
        let i = self.l.partition_point(|x| x.0 <= t).saturating_sub(1);
        self.l[0].0 + self.p[i] + (t - self.l[i].0) * self.l[i].1
    }
}

fn erf(x: f64) -> f64 {
    let t = 1. / (1. + 0.3275911 * x.abs());
    let y = 1.
        - ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592)
            * t
            * (-x * x).exp();
    if x < 0. {
        -y
    } else {
        y
    }
}

pub struct Windows {
    pub win: [f64; 5],
    scale: f64,
}

impl Windows {
    pub fn new(judge: usize) -> Self {
        let s = SCALE[judge.clamp(1, 9)];
        Windows {
            win: [0.0225 * s, 0.045 * s, 0.09 * s, 0.135 * s, 0.18 * s.max(1.)],
            scale: s,
        }
    }

    /// Every millisecond counts: 2 is perfect, -5.5 is a miss.
    pub fn points(&self, sec: f64) -> f64 {
        let (ms, s) = (sec.abs() * 1000., self.scale);
        let (zero, dev, max) = (65. * s.powf(0.75), 22.7 * s.powf(0.75), 180. * s);
        if ms <= 5. * s {
            2.
        } else if ms <= zero {
            2. * erf((zero - ms) / dev)
        } else if ms <= max {
            -5.5 * (ms - zero) / (max - zero)
        } else {
            -5.5
        }
    }

    fn grade(&self, d: f64) -> usize {
        let mut j = 0;
        while j < 4 && d.abs() > self.win[j] {
            j += 1
        }
        j
    }
}

/// osu!mania's accuracy (ScoreV1): 300, 200, 100, 50 or nothing for each note, from the chart's overall difficulty.
fn osu_win(od: f64) -> [f64; 5] {
    [
        16.,
        (64. - 3. * od).floor(),
        (97. - 3. * od).floor(),
        (127. - 3. * od).floor(),
        (151. - 3. * od).floor(),
    ]
}

pub fn osu_note(d: f64, od: f64) -> f64 {
    let (e, w) = ((d.abs() * 1000.).round(), osu_win(od));
    if e <= w[1].max(w[0]) {
        300.
    } else if e <= w[2] {
        200.
    } else if e <= w[3] {
        100.
    } else if e <= w[4] && d < 0. {
        50.
    } else {
        0.
    }
}

/// A hold in osu! gets one judgement, from the press and the release together.
pub fn osu_hold(head: f64, tail: f64, od: f64) -> f64 {
    let (h, t, w) = ((head.abs() * 1000.).round(), (tail.abs() * 1000.).round(), osu_win(od));
    if tail < 0. && t > w[4] {
        return 0.;
    }
    let both = h + t;
    if (h <= w[0] * 1.2 && both <= w[0] * 2.4) || (h <= w[1] * 1.1 && both <= w[1] * 2.2) {
        300.
    } else if h <= w[2] && both <= w[2] * 2. {
        200.
    } else if h <= w[3] && both <= w[3] * 2. {
        100.
    } else {
        50.
    }
}

pub fn osu_grade(p: f64) -> &'static str {
    if p >= 100. - 1e-9 {
        "SS"
    } else if p >= 95. {
        "S"
    } else if p >= 90. {
        "A"
    } else if p >= 80. {
        "B"
    } else if p >= 70. {
        "C"
    } else {
        "D"
    }
}

pub struct Run {
    pub osu_on: bool,
    pub od: f64,
    osu_pts: f64,
    osu_n: u32,
    grip: Vec<f64>, // osu!'s own count. grip: the head of the hold in each lane
    pub lanes: Vec<Vec<Live>>,
    pub head: Vec<usize>,
    pub down: Vec<bool>,
    up: Vec<f64>,
    pub w: Windows,
    pub mods: Mods,
    pub auto: bool,
    pub rel: bool,
    pub rate: f64,
    pub judge: usize,
    pub counts: [u32; 6],
    pub pts: f64,
    pub judged: u32,
    pub combo: u32,
    pub max: u32,
    pub drops: u32,
    pub hp: f64,
    pub failed: Option<f64>,
    pub hits: Vec<(f64, Option<f64>)>,
    pub tails: Vec<(f64, Option<f64>)>,
    pub errs: Vec<(f64, f64)>,
    pub last: Option<usize>,
    pub last_at: f64,
    pub now: f64,
    pub end: f64,
    pub start: f64,
    pub hit_at: Vec<f64>,
    pub hold_fx: Vec<bool>,
    pub tempo: Vec<Tempo>,
    pub noise: u8,
    pub travel: Option<Travel>,
    pub mines: Vec<Vec<Mine>>,
    pub mh: Vec<usize>,
    pub boom: u32, // what skins light up and play for a hit. noise: 1 hit, 2 combo break
}

/// Small and fast random numbers, only for shuffling lanes.
fn shuffle(k: usize, mut seed: u64) -> Vec<usize> {
    let mut to: Vec<usize> = (0..k).collect();
    loop {
        for i in (1..k).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            to.swap(i, (seed % (i as u64 + 1)) as usize)
        }
        if to.iter().enumerate().any(|(i, x)| i != *x) {
            return to;
        }
    }
}

impl Run {
    pub fn new(
        song: &Song,
        chart: &Chart,
        auto: bool,
        rate: f64,
        judge: usize,
        rel: bool,
        mods: Mods,
        seed: u64,
        extra: &Extras,
    ) -> Run {
        let travel = (mods.sv && extra.sv.len() > 1).then(|| Travel::new(extra.sv.clone()));
        let far = |t: f64| travel.as_ref().map_or(t, |x| x.at(t));
        let k = chart.keys;
        let mut to: Vec<usize> = if mods.random {
            shuffle(k, seed | 1)
        } else {
            (0..k).collect()
        };
        if mods.mirror {
            for x in &mut to {
                *x = k - 1 - *x
            }
        }
        let bl = song.tempo_of(chart);
        let mut lanes: Vec<Vec<Live>> = vec![vec![]; k];
        for n in &chart.notes {
            lanes[to[n.lane]].push(Live {
                t: n.t,
                end: if mods.noholds { 0. } else { n.end },
                state: State::Waiting,
                life: 1.,
                row: crate::skin::snap_row(beat_at(bl, n.t)),
                p: 0.,
                pe: 0.,
            })
        }
        let mut mines: Vec<Vec<Mine>> = vec![vec![]; k];
        if mods.mines {
            for (t, c) in &extra.mines {
                if *c < k {
                    mines[to[*c]].push(Mine {
                        t: *t,
                        p: far(*t),
                        done: false,
                    })
                }
            }
        }
        if mods.fullholds {
            let bl = song.tempo_of(chart);
            for l in &mut lanes {
                for i in 0..l.len().saturating_sub(1) {
                    let x = l[i + 1].t;
                    if l[i].end == 0. {
                        let e = x - (15. / bl[seg_at(bl, x)].bpm).max(0.05);
                        if e - l[i].t >= 0.06 {
                            l[i].end = e
                        }
                    }
                }
            }
        }
        for n in lanes.iter_mut().flatten() {
            n.p = far(n.t);
            n.pe = if n.end > 0. { far(n.end) } else { 0. }
        }
        let end = lanes.iter().flatten().fold(0f64, |a, n| a.max(n.t).max(n.end));
        let start = lanes.iter().flatten().fold(f64::MAX, |a, n| a.min(n.t));
        Run {
            osu_on: false,
            od: extra.od.unwrap_or(8.),
            osu_pts: 0.,
            osu_n: 0,
            grip: vec![0.; k],
            head: vec![0; k],
            down: vec![false; k],
            up: vec![-9.; k],
            lanes,
            w: Windows::new(judge),
            mods,
            auto,
            rel,
            rate,
            judge,
            counts: [0; 6],
            pts: 0.,
            judged: 0,
            combo: 0,
            max: 0,
            drops: 0,
            hp: 1.,
            failed: None,
            hits: vec![],
            tails: vec![],
            errs: vec![],
            last: None,
            last_at: -9.,
            now: -2.,
            end,
            start,
            hit_at: vec![-9.; k],
            hold_fx: vec![false; k],
            tempo: bl.to_vec(),
            noise: 0,
            travel,
            mines,
            mh: vec![0; k],
            boom: 0,
        }
    }

    /// The accuracy picked in Settings.
    pub fn percent(&self) -> f64 {
        if self.osu_on {
            self.osu()
        } else {
            self.wife()
        }
    }

    pub fn osu(&self) -> f64 {
        if self.osu_n == 0 {
            100.
        } else {
            (self.osu_pts / (self.osu_n as f64 * 300.) * 100.).clamp(0., 100.)
        }
    }

    fn osu_add(&mut self, v: f64) {
        self.osu_pts += v;
        self.osu_n += 1
    }

    pub fn wife(&self) -> f64 {
        if self.judged == 0 {
            100.
        } else {
            (self.pts / (self.judged as f64 * 2.) * 100.).max(0.)
        }
    }

    fn hurt(&mut self, by: f64, slip: bool) {
        if self.auto {
            return;
        }
        self.hp = (self.hp - by).clamp(0., 1.);
        if ((self.mods.health && self.hp <= 0.) || (slip && (self.mods.sudden || self.mods.perfect)))
            && self.failed.is_none()
        {
            self.failed = Some(self.now)
        }
    }

    /// Where the scroll is at a moment.
    pub fn far(&self, t: f64) -> f64 {
        self.travel.as_ref().map_or(t, |x| x.at(t))
    }

    /// Etterna's price for a mine.
    fn boom(&mut self, c: usize, i: usize) {
        self.mines[c][i].done = true;
        self.boom += 1;
        self.pts -= 7.;
        self.combo = 0;
        self.noise |= 2;
        self.hurt(0.16, true)
    }

    fn drop_hold(&mut self) {
        self.drops += 1;
        if !self.rel {
            self.hurt(0.08, true)
        }
    }

    fn score(&mut self, j: usize, d: f64, now: f64, tail: bool) {
        self.hurt(
            [-0.008, -0.008, -0.004, 0., 0.04, 0.08][j],
            j == 5 || (self.mods.perfect && j > 1),
        );
        self.counts[j] += 1;
        self.judged += 1;
        self.pts += if j == 5 { -5.5 } else { self.w.points(d) };
        self.last = Some(j);
        self.last_at = now;
        if j < 3 {
            self.combo += 1;
            self.max = self.max.max(self.combo)
        } else {
            if self.combo >= 20 {
                self.noise |= 2
            }
            self.combo = 0
        }
        let e = (now, if j == 5 { None } else { Some(d) });
        if tail {
            self.tails.push(e)
        } else {
            self.hits.push(e)
        }
        if j < 5 {
            self.errs.push((d, now));
            if self.errs.len() > 20 {
                self.errs.remove(0);
            }
        }
    }

    pub fn press(&mut self, c: usize, now: f64) {
        if self.down[c] {
            return;
        }
        self.down[c] = true;
        let (mut best, mut bd) = (None, self.w.win[4]);
        for i in self.head[c]..self.lanes[c].len() {
            let n = self.lanes[c][i];
            if n.state == State::Holding {
                return;
            }
            if n.state != State::Waiting {
                continue;
            } // regrabbing a hold never eats the next note
            if (n.t - now) / self.rate > self.w.win[4] {
                break;
            }
            let d = (now - n.t).abs() / self.rate;
            if d <= bd {
                bd = d;
                best = Some(i)
            }
        }
        if self.mods.mines {
            if let Some(i) = (self.mh[c]..(self.mh[c] + 3).min(self.mines[c].len()))
                .find(|&i| !self.mines[c][i].done && (now - self.mines[c][i].t).abs() / self.rate <= 0.075)
            {
                if best.is_none() || (now - self.mines[c][i].t).abs() / self.rate < bd {
                    return self.boom(c, i);
                }
            }
        }
        let Some(i) = best else { return };
        let d = (now - self.lanes[c][i].t) / self.rate;
        let j = self.w.grade(d);
        self.score(j, d, now, false);
        if self.rel && self.lanes[c][i].end > 0. {
            self.grip[c] = d
        } else {
            let v = osu_note(d, self.od);
            self.osu_add(v);
            self.grip[c] = v
        }
        let n = &mut self.lanes[c][i];
        n.state = if n.end > 0. { State::Holding } else { State::Done };
        n.life = 1.;
        self.hold_fx[c] = n.end > 0.;
        self.hit_at[c] = now;
        self.noise |= 1;
    }

    /// With timed releases on, letting go is judged like a hit, with windows half as big again.
    pub fn release(&mut self, c: usize, now: f64) {
        self.down[c] = false;
        if !self.rel {
            return;
        }
        if let Some(i) = (self.head[c]..self.lanes[c].len()).find(|&i| self.lanes[c][i].state == State::Holding) {
            let d = (now - self.lanes[c][i].end) / self.rate / 1.5;
            self.let_go(c, i, d, now)
        }
    }

    fn let_go(&mut self, c: usize, i: usize, d: f64, now: f64) {
        self.hold_fx[c] = false;
        if d < -self.w.win[4] {
            self.lanes[c][i].state = State::Dropped;
            self.drop_hold();
            self.score(5, 0., now, true);
            self.osu_add(0.);
            return;
        }
        let j = self.w.grade(d);
        self.lanes[c][i].state = State::Done;
        self.score(j, d, now, true);
        let v = osu_hold(self.grip[c], d * 1.5, self.od);
        self.osu_add(v)
    }

    pub fn update(&mut self, now: f64) {
        let dt = (now - self.now).max(0.) / self.rate;
        self.now = now;
        for c in 0..self.lanes.len() {
            while let Some(m) = self.mines[c].get(self.mh[c]).copied().filter(|m| m.t <= now) {
                if !m.done && self.down[c] && !self.auto && now - m.t < 0.1 * self.rate {
                    self.boom(c, self.mh[c])
                }
                self.mh[c] += 1
            }
            if self.auto {
                let mut hold = false;
                let mut i = self.head[c];
                while i < self.lanes[c].len() && self.lanes[c][i].t <= now {
                    let t = self.lanes[c][i].t;
                    if self.lanes[c][i].state == State::Waiting {
                        self.down[c] = false;
                        self.press(c, t);
                        self.up[c] = t + 0.07
                    }
                    if self.lanes[c][i].state == State::Holding {
                        hold = true
                    }
                    i += 1
                }
                self.down[c] = hold || now < self.up[c];
            }
            for i in self.head[c]..self.lanes[c].len() {
                let n = self.lanes[c][i];
                if n.t > now {
                    break;
                }
                if n.state == State::Waiting && (now - n.t) / self.rate > self.w.win[4] {
                    self.lanes[c][i].state = State::Missed;
                    self.score(5, 0., now, false);
                    self.osu_add(0.);
                    if n.end > 0. {
                        self.drop_hold();
                        if self.rel {
                            self.score(5, 0., now, true)
                        } else {
                            self.pts -= 4.5
                        }
                    }
                }
                if self.lanes[c][i].state == State::Holding {
                    if now >= n.end && (!self.rel || self.auto) {
                        if self.rel {
                            self.let_go(c, i, 0., now)
                        } else {
                            self.lanes[c][i].state = State::Done;
                            self.hold_fx[c] = false
                        }
                    } else if self.rel && self.down[c] && (now - n.end) / self.rate / 1.5 > self.w.win[4] {
                        let w = self.w.win[4];
                        self.let_go(c, i, w, now)
                    }
                    // held on far too long
                    else if self.down[c] {
                        self.lanes[c][i].life = 1.
                    } else {
                        self.lanes[c][i].life -= dt / 0.25;
                        if self.lanes[c][i].life <= 0. {
                            self.lanes[c][i].state = State::Dropped;
                            self.hold_fx[c] = false;
                            self.drop_hold();
                            if self.rel {
                                self.score(5, 0., now, true);
                                self.osu_add(0.)
                            } else {
                                self.pts -= 4.5;
                                self.combo = 0;
                                self.osu_pts -= self.grip[c]
                            }
                        }
                    } // a quarter second to grab it again
                }
            }
            while let Some(n) = self.lanes[c].get(self.head[c]) {
                if n.state == State::Done
                    || (matches!(n.state, State::Missed | State::Dropped) && now > n.t.max(n.end) + 0.6)
                {
                    self.head[c] += 1
                } else {
                    break;
                }
            }
        }
    }

    /// Starts over from a point, as if nothing was played.
    pub fn rewind(&mut self, now: f64) {
        for l in &mut self.lanes {
            for n in l {
                n.state = State::Waiting;
                n.life = 1.
            }
        }
        self.head.fill(0);
        self.mh.fill(0);
        for m in self.mines.iter_mut().flatten() {
            m.done = false
        }
        self.down.fill(false);
        self.up.fill(-9.);
        self.hit_at.fill(-9.);
        self.hold_fx.fill(false);
        self.counts = [0; 6];
        self.pts = 0.;
        self.osu_pts = 0.;
        self.osu_n = 0;
        self.judged = 0;
        self.combo = 0;
        self.hits.clear();
        self.tails.clear();
        self.errs.clear();
        self.last = None;
        self.last_at = -9.;
        self.skip_to(now)
    }

    /// Skips everything before a point, for previews.
    pub fn skip_to(&mut self, now: f64) {
        for l in &mut self.lanes {
            for n in l {
                if n.t.max(n.end) < now {
                    n.state = State::Done
                }
            }
        }
        self.now = now
    }
}

pub fn grade(p: f64) -> &'static str {
    if p >= 99.955 {
        "AAAA"
    } else if p >= 99.7 {
        "AAA"
    } else if p >= 93. {
        "AA"
    } else if p >= 80. {
        "A"
    } else if p >= 70. {
        "B"
    } else if p >= 60. {
        "C"
    } else {
        "D"
    }
}
