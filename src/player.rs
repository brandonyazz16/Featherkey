//! Your rating, the way Etterna works it out: every run gets one for how hard its chart is at that speed and how well
//! you hit it, and the best ones come to one number.
use crate::{
    chart::Note,
    game::{Mods, Windows},
    history::Line,
    msd,
    store::{Record, Store},
};
use serde_json::{json, Value};
use std::{cmp::Ordering, collections::HashMap, fs, path::PathBuf, sync::Arc};

/// The skills, in the order of the numbers. The first is all of them together.
pub const SKILLS: [&str; 8] = [
    "Overall",
    "Stream",
    "Jumpstream",
    "Handstream",
    "Stamina",
    "Jackspeed",
    "Chordjack",
    "Technical",
];

#[derive(Clone, Default)]
pub struct Player {
    pub skills: [f32; 8],
    /// What every run that counts is worth, by its file.
    pub runs: HashMap<String, f32>,
    /// The same runs with all their ratings, oldest first.
    pub marks: Arc<Vec<Mark>>,
    /// How many osu! stars you can do, by key count.
    pub stars: HashMap<usize, f64>,
    /// The stars of the charts you did, so they aren't worked out every time.
    pub known: HashMap<String, f64>,
}

/// A run that has a rating.
#[derive(Clone, Debug)]
pub struct Mark {
    pub file: String,
    pub at: f64,
    /// Which chart, as a number that only means something among the others.
    pub chart: usize,
    pub rate: f64,
    pub score: f64,
    pub skills: [f32; 8],
}

/// Your rating after a run.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub run: usize,
    pub skills: [f32; 8],
}

/// The runs that count so far: the best score for each chart and speed, and of those the best two speeds of a chart.
#[derive(Default)]
struct Best {
    of: HashMap<usize, Vec<(u64, usize)>>,
}

impl Best {
    /// Whether that run is a new best.
    fn add(&mut self, marks: &[Mark], i: usize) -> bool {
        let m = &marks[i];
        let rate = (m.rate * 100.).round() as u64;
        let l = self.of.entry(m.chart).or_default();
        match l.iter_mut().find(|x| x.0 == rate) {
            Some(x) if marks[x.1].score >= m.score => return false,
            Some(x) => x.1 = i,
            None => l.push((rate, i)),
        }
        true
    }

    fn all(&self, marks: &[Mark]) -> Vec<usize> {
        let hard = |i: usize| marks[i].skills[0];
        let mut o = vec![];
        for l in self.of.values() {
            let mut l: Vec<usize> = l.iter().map(|x| x.1).collect();
            l.sort_by(|a, b| hard(*b).partial_cmp(&hard(*a)).unwrap_or(Ordering::Equal));
            o.extend(l.into_iter().take(2))
        }
        o
    }

    fn rating(&self, marks: &[Mark]) -> [f32; 8] {
        let l: Vec<[f32; 8]> = self.all(marks).into_iter().map(|i| marks[i].skills).collect();
        msd::player(&l)
    }
}

/// The runs your rating is made of, the best in a skill first.
pub fn best(marks: &[Mark], skill: usize) -> Vec<usize> {
    let mut b = Best::default();
    (0..marks.len()).for_each(|i| {
        b.add(marks, i);
    });
    let mut l = b.all(marks);
    l.sort_by(|a, b| marks[*b].skills[skill].total_cmp(&marks[*a].skills[skill]));
    l
}

/// How your rating went, run by run. With a lot of runs not every one of them is looked at, but the last always is.
pub fn path(marks: &[Mark]) -> Vec<Step> {
    let every = marks.len().div_ceil(400).max(1);
    let mut b = Best::default();
    let (mut o, mut new) = (vec![], false);
    for i in 0..marks.len() {
        new |= b.add(marks, i);
        if new && (i % every == 0 || i + 1 == marks.len()) {
            new = false;
            o.push(Step {
                run: i,
                skills: b.rating(marks),
            })
        }
    }
    o
}

