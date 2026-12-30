//! One attempt at one chart: judging, holds, health and mods. No drawing and no sound in here, so it can be tested
//! on its own.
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

    /// The mods as text. Scores are saved under it, so it can't change.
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
    pub time: f64,
    pub end: f64,
    pub state: State,
    pub life: f64,
    pub snap: u8,
    pub place: f64,
    pub place_end: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Mine {
    pub time: f64,
    pub place: f64,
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
    changes: Vec<(f64, f64)>,
    places: Vec<f64>,
}

impl Travel {
    pub fn new(l: Vec<(f64, f64)>) -> Travel {
        let mut p = vec![0.];
        for i in 1..l.len() {
            p.push(p[i - 1] + (l[i].0 - l[i - 1].0) * l[i - 1].1)
        }
        Travel { changes: l, places: p }
    }

    pub fn at(&self, t: f64) -> f64 {
        let i = self.changes.partition_point(|x| x.0 <= t).saturating_sub(1);
        self.changes[0].0 + self.places[i] + (t - self.changes[i].0) * self.changes[i].1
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
    pub limits: [f64; 5],
    scale: f64,
}

impl Windows {
    pub fn new(judge: usize) -> Self {
        let s = SCALE[judge.clamp(1, 9)];
        Windows {
            limits: [0.0225 * s, 0.045 * s, 0.09 * s, 0.135 * s, 0.18 * s.max(1.)],
            scale: s,
        }
    }

    /// Every millisecond counts: 2 is perfect, -5.5 is a miss.
    pub fn points(&self, seconds: f64) -> f64 {
        let (offset_ms, scale) = (seconds.abs() * 1000., self.scale);
        let (zero, spread, max) = (65. * scale.powf(0.75), 22.7 * scale.powf(0.75), 180. * scale);
        if offset_ms <= 5. * scale {
            2.
        } else if offset_ms <= zero {
            2. * erf((zero - offset_ms) / spread)
        } else if offset_ms <= max {
            -5.5 * (offset_ms - zero) / (max - zero)
        } else {
            -5.5
        }
    }

