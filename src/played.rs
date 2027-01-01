//! How long you played, one line a day in played.txt. Only when you turn that on.
use std::{
    fs,
    path::{Path, PathBuf},
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// How long the game was open and how much of that was in songs, in seconds, and how many songs that were.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Day {
    pub open: f64,
    pub playing: f64,
    pub songs: u32,
}

/// 3725 is "1:02:05".
pub fn hours(t: f64) -> String {
    let t = t.max(0.) as u64;
    format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}

fn seconds(t: &str) -> Option<f64> {
    t.split(':')
        .try_fold(0., |a, x| Some(a * 60. + x.parse::<u32>().ok()? as f64))
}

/// A line of the file: the day, and what was played.
fn read(line: &str) -> Option<(&str, Day)> {
    let l: Vec<&str> = line.split_whitespace().collect();
    match l[..] {
        [day, "open", open, "playing", playing, "songs", songs] => Some((
            day,
            Day {
                open: seconds(open)?,
                playing: seconds(playing)?,
                songs: songs.parse().ok()?,
            },
        )),
        _ => None,
    }
}

fn line(day: &str, d: &Day) -> String {
    format!(
        "{day}  open {}  playing {}  songs {}",
        hours(d.open),
        hours(d.playing),
        d.songs
    )
}

/// Adds to a day. Every other line stays as it is.
pub fn add(text: &str, day: &str, new: &Day) -> String {
    let mut l: Vec<String> = text.lines().map(String::from).collect();
    let at = l.iter().position(|x| read(x).map_or(false, |x| x.0 == day));
    let old = at.map_or(Day::default(), |i| read(&l[i]).unwrap().1);
    let now = line(
        day,
        &Day {
            open: old.open + new.open,
            playing: old.playing + new.playing,
            songs: old.songs + new.songs,
        },
    );
    match at {
        Some(i) => l[i] = now,
        None => l.push(now),
    }
    l.join("\n") + "\n"
}

/// The file as it is shown: everything together, then the last day first.
pub fn show(text: &str) -> Vec<String> {
    let mut all = Day::default();
    let mut o = vec![];
    for (day, d) in text.lines().filter_map(read) {
        all.open += d.open;
        all.playing += d.playing;
        all.songs += d.songs;
        o.push(line(day, &d))
    }
    if o.is_empty() {
        return o;
    }
    o.push(String::new());
    o.push(line("All", &all));
    o.reverse();
    o
}

/// Counts while the game runs.
#[derive(Default)]
pub struct Played {
    new: Day,
    last: Option<Instant>,
    wrote: Option<Instant>,
    writing: Option<JoinHandle<()>>,
}

impl Played {
    /// Once a frame. `playing` is when you play a song yourself.
    pub fn tick(&mut self, now: Instant, playing: bool) {
        if let Some(t) = self.last {
            let d = now.saturating_duration_since(t).as_secs_f64();
            self.new.open += d;
            if playing {
                self.new.playing += d
            }
        }
        self.last = Some(now)
    }

    /// The game is not in front, so this doesn't count.
    pub fn away(&mut self) {
        self.last = None
    }

    pub fn song(&mut self) {
        self.new.songs += 1
    }

    /// Whether there is a minute to write down.
    pub fn due(&mut self, now: Instant) -> bool {
        let from = *self.wrote.get_or_insert(now);
        now.saturating_duration_since(from) > Duration::from_secs(60)
    }

    /// Writes it down beside the game, so nothing waits for the disk.
    pub fn save(&mut self, file: PathBuf, day: String) {
        self.wrote = None;
        // full seconds only, the rest counts next time
        let new = Day {
            open: self.new.open.floor(),
            playing: self.new.playing.floor().min(self.new.open.floor()),
            songs: self.new.songs,
        };
        if new == Day::default() {
            return;
        }
        self.new.open -= new.open;
        self.new.playing -= new.playing;
        self.new.songs = 0;
        self.wait();
        self.writing = Some(std::thread::spawn(move || write(&file, &day, &new)))
    }

    /// Until the file is complete.
    pub fn wait(&mut self) {
        if let Some(w) = self.writing.take() {
            let _ = w.join();
        }
    }
}

fn write(file: &Path, day: &str, new: &Day) {
    let old = match fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        // better to lose a minute than the whole file
        Err(_) => return,
    };
    if let Err(e) = crate::store::put(file, add(&old, day, new).as_bytes()) {
        eprintln!("played.txt: {e}")
    }
}
