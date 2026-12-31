//! Songs from Friday Night Funkin' mods the way they look there: both sides, the two who sing, and their own words for a
//! hit. Off unless you want it. The add-on in the folder `fnf` gets all of it out of a mod, this only shows it.
//! Only the pictures of the song you play are loaded.
use crate::{
    game::{Run, State},
    gfx::*,
    skin::Image,
};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Idle, then singing left, down, up and right, then missing each of those.
pub const POSES: [&str; 9] = [
    "idle",
    "singLEFT",
    "singDOWN",
    "singUP",
    "singRIGHT",
    "singLEFTmiss",
    "singDOWNmiss",
    "singUPmiss",
    "singRIGHTmiss",
];
pub fn num(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        .unwrap_or(0.)
}

pub fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], |l| l)
}

pub fn word<'a>(v: &'a Value) -> &'a str {
    v.as_str().map_or("", |s| s.trim())
}

/// The same song is written "Dad Battle", "dad-battle" and "dadbattle".
pub fn plain(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

// ---------- keeping them

const SIDES: [&str; 3] = ["you", "enemy", "arrows"];

/// The files that go along with a song: who you are, the enemy, and their arrows.
pub fn file(folder: &str, side: usize) -> String {
    format!("{folder}{}.cast", SIDES[side])
}

/// Keeps all three of a song. Someone who sings in many songs is kept once. True if there was anything new.
pub fn keep_all(home: &Path, song: &Path, get: impl Fn(usize) -> Option<Vec<u8>>) -> bool {
    let all = home.join("cast");
    let mut new = false;
    for side in 0..3 {
        let to = song.join(SIDES[side]);
        // a "?" is someone we only know by name
        let had = std::fs::read_to_string(&to).unwrap_or_default();
        if !had.is_empty() && !had.starts_with('?') {
            continue;
        }
        let Some(b) = get(side) else { continue };
        let line = b.split(|c| *c == b'\n').next().unwrap_or(&[]);
        let name = serde_json::from_slice::<Value>(line).map_or(String::new(), |v| word(&v["name"]).into());
        let name = format!("{}-{}", SIDES[side], plain(&name));
        let is = if line.len() == b.len() {
            format!("?{name}")
        } else {
            let id = format!("{:016x}", crate::store::hash_bytes(&b));
            let _ = std::fs::create_dir_all(&all);
            if !all.join(&id).exists() && std::fs::write(all.join(&id), &b).is_err() {
                continue;
            }
            let by_name = all.join(format!("{name}.txt"));
            if !by_name.exists() {
                let _ = std::fs::write(by_name, &id);
            }
            new = true;
            id
        };
        let _ = std::fs::write(to, is);
    }
    new
}

/// Whether a song is from one of those mods, and came with all of this.
pub fn is_theirs(song: &Path) -> bool {
    SIDES.iter().any(|s| song.join(s).exists())
}

/// Where the ones of a song are.
pub fn find(home: &Path, song: &Path) -> [Option<PathBuf>; 3] {
    let all = home.join("cast");
    SIDES.map(|s| {
        let id = std::fs::read_to_string(song.join(s)).ok()?;
        let id = match id.strip_prefix('?') {
            Some(name) => std::fs::read_to_string(all.join(format!("{name}.txt")))
                .ok()
                .or_else(|| {
                    // the same one in other clothes is better than nobody
                    let mut l: Vec<PathBuf> = std::fs::read_dir(&all).ok()?.flatten().map(|f| f.path()).collect();
                    l.retain(|p| p.file_name().map_or(false, |n| n.to_string_lossy().starts_with(name)));
                    l.sort_by_key(|p| p.as_os_str().len());
                    std::fs::read_to_string(l.first()?).ok()
                })?,
            None => id,
        };
        Some(all.join(id.trim())).filter(|p| p.is_file())
    })
}

// ---------- on the screen

struct Pose {
    fps: f64,
    /// Where on the picture, from 0 to 1, and where it goes.
    frames: Vec<([f32; 4], [f32; 4])>,
}

/// The board of arrows, see `arrows`.
pub fn load_arrows(p: &Path) -> Option<Image> {
    let b = std::fs::read(p).ok()?;
    let i = b.iter().position(|c| *c == b'\n')?;
    crate::art::load(&b[i + 1..], 8192)
}

pub struct Singer {
    tex: u32,
    body: [f32; 4],
    poses: [Option<Pose>; 9],
}

pub fn load(p: &Path) -> Option<(Singer, Image)> {
    let b = std::fs::read(p).ok()?;
    let i = b.iter().position(|c| *c == b'\n')?;
    let v: Value = serde_json::from_slice(&b[..i]).ok()?;
    let image = crate::art::load(&b[i + 1..], 8192)?;
    let (w, h) = (image.width as f32, image.height as f32);
    let flip = v["flip"] == true;
    let f = |v: &Value| num(v) as f32;
    let mut poses = [const { None }; 9];
    for (i, o) in poses.iter_mut().enumerate() {
        let q = &v["poses"][i.to_string()];
        let frames: Vec<_> = list(&q["frames"])
            .iter()
            .map(|r| {
                let r: Vec<f32> = (0..8).map(|i| f(&r[i])).collect();
                let (a, b) = (r[0] / w, (r[0] + r[2]) / w);
                let (a, b) = if flip { (b, a) } else { (a, b) };
                ([a, r[1] / h, b, (r[1] + r[3]) / h], [r[4], r[5], r[6], r[7]])
            })
            .collect();
        if !frames.is_empty() {
            *o = Some(Pose {
                fps: num(&q["fps"]).max(1.),
                frames,
            })
        }
    }
    let body = [0, 1, 2, 3].map(|i| f(&v["body"][i]));
    (body[2] > 0. && body[3] > 0.).then_some((Singer { tex: 0, body, poses }, image))
}

impl Singer {
    fn draw(&self, p: &mut Pen, pose: usize, since: f64, mid: f32, floor: f32, z: f32) {
        // not everyone has pictures for missing
        let q = self.poses[pose]
            .as_ref()
            .or(self.poses[if pose > 4 { pose - 4 } else { 0 }].as_ref())
            .or(self.poses[0].as_ref());
        let Some(q) = q else { return };
        let i = ((since.max(0.) * q.fps) as usize).min(q.frames.len() - 1);
        let (area, at) = q.frames[i];
        let (x, y) = (
            mid - (self.body[0] + self.body[2] / 2.) * z,
            floor - (self.body[1] + self.body[3]) * z,
        );
        p.picture(
            self.tex,
            x + at[0] * z,
            y + at[1] * z,
            at[2] * z,
            at[3] * z,
            Put {
                texture_area: area,
                ..crate::field::PLAIN
            },
        )
    }
}

/// How they call a hit, what it is worth, and what it does to your health.
const CALLS: [(&str, Rgba, i64, f64); 4] = [
    ("Sick!!", [0.42, 0.88, 1., 1.], 350, 0.015),
    ("Good!", [0.45, 0.92, 0.5, 1.], 200, 0.0075),
    ("Bad", [0.95, 0.75, 0.35, 1.], 100, 0.),
    ("Shit", [0.8, 0.45, 0.35, 1.], 50, -0.01),
];
const CLOSE: [f64; 3] = [0.045, 0.09, 0.135];
const RED: Rgba = [0.9, 0.12, 0.16, 1.];
const GREEN: Rgba = [0.38, 0.95, 0.22, 1.];

/// A song the way it looks in its own game: both sides, who sings, and its own words for a hit.
pub struct Stage {
    pub singers: [Option<Singer>; 2],
    /// Which one you are.
    pub you: usize,
    /// The other side, playing itself.
    pub other: Option<Run>,
    /// Their arrows. Without any, both sides are drawn with your own skin.
    arrows: Option<u32>,
    /// How much of the run is counted already.
    seen: usize,
    score: i64,
    misses: u32,
    health: f64,
    good: f64,
    /// The newest hit, and when it was. 4 is a miss.
    last: Option<(usize, f64)>,
}

/// Which way a lane points.
pub fn way(lane: usize, keys: usize) -> usize {
    let l: &[usize] = match keys {
        5 => &[0, 1, 2, 2, 3],
        6 => &[0, 1, 3, 0, 2, 3],
        7 => &[0, 1, 3, 2, 0, 2, 3],
        _ => &[0, 1, 2, 3],
    };
    l[lane.min(l.len() - 1)]
}

impl Stage {
    pub fn new(singers: [Option<Singer>; 2], you: usize, other: Option<Run>) -> Stage {
        Stage {
            singers,
            you,
            other,
            arrows: None,
            seen: 0,
            score: 0,
            misses: 0,
            health: 0.5,
            good: 0.,
            last: None,
        }
    }

    /// Hands the pictures over, the arrows last. Returns the first and how many, to drop them later.
    pub fn put(&mut self, p: &mut Pen, images: Vec<(usize, Image)>) -> (u32, u32) {
        let (who, l): (Vec<usize>, Vec<Image>) = images.into_iter().unzip();
        let n = l.len() as u32;
        let first = p.add_pictures(l);
        for (i, w) in who.into_iter().enumerate() {
            let tex = first + i as u32;
            match self.singers.get_mut(w) {
                Some(Some(s)) => s.tex = tex,
                Some(None) => {}
                None => self.arrows = Some(tex),
            }
        }
        (first, n)
    }

    /// Keeps up with the run.
    pub fn follow(&mut self, r: &Run) {
        if let Some(o) = &mut self.other {
            if r.now < o.now - 0.001 {
                o.rewind(r.now)
            }
            o.update(r.now)
        }
        if r.hits.len() < self.seen {
            (self.seen, self.score, self.misses, self.health, self.good, self.last) = (0, 0, 0, 0.5, 0., None)
        }
        for (t, off) in &r.hits[self.seen..] {
            let j = match off {
                None => {
                    self.misses += 1;
                    self.score -= 10;
                    self.health -= 0.04;
                    4
                }
                Some(x) => {
                    let j = CLOSE.iter().position(|c| x.abs() <= *c).unwrap_or(3);
                    self.score += CALLS[j].2;
                    self.health += CALLS[j].3;
                    self.good += [1., 0.67, 0.34, 0.][j];
                    j
                }
            };
            self.health = self.health.clamp(0., 1.);
            self.last = Some((j, *t))
        }
        self.seen = r.hits.len()
    }

    /// What someone does right now, by the lanes of their side.
    fn pose(r: &Run, stay: f64, idle: (usize, f64)) -> (usize, f64) {
        let k = r.lanes.len();
        let last = (0..k).max_by(|a, b| r.hit_at[*a].total_cmp(&r.hit_at[*b]));
        let hit = last.map(|c| (r.hit_at[c], c)).filter(|x| x.0 > -5.);
        let miss = r.hits.iter().rev().take(12).find(|x| x.1.is_none()).map(|x| x.0);
        match (hit, miss) {
            (at, Some(m)) if m > at.map_or(f64::MIN, |x| x.0) && (0. ..stay).contains(&(r.now - m)) => {
                (5 + at.map_or(0, |x| way(x.1, k)), r.now - m)
            }
            (Some((t, c)), _) if r.now - t < stay || r.hold_fx[c] => (1 + way(c, k), r.now - t),
            _ => idle,
        }
    }

    /// Who plays a side.
    fn side<'a>(&'a self, i: usize, r: &'a Run) -> Option<&'a Run> {
        if i == self.you {
            Some(r)
        } else {
            self.other.as_ref()
        }
    }

    /// Who sings, and what is behind them. `bare` is when the song has no picture.
    pub fn draw_back(&self, p: &mut Pen, r: &Run, bare: bool, w: f32, h: f32) {
        let beat = r
            .tempo
            .iter()
            .rev()
            .find(|t| t.at <= r.now)
            .or(r.tempo.first())
            .map_or((0., 0.5), |t| (t.at, 60. / t.bpm.max(1.)));
        // four steps, as in the original
        let stay = beat.1.clamp(0.2, 1.);
        let idle = (0, (r.now - beat.0).rem_euclid(beat.1 * 2.));
        // a wall and a floor, or whoever wears black would be gone
        if bare {
            p.rect(0., 0., w, h, grey(46));
            p.rect(0., h * 0.84, w, h * 0.16, grey(36))
        }
        // one size for both, so a giant stays a giant
        let mut z = h;
        for s in self.singers.iter().flatten() {
            z = z.min(h * 0.66 / s.body[3]).min(w * 0.4 / s.body[2])
        }
        for (i, s) in self.singers.iter().enumerate().rev() {
            let Some(s) = s else { continue };
            let mid = if i == 0 { w * 0.72 } else { w * 0.28 };
            let floor = h * 0.93;
            let (pose, since) = self.side(i, r).map_or(idle, |r| Self::pose(r, stay, idle));
            s.draw(p, pose, since, mid, floor, z)
        }
    }

    /// The notes of both sides, the enemy on the left and the player on the right. `own` draws a side with your skin,
    /// when there are no arrows of theirs: whose side it is, and where its middle is, from 0 to 1.
    pub fn draw_notes(
        &self,
        p: &mut Pen,
        r: &Run,
        up: bool,
        speed: f64,
        (w, h): (f32, f32),
        own: impl Fn(&mut Pen, &Run, f32),
    ) {
        for (i, mid) in [(1, 0.247), (0, 0.747)] {
            match (self.side(i, r), self.arrows) {
                (Some(q), Some(tex)) => self.lanes(p, tex, q, w * mid, up, speed, w, h),
                (Some(q), None) => own(p, q, mid),
                _ => {}
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn lanes(&self, p: &mut Pen, tex: u32, r: &Run, mid: f32, up: bool, speed: f64, w: f32, h: f32) {
        let k = r.lanes.len();
        // as big as there, but both sides have to fit
        let size = (h * 0.1556).min(w * 0.46 / k as f32);
        let line = h * 0.147;
        let y_of = |d: f32| if up { line + d } else { h - line - d };
        let px = ((h - line) as f64 / (11.485 / speed) / r.rate) as f32;
        let np = r.far(r.now);
        let x_of = |c: usize| mid + (c as f32 - k as f32 / 2.) * size;
        let cell = |lane: usize, row: usize, from: f32, to: f32| {
            let d = way(lane, k) as f32;
            [d / 4., (row as f32 + from) / 5., (d + 1.) / 4., (row as f32 + to) / 5.]
        };
        let show = |p: &mut Pen, area: [f32; 4], x: f32, y: f32, s: f32, tall: f32, see: f32, light: bool| {
            let o = Put {
                texture_area: area,
                color: [see; 4],
                light,
                ..crate::field::PLAIN
            };
            p.picture(tex, x, y, s, tall, o)
        };
        for c in 0..k {
            let row = if r.down[c] { 4 } else { 3 };
            let y = y_of(0.) - size / 2.;
            show(p, cell(c, row, 0., 1.), x_of(c), y, size, size, 0.9, false);
            // lights up on a hit
            let age = ((r.now - r.hit_at[c]) / r.rate) as f32;
            let a = if r.hold_fx[c] { 0.8 } else { 1. - age / 0.16 };
            if a > 0. && r.now > -1. {
                let s = size * 1.12;
                let x = x_of(c) - (s - size) / 2.;
                show(
                    p,
                    cell(c, 0, 0., 1.),
                    x,
                    y_of(0.) - s / 2.,
                    s,
                    s,
                    a.min(1.) * 0.9,
                    false,
                )
            }
        }
        // the holds go under every note
        for notes in [false, true] {
            for c in 0..k {
                let x = x_of(c);
                for n in &r.lanes[c][r.head[c]..] {
                    let held = n.state == State::Holding;
                    let d = if held { 0. } else { (n.place - np) as f32 * px };
                    if d > h && r.travel.is_none() {
                        break;
                    }
                    if n.state == State::Done || (held && r.now > n.end) {
                        continue;
                    }
                    let see = if matches!(n.state, State::Missed | State::Dropped) {
                        0.35
                    } else {
                        1.
                    };
                    if notes {
                        if !held && d > -h && d < h {
                            show(p, cell(c, 0, 0., 1.), x, y_of(d) - size / 2., size, size, see, false)
                        }
                    } else if n.end > 0. {
                        let end = ((n.place_end - np) as f32 * px).min(h * 1.2);
                        let cap = (size * 0.4).min((end - d).max(0.));
                        let (a, b) = (y_of(d), y_of(end - cap));
                        // the cells of the board touch, so not up to their very edge
                        show(p, cell(c, 1, 0.1, 0.9), x, a.min(b), size, (a - b).abs(), see, false);
                        if up {
                            show(p, cell(c, 2, 0.01, 1.), x, b, size, size, see, false)
                        } else {
                            show(p, cell(c, 2, 1., 0.01), x, b - size, size, size, see, false)
                        }
                    }
                }
            }
        }
    }

    /// Their health bar, score and calls.
    pub fn draw_board(&self, p: &mut Pen, r: &Run, up: bool, w: f32, h: f32) {
        let (wide, tall) = ((h * 0.83).min(w * 0.6), h * 0.0165);
        let (x, y) = (w / 2. - wide / 2., if up { h * 0.9 } else { h * 0.09 });
        let edge = h * 0.0055;
        // yours is on your side
        let split = if self.you == 0 { 1. - self.health } else { self.health } as f32;
        let (left, right) = if self.you == 0 { (RED, GREEN) } else { (GREEN, RED) };
        p.rect(x - edge, y - edge, wide + edge * 2., tall + edge * 2., BLACK);
        p.rect(x, y, wide * split, tall, left);
        p.rect(x + wide * split, y, wide * (1. - split), tall, right);
        let n = self.seen.max(1) as f64;
        let t = format!(
            "Score: {} | Misses: {} | Accuracy: {}",
            self.score,
            self.misses,
            if self.seen == 0 {
                "?".into()
            } else {
                format!("{:.2}%", self.good / n * 100.)
            }
        );
        p.loud(&t, w / 2., y + h * 0.05, (h * 0.026).max(14.), WHITE, Align::Center);
        let Some((j, at)) = self.last else { return };
        let age = ((r.now - at) / r.rate) as f32;
        if !(0. ..0.7).contains(&age) {
            return;
        }
        // it jumps up, falls and fades
        let fall = (age * age * 1.1 - age * 0.3) * h * 0.5;
        let see = ((0.7 - age) * 4.).min(1.);
        let (word, color) = CALLS.get(j).map_or(("Miss", RED), |c| (c.0, c.1));
        let y = h * 0.42 + fall;
        p.loud(word, w / 2., y, h * 0.062, alpha(color, see), Align::Center);
        if r.combo > 1 {
            p.loud(
                &r.combo.to_string(),
                w / 2.,
                y + h * 0.065,
                h * 0.045,
                alpha(WHITE, see),
                Align::Center,
            )
        }
    }
}

/// The other side of a chart in the same song: which one you are, and its chart if there is one.
pub fn other_of(s: &crate::chart::Song, pick: usize) -> (usize, Option<usize>) {
    let name = &s.charts[pick].name;
    let (you, other) = match name.strip_suffix(" (enemy)") {
        Some(x) => (1, x.to_string()),
        None => (0, format!("{name} (enemy)")),
    };
    let same = s.charts.iter().position(|c| c.name == other);
    // when two difficulties are sung the same, only one of them was kept
    let c = same.or_else(|| {
        (0..s.charts.len())
            .filter(|&i| s.charts[i].name.ends_with(" (enemy)") == (you == 0))
            .max_by_key(|&i| s.charts[i].notes.len())
    });
    (you, c)
}
