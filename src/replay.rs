//! Watching a run again: the keys you pressed, played back into the game. Runs from before the keys were saved are put
//! together from how far off every note was hit.
use crate::{
    game::{Run, State},
    store::Record,
};

/// Something the player did, and when, in seconds of the song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Press(u8),
    Release(u8),
    /// The game was paused here, which lets go of everything.
    Pause,
}

pub type Key = (f64, Act);

/// Saved as eight bytes each: the time in nanoseconds, and what it was in the lowest byte.
pub fn pack(keys: &[Key]) -> Vec<u8> {
    let one = |(time, act): &Key| {
        let what = match act {
            Act::Press(lane) => lane * 2 + 1,
            Act::Release(lane) => lane * 2,
            Act::Pause => 255,
        };
        (((time * 1e9).round() as i64) << 8 | what as i64).to_le_bytes()
    };
    keys.iter().flat_map(one).collect()
}

pub fn unpack(bytes: &[u8]) -> Vec<Key> {
    bytes
        .chunks_exact(8)
        .map(|b| {
            let both = i64::from_le_bytes(b.try_into().unwrap());
            let act = match both as u8 {
                255 => Act::Pause,
                x if x % 2 == 1 => Act::Press(x / 2),
                x => Act::Release(x / 2),
            };
            ((both >> 8) as f64 / 1e9, act)
        })
        .collect()
}

pub struct Replay {
    pub of: Record,
    keys: Vec<Key>,
    next: usize,
    /// How far it got. After a pause the song starts a bit earlier, and nothing counts twice.
    seen: f64,
}

impl Replay {
    /// Whether enough was saved about a run to show it.
    pub fn can(of: &Record) -> bool {
        !of.keys.is_empty() || of.hits.iter().any(|x| x.1.is_some())
    }

    pub fn new(of: Record) -> Replay {
        Replay {
            of,
            keys: vec![],
            next: 0,
            seen: f64::MIN,
        }
    }

    /// Goes to the start. `run` has to be new, with the mods of the old one.
    pub fn rewind(&mut self, run: &Run) {
        self.keys = if self.of.keys.is_empty() {
            rebuild(&self.of, run)
        } else {
            self.of.keys.clone()
        };
        (self.next, self.seen) = (0, f64::MIN)
    }

    /// Plays everything up to now.
    pub fn go(&mut self, run: &mut Run, now: f64) {
        if now < self.seen {
            run.now = now;
            return;
        }
        while let Some(&(time, act)) = self.keys.get(self.next).filter(|x| x.0 <= now) {
            if time > run.now {
                run.update(time)
            }
            run.act(act, time);
            self.next += 1
        }
        run.update(now);
        self.seen = now
    }

    /// Goes through a whole run at once.
    pub fn finish(of: Record, run: &mut Run) {
        let mut replay = Replay::new(of);
        replay.rewind(run);
        let mut now = run.now;
        while !replay.over(run, now) {
            replay.go(run, now);
            now += 0.05
        }
    }

    pub fn over(&self, run: &Run, now: f64) -> bool {
        now > run.end + 1.2 * run.rate || self.of.failed.map_or(false, |t| now >= t)
    }
}

/// The keys of a run that only has its hits. The notes are found by their times, so it can only mix up lanes inside a
/// chord. When a hold was let go too early isn't known.
fn rebuild(of: &Record, run: &Run) -> Vec<Key> {
    const NEAR: f64 = 0.003;
    let mut pressed: Vec<Vec<Option<f64>>> = run.lanes.iter().map(|l| vec![None; l.len()]).collect();
    for (now, offset) in &of.hits {
        let Some(offset) = offset else { continue };
        let time = now - offset * of.rate;
        let mut best: Option<(f64, usize, usize)> = None;
        for (lane, notes) in run.lanes.iter().enumerate() {
            let from = notes.partition_point(|n| n.time < time - NEAR);
            for (i, note) in notes.iter().enumerate().skip(from) {
                let far = (note.time - time).abs();
                if note.time > time + NEAR {
                    break;
                }
                if pressed[lane][i].is_none() && best.map_or(true, |b| far < b.0) {
                    best = Some((far, lane, i))
                }
            }
        }
        if let Some((_, lane, i)) = best {
            pressed[lane][i] = Some(*now)
        }
    }
    // hold ends that were judged: when they end, and when they were let go
    let mut ends: Vec<(f64, f64)> = of
        .tails
        .iter()
        .filter_map(|(now, offset)| Some((now - (*offset)? * 1.5 * of.rate, *now)))
        .collect();
    let mut keys = vec![];
    for (lane, notes) in run.lanes.iter().enumerate() {
        let act = lane as u8;
        let hits: Vec<(f64, f64)> = notes
            .iter()
            .zip(&pressed[lane])
            .filter_map(|(note, at)| Some(((*at)?, note.end)))
            .collect();
        for (i, &(at, end)) in hits.iter().enumerate() {
            let mut until = if end <= 0. {
                at + 0.07 * of.rate
            } else if !of.timed_releases {
                end + 0.02
            } else if let Some(j) = ends.iter().position(|x| (x.0 - end).abs() < NEAR) {
                ends.swap_remove(j).1
            } else {
                (at + end) / 2.
            };
            if let Some(next) = hits.get(i + 1) {
                if until >= next.0 {
                    until = (at + next.0) / 2.;
                    if end > at {
                        until = until.max(end.min(next.0 - 0.001))
                    }
                }
            }
            keys.push((at, Act::Press(act)));
            keys.push((until.max(at), Act::Release(act)))
        }
    }
    keys.sort_by(|a, b| a.0.total_cmp(&b.0));
    keys
}

impl Run {
    /// Does what the player did.
    pub fn act(&mut self, act: Act, now: f64) {
        match act {
            Act::Press(lane) if (lane as usize) < self.down.len() => self.press(lane as usize, now),
            Act::Release(lane) if (lane as usize) < self.down.len() => self.release(lane as usize, now),
            Act::Pause => {
                self.down.fill(false);
                // time to grab holds again, as after a real pause
                for note in self.lanes.iter_mut().flatten() {
                    if note.state == State::Holding {
                        note.life = 2.
                    }
                }
            }
            _ => {}
        }
    }

    /// The same, and keeps it for the replay.
    pub fn play(&mut self, act: Act, now: f64) {
        self.keys.push((now, act));
        self.act(act, now)
    }
}