/// Everything needed to work it out beside the game.
pub struct Work {
    dir: PathBuf,
    runs: Vec<(Line, usize)>,
    charts: Vec<Vec<Note>>,
    done: Vec<Done>,
    known: HashMap<String, f64>,
}

/// A chart you got through well, at some speed. The notes are only there when its stars aren't known yet.
struct Done {
    name: String,
    keys: usize,
    rate: f64,
    notes: Vec<Note>,
}

/// From what score on Etterna's scale a run says that you can do a chart, and how many of the hardest ones say how
/// good you are.
const WELL: f64 = 85.;
const HARDEST: usize = 5;

/// A run once it was looked at: the score on Etterna's judge 4, and the ratings.
#[derive(Clone, Copy)]
struct Rated {
    notes: usize,
    score: f64,
    skills: [f32; 8],
}

/// Etterna only has a rating for 4 keys, and none for runs with mods that change the notes.
fn counts(line: &Line) -> bool {
    !line.failed && fits(line.chart().1, &line.mods)
}

fn fits(keys: usize, m: &Mods) -> bool {
    keys == 4 && !m.random && !m.noholds && !m.fullholds
}

/// What one run is worth. None for the ones Etterna has no rating for, and for runs you left early.
pub fn worth(r: &Record, keys: usize, notes: &[Note]) -> Option<f32> {
    if r.failed.is_some() || !fits(keys, &r.mods) || r.hits.is_empty() || r.hits.len() < notes.len() {
        return None;
    }
    let score = on_judge_4(r);
    Some(if score > 0. {
        msd::run_rating(notes, r.rate, score)[0]
    } else {
        0.
    })
}

/// The score a run would have on judge 4, from 0 to 1. Etterna compares runs that way, whatever they were played on.
pub fn on_judge_4(r: &Record) -> f64 {
    if r.hits.is_empty() {
        return 0.;
    }
    let windows = Windows::new(4);
    let points: f64 = r.hits.iter().map(|x| x.1.map_or(-5.5, |d| windows.points(d))).sum();
    ((points - r.drops as f64 * 4.5) / (r.hits.len() as f64 * 2.)).clamp(0., 1.)
}

impl Store {
    /// The runs that count, on charts you still have.
    pub fn rating_work(&mut self, known: &HashMap<String, f64>) -> Work {
        let done = self.done_well(known);
        let lines: Vec<Line> = self.past().iter().filter(|x| counts(x)).cloned().collect();
        let mut at: HashMap<String, (usize, usize)> = HashMap::new();
        for (i, song) in self.songs.iter().enumerate() {
            for (c, chart) in song.charts.iter().enumerate() {
                if chart.keys == 4 {
                    at.insert(Store::key(song, c), (i, c));
                }
            }
        }
        let mut place: HashMap<(usize, usize), usize> = HashMap::new();
        let mut charts = vec![];
        let mut runs = vec![];
        for line in lines {
            let Some(&(i, c)) = at.get(&line.key) else { continue };
            let n = *place.entry((i, c)).or_insert_with(|| {
                charts.push(self.songs[i].charts[c].notes.clone());
                charts.len() - 1
            });
            runs.push((line, n))
        }
        Work {
            dir: self.dir.join("history"),
            runs,
            charts,
            done,
            known: known.clone(),
        }
    }