    fn grade(&self, offset: f64) -> usize {
        let mut judgment = 0;
        while judgment < 4 && offset.abs() > self.limits[judgment] {
            judgment += 1
        }
        judgment
    }
}

/// osu!mania's accuracy (ScoreV1): 300, 200, 100, 50 or nothing for each note, from the chart's overall difficulty.
fn osu_windows(od: f64) -> [f64; 5] {
    [
        16.,
        (64. - 3. * od).floor(),
        (97. - 3. * od).floor(),
        (127. - 3. * od).floor(),
        (151. - 3. * od).floor(),
    ]
}

/// What osu! gives for each of its judgments: MAX, 300, 200, 100, 50 and a miss.
pub const OSU_VALUES: [f64; 6] = [300., 300., 200., 100., 50., 0.];
pub const OSU_NAMES: [&str; 6] = ["MAX", "300", "200", "100", "50", "Miss"];

/// osu!'s windows in seconds, for the graph.
pub fn osu_limits(od: f64) -> [f64; 5] {
    let mut l = osu_windows(od);
    l[1] = l[1].max(l[0]);
    l.map(|x| x / 1000.)
}

/// Which of osu!'s judgments a note gets. A 50 only exists for early hits.
pub fn osu_note(offset: f64, od: f64) -> usize {
    let (error_ms, windows) = ((offset.abs() * 1000.).round(), osu_windows(od));
    if error_ms <= windows[0] {
        0
    } else if error_ms <= windows[1] {
        1
    } else if error_ms <= windows[2] {
        2
    } else if error_ms <= windows[3] {
        3
    } else if error_ms <= windows[4] && offset < 0. {
        4
    } else {
        5
    }
}

/// A hold in osu! gets one judgment, from the press and the release together.
pub fn osu_hold(head: f64, tail: f64, od: f64) -> usize {
    let (head_ms, tail_ms, windows) = (
        (head.abs() * 1000.).round(),
        (tail.abs() * 1000.).round(),
        osu_windows(od),
    );
    if tail < 0. && tail_ms > windows[4] {
        return 5;
    }
    let both = head_ms + tail_ms;
    if head_ms <= windows[0] * 1.2 && both <= windows[0] * 2.4 {
        0
    } else if head_ms <= windows[1] * 1.1 && both <= windows[1] * 2.2 {
        1
    } else if head_ms <= windows[2] && both <= windows[2] * 2. {
        2
    } else if head_ms <= windows[3] && both <= windows[3] * 2. {
        3
    } else {
        4
    }
}

/// osu!'s accuracy, from how often you got each judgment.
pub fn osu_percent(counts: &[u32; 6]) -> f64 {
    let all: u32 = counts.iter().sum();
    if all == 0 {
        return 100.;
    }
    let got: f64 = OSU_VALUES.iter().zip(counts).map(|(v, n)| v * *n as f64).sum();
    (got / (all as f64 * 300.) * 100.).clamp(0., 100.)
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

/// One attempt at a chart, from the first note to the last.
pub struct Run {
    /// Show osu! accuracy instead of Etterna's.
    pub osu_on: bool,
    /// Overall difficulty, only for osu! accuracy.
    pub od: f64,
    /// The same run in osu!'s judgments.
    pub osu_counts: [u32; 6],
    osu_last: Option<usize>,
    /// How the start of the hold in each lane was hit, for osu! accuracy: how far off, or its judgment without timed
    /// releases.
    grip: Vec<f64>,
    /// Every note, one list per lane, in order.
    pub lanes: Vec<Vec<Live>>,
    /// The first note in each lane that still matters.
    pub head: Vec<usize>,
    /// Which keys are held.
    pub down: Vec<bool>,
    auto_release_at: Vec<f64>,
    pub windows: Windows,
    pub mods: Mods,
    pub auto: bool,
    /// An old run played back.
    pub replay: bool,
    /// What the player did, for the replay.
    pub keys: Vec<crate::replay::Key>,
    /// What Random mixed the lanes with.
    pub seed: u64,
    /// For previews: autoplay hits like a person, going through every judgment. This is how many seconds each one lasts.
    pub show: Option<f64>,
    /// Where in the wave of judgments a preview is, so it goes on where it was when the notes start over.
    pub show_from: f64,
    /// Whether letting go of a hold is judged too.
    pub timed_releases: bool,
    /// Song speed. Judging always uses real time.
    pub rate: f64,
    /// 1 is the loosest, 4 is standard, 9 is the strictest.
    pub judge: usize,
    /// How many of each judgment, from Marvelous to Miss.
    pub counts: [u32; 6],
    /// Wife3 points. Two per note is perfect.
    pub points: f64,
    pub judged: u32,
    pub combo: u32,
    pub best_combo: u32,
    /// Holds that were let go too early.
    pub drops: u32,
    pub health: f64,
    /// When the run was failed, if it was.
    pub failed: Option<f64>,
    /// When every note was judged and how far off it was. None is a miss.
    pub hits: Vec<(f64, Option<f64>)>,
    /// The same for hold ends, with timed releases on.
    pub tails: Vec<(f64, Option<f64>)>,
    pub errs: Vec<(f64, f64)>,
    /// The newest judgment.
    pub last: Option<usize>,
    pub last_at: f64,
    /// Where the song is, in seconds.
    pub now: f64,
    pub end: f64,
    pub start: f64,
    pub hit_at: Vec<f64>,
    pub hold_fx: Vec<bool>,
    pub tempo: Vec<Tempo>,
    pub noise: u8,
    pub travel: Option<Travel>,
    pub mines: Vec<Vec<Mine>>,
    pub next_mine: Vec<usize>,
    pub mines_hit: u32, // what skins light up and play for a hit. noise: 1 hit, 2 combo break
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
                time: n.time,
                end: if mods.noholds { 0. } else { n.end },
                state: State::Waiting,
                life: 1.,
                snap: crate::skin::snap_row(beat_at(bl, n.time)),
                place: 0.,
                place_end: 0.,
            })
        }
        let mut mines: Vec<Vec<Mine>> = vec![vec![]; k];
        if mods.mines {
            for (t, c) in &extra.mines {
                if *c < k {
                    mines[to[*c]].push(Mine {
                        time: *t,
                        place: far(*t),
                        done: false,
                    })
                }
            }
        }
        if mods.fullholds {
            let bl = song.tempo_of(chart);
            for l in &mut lanes {
                for i in 0..l.len().saturating_sub(1) {
                    let x = l[i + 1].time;
                    if l[i].end == 0. {
                        let e = x - (15. / bl[seg_at(bl, x)].bpm).max(0.05);
                        if e - l[i].time >= 0.06 {
                            l[i].end = e
                        }
                    }
                }
            }
        }
        for n in lanes.iter_mut().flatten() {
            n.place = far(n.time);
            n.place_end = if n.end > 0. { far(n.end) } else { 0. }
        }
        let end = lanes.iter().flatten().fold(0f64, |a, n| a.max(n.time).max(n.end));
        let start = lanes.iter().flatten().fold(f64::MAX, |a, n| a.min(n.time));
        Run {
            osu_on: false,
            od: extra.od.unwrap_or(8.),
            osu_counts: [0; 6],
            osu_last: None,
            grip: vec![0.; k],
            head: vec![0; k],
            down: vec![false; k],
            auto_release_at: vec![-9.; k],
            lanes,
            windows: Windows::new(judge),
            mods,
            auto,
            replay: false,
            keys: vec![],
            seed,
            show: None,
            show_from: 0.,
            timed_releases: rel,
            rate,
            judge,
            counts: [0; 6],
            points: 0.,
            judged: 0,
            combo: 0,
            best_combo: 0,
            drops: 0,
            health: 1.,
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
            next_mine: vec![0; k],
            mines_hit: 0,
        }
    }

    /// The accuracy picked in Settings.
    pub fn percent(&self) -> f64 {
        if self.show.is_some() {
            // Etterna's would be stuck at 0 with this many misses
            let points = [6., 6., 4., 2., 1., 0.];
            let sum: f64 = points.iter().zip(self.counts).map(|(x, n)| x * n as f64).sum();
            return sum / (self.judged.max(1) as f64 * 6.) * 100.;
        }
        if self.osu_on {
            self.osu()
        } else {
            self.wife()
        }
    }

    pub fn osu(&self) -> f64 {
        osu_percent(&self.osu_counts)
    }

    fn osu_add(&mut self, judgment: usize) {
        self.osu_counts[judgment] += 1;
        self.osu_last = Some(judgment)
    }

    /// What the player sees: the names, how often each was hit, and the last one. In osu!'s terms with osu! accuracy.
    pub fn seen(&self) -> (&'static [&'static str; 6], &[u32; 6], Option<usize>) {
        if self.osu_on {
            (&OSU_NAMES, &self.osu_counts, self.osu_last)
        } else {
            (&NAMES, &self.counts, self.last)
        }
    }

    /// The windows that go with it.
    pub fn seen_limits(&self) -> [f64; 5] {
        if self.osu_on {
            osu_limits(self.od)
        } else {
            self.windows.limits
        }
    }

    pub fn wife(&self) -> f64 {
        if self.judged == 0 {
            100.
        } else {
            (self.points / (self.judged as f64 * 2.) * 100.).max(0.)
        }
    }

    fn hurt(&mut self, amount: f64, slip: bool) {
        if self.auto {
            return;
        }
        self.health = (self.health - amount).clamp(0., 1.);
        if ((self.mods.health && self.health <= 0.) || (slip && (self.mods.sudden || self.mods.perfect)))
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
        self.mines_hit += 1;
        self.points -= 7.;
        self.combo = 0;
        self.noise |= 2;
        self.hurt(0.16, true)
    }

    fn drop_hold(&mut self) {
        self.drops += 1;
        if !self.timed_releases {
            self.hurt(0.08, true)
        }
    }

    fn score(&mut self, judgment: usize, offset: f64, now: f64, tail: bool) {
        self.hurt(
            [-0.008, -0.008, -0.004, 0., 0.04, 0.08][judgment],
            judgment == 5 || (self.mods.perfect && judgment > 1),
        );
        self.counts[judgment] += 1;
        self.judged += 1;
        self.points += if judgment == 5 {
            -5.5
        } else {
            self.windows.points(offset)
        };
        self.last = Some(judgment);
        self.last_at = now;
        if judgment < 3 {
            self.combo += 1;
            self.best_combo = self.best_combo.max(self.combo)
        } else {
            if self.combo >= 20 {
                self.noise |= 2
            }
            if self.show.is_none() || judgment == 5 {
                self.combo = 0
            }
        }
        let entry = (now, if judgment == 5 { None } else { Some(offset) });
        if tail {
            self.tails.push(entry)
        } else {
            self.hits.push(entry)
        }
        if judgment < 5 {
            self.errs.push((offset, now));
            if self.errs.len() > 20 {
                self.errs.remove(0);
            }
        }
    }

    pub fn press(&mut self, column: usize, now: f64) {
        if self.down[column] {
            return;
        }
        self.down[column] = true;
        let (mut best, mut best_offset) = (None, self.windows.limits[4]);
        for index in self.head[column]..self.lanes[column].len() {
            let note = self.lanes[column][index];
            if note.state == State::Holding {
                return;
            }
            if note.state != State::Waiting {
                continue;
            } // regrabbing a hold never eats the next note
            if (note.time - now) / self.rate > self.windows.limits[4] {
                break;
            }
            let offset = (now - note.time).abs() / self.rate;
            if offset <= best_offset {
                best_offset = offset;
                best = Some(index)
            }
        }
        if self.mods.mines {
            if let Some(index) = (self.next_mine[column]..(self.next_mine[column] + 3).min(self.mines[column].len()))
                .find(|&index| {
                    !self.mines[column][index].done && (now - self.mines[column][index].time).abs() / self.rate <= 0.075
                })
            {
                if best.is_none() || (now - self.mines[column][index].time).abs() / self.rate < best_offset {
                    return self.boom(column, index);
                }
            }
        }
        if let Some(index) = best {
            self.hit(column, index, now)
        }
    }

    fn hit(&mut self, column: usize, index: usize, now: f64) {
        let offset = (now - self.lanes[column][index].time) / self.rate;
        let judgment = self.windows.grade(offset);
        self.score(judgment, offset, now, false);
        let osu = osu_note(offset, self.od);
        if self.timed_releases && self.lanes[column][index].end > 0. {
            self.grip[column] = offset;
            self.osu_last = Some(osu)
        } else {
            self.osu_add(osu);
            self.grip[column] = osu as f64
        }
        let note = &mut self.lanes[column][index];
        note.state = if note.end > 0. { State::Holding } else { State::Done };
        note.life = 1.;
        self.hold_fx[column] = note.end > 0.;
        self.hit_at[column] = now;
        self.noise |= 1;
    }

    /// With timed releases on, letting go is judged like a hit, with windows half as big again.
    pub fn release(&mut self, column: usize, now: f64) {
        self.down[column] = false;
        if !self.timed_releases {
            return;
        }
        if let Some(index) = (self.head[column]..self.lanes[column].len())
            .find(|&index| self.lanes[column][index].state == State::Holding)
        {
            let offset = (now - self.lanes[column][index].end) / self.rate / 1.5;
            self.let_go(column, index, offset, now)
        }
    }

    fn let_go(&mut self, column: usize, index: usize, offset: f64, now: f64) {
        self.hold_fx[column] = false;
        if offset < -self.windows.limits[4] {
            self.lanes[column][index].state = State::Dropped;
            self.drop_hold();
            self.score(5, 0., now, true);
            self.osu_add(5);
            return;
        }
        let judgment = self.windows.grade(offset);
        self.lanes[column][index].state = State::Done;
        self.score(judgment, offset, now, true);
        let value = osu_hold(self.grip[column], offset * 1.5, self.od);
        self.osu_add(value)
    }

    pub fn update(&mut self, now: f64) {
        let passed = (now - self.now).max(0.) / self.rate;
        self.now = now;
        for column in 0..self.lanes.len() {
            while let Some(mine) = self.mines[column]
                .get(self.next_mine[column])
                .copied()
                .filter(|mine| mine.time <= now)
            {
                if !mine.done && self.down[column] && !self.auto && now - mine.time < 0.1 * self.rate {
                    self.boom(column, self.next_mine[column])
                }
                self.next_mine[column] += 1
            }
            if let (true, Some(seconds)) = (self.auto, self.show) {
                self.show_off(column, now, seconds)
            } else if self.auto {
                let mut hold = false;
                let mut index = self.head[column];
                while index < self.lanes[column].len() && self.lanes[column][index].time <= now {
                    let t = self.lanes[column][index].time;
                    if self.lanes[column][index].state == State::Waiting {
                        self.down[column] = false;
                        self.press(column, t);
                        self.auto_release_at[column] = t + 0.07
                    }
                    if self.lanes[column][index].state == State::Holding {
                        hold = true
                    }
                    index += 1
                }
                self.down[column] = hold || now < self.auto_release_at[column];
            }
            for index in self.head[column]..self.lanes[column].len() {
                let note = self.lanes[column][index];
                if note.time > now {
                    break;
                }
                if note.state == State::Waiting && (now - note.time) / self.rate > self.windows.limits[4] {
                    self.lanes[column][index].state = State::Missed;
                    self.score(5, 0., now, false);
                    self.osu_add(5);
                    if note.end > 0. {
                        self.drop_hold();
                        if self.timed_releases {
                            self.score(5, 0., now, true)
                        } else {
                            self.points -= 4.5
                        }
                    }
                }
                if self.lanes[column][index].state == State::Holding {
                    if now >= note.end && (!self.timed_releases || self.auto) {
                        if self.timed_releases {
                            self.let_go(column, index, 0., now)
                        } else {
                            self.lanes[column][index].state = State::Done;
                            self.hold_fx[column] = false
                        }
                    } else if self.timed_releases
                        && self.down[column]
                        && (now - note.end) / self.rate / 1.5 > self.windows.limits[4]
                    {
                        let window = self.windows.limits[4];
                        self.let_go(column, index, window, now)
                    }
                    // held on far too long
                    else if self.down[column] {
                        self.lanes[column][index].life = 1.
                    } else {
                        self.lanes[column][index].life -= passed / 0.25;
                        if self.lanes[column][index].life <= 0. {
                            self.lanes[column][index].state = State::Dropped;
                            self.hold_fx[column] = false;
                            self.drop_hold();
                            if self.timed_releases {
                                self.score(5, 0., now, true);
                                self.osu_add(5)
                            } else {
                                self.points -= 4.5;
                                self.combo = 0;
                                // what the press got doesn't stand
                                let was = self.grip[column] as usize;
                                self.osu_counts[was] = self.osu_counts[was].saturating_sub(1);
                                self.osu_add(5)
                            }
                        }
                    } // a quarter second to grab it again
                }
            }
            while let Some(note) = self.lanes[column].get(self.head[column]) {
                if note.state == State::Done
                    || (matches!(note.state, State::Missed | State::Dropped) && now > note.time.max(note.end) + 0.6)
                {
                    self.head[column] += 1
                } else {
                    break;
                }
            }
        }
    }

    /// How far off a note is hit in a preview. None is a miss. It goes like a wave: from Marvelous down to Miss and back
    /// up, first late and then early.
    fn shown(&self, time: f64, seconds: f64) -> Option<f64> {
        const HALF: f64 = 11.;
        let at = ((time + self.show_from) / seconds).rem_euclid(HALF * 2.);
        let side = if at < HALF { 1. } else { -1. };
        let down = (at % HALF).min(HALF - at % HALF);
        let judgment = down as usize;
        let limits = &self.windows.limits;
        let end = limits.get(judgment)?;
        let start = if judgment > 0 { limits[judgment - 1] } else { 0. };
        Some((start + (end - start) * down.fract()) * side)
    }

    fn show_off(&mut self, column: usize, now: f64, seconds: f64) {
        let mut hold = false;
        for index in self.head[column]..self.lanes[column].len() {
            let note = self.lanes[column][index];
            if (note.time - now) / self.rate > self.windows.limits[4] {
                break;
            }
            if note.state == State::Waiting {
                if let Some(offset) = self.shown(note.time, seconds) {
                    let at = note.time + offset * self.rate;
                    if at <= now {
                        self.hit(column, index, at);
                        self.auto_release_at[column] = at + 0.07
                    }
                }
            }
            hold |= self.lanes[column][index].state == State::Holding
        }
        self.down[column] = hold || now < self.auto_release_at[column]
    }

    /// Starts over from a point, as if nothing was played.
    pub fn rewind(&mut self, now: f64) {
        self.show_from += self.now - now;
        for l in &mut self.lanes {
            for n in l {
                n.state = State::Waiting;
                n.life = 1.
            }
        }
        self.head.fill(0);
        self.next_mine.fill(0);
        for m in self.mines.iter_mut().flatten() {
            m.done = false
        }
        self.down.fill(false);
        self.auto_release_at.fill(-9.);
        self.hit_at.fill(-9.);
        self.hold_fx.fill(false);
        self.counts = [0; 6];
        self.points = 0.;
        self.osu_counts = [0; 6];
        self.osu_last = None;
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
                if n.time.max(n.end) < now {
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