    fn done_well(&mut self, known: &HashMap<String, f64>) -> Vec<Done> {
        let lines: Vec<(String, f64)> = self
            .past()
            .iter()
            .rev()
            .filter(|x| !x.failed && x.etterna >= WELL && !x.mods.noholds)
            .map(|x| (x.key.clone(), x.rate))
            .collect();
        let mut at: HashMap<String, (usize, usize)> = HashMap::new();
        for (i, song) in self.songs.iter().enumerate() {
            for c in 0..song.charts.len() {
                at.insert(Store::key(song, c), (i, c));
            }
        }
        let mut seen = std::collections::HashSet::new();
        let mut done = vec![];
        for (key, rate) in lines {
            let Some(&(i, c)) = at.get(&key) else { continue };
            let chart = &self.songs[i].charts[c];
            let name = format!("{rate:.2} {} {key}", chart.notes.len());
            if done.len() < 200 && seen.insert(name.clone()) {
                done.push(Done {
                    keys: chart.keys,
                    rate,
                    notes: if known.contains_key(&name) {
                        vec![]
                    } else {
                        chart.notes.clone()
                    },
                    name,
                })
            }
        }
        done
    }
}

impl Work {
    /// Takes a while the first time. After that only new runs are looked at.
    pub fn done(self) -> Player {
        let file = self.dir.join("ratings.txt");
        let mut known = read(&fs::read_to_string(&file).unwrap_or_default());
        let mut new = false;
        let mut marks = vec![];
        let mut player = Player::default();
        for (line, chart) in &self.runs {
            let notes = &self.charts[*chart];
            let old = known.get(&line.file).copied().filter(|x| x.notes == notes.len());
            let rated = match old {
                Some(x) => x,
                None => {
                    let run = fs::read(self.dir.join(format!("{}.json", line.file)))
                        .ok()
                        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                        .and_then(|v| Record::read(&v["run"]));
                    let Some(run) = run else { continue };
                    // a run you left early never finished
                    let score = if run.hits.len() < notes.len() {
                        0.
                    } else {
                        on_judge_4(&run)
                    };
                    let skills = if score > 0. {
                        msd::run_rating(notes, line.rate, score)
                    } else {
                        [0.; 8]
                    };
                    let x = Rated {
                        notes: notes.len(),
                        score,
                        skills,
                    };
                    known.insert(line.file.clone(), x);
                    new = true;
                    x
                }
            };
            if rated.skills[0] <= 0. {
                continue;
            }
            player.runs.insert(line.file.clone(), rated.skills[0]);
            marks.push(Mark {
                file: line.file.clone(),
                at: line.at,
                chart: *chart,
                rate: line.rate,
                score: rated.score,
                skills: rated.skills,
            })
        }
        if new {
            let text: String = known.iter().map(|(file, x)| write(file, x)).collect();
            let _ = crate::store::put(&file, text.as_bytes());
        }
        if !marks.is_empty() {
            let mut best = Best::default();
            (0..marks.len()).for_each(|i| {
                best.add(&marks, i);
            });
            player.skills = best.rating(&marks)
        }
        player.marks = Arc::new(marks);
        let mut stars: HashMap<usize, Vec<f64>> = HashMap::new();
        player.known = self.known;
        for x in self.done {
            let hard = player
                .known
                .entry(x.name)
                .or_insert_with(|| crate::rating::stars(&x.notes, x.keys, x.rate));
            stars.entry(x.keys).or_default().push(*hard)
        }
        for (keys, mut l) in stars {
            l.sort_by(|a, b| b.total_cmp(a));
            l.truncate(HARDEST);
            player.stars.insert(keys, l.iter().sum::<f64>() / l.len() as f64);
        }
        player
    }
}

fn write(file: &str, x: &Rated) -> String {
    json!([file, x.notes, x.score, x.skills]).to_string() + "\n"
}

fn read(text: &str) -> HashMap<String, Rated> {
    let one = |line: &str| {
        let v: Value = serde_json::from_str(line).ok()?;
        let skills: Vec<f32> = v[3]
            .as_array()?
            .iter()
            .filter_map(|x| Some(x.as_f64()? as f32))
            .collect();
        let rated = Rated {
            notes: v[1].as_u64()? as usize,
            score: v[2].as_f64()?,
            skills: skills.try_into().ok()?,
        };
        Some((v[0].as_str()?.to_string(), rated))
    };
    text.lines().filter_map(one).collect()
}
