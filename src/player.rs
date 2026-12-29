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
use std::{cmp::Ordering, collections::HashMap, fs, path::PathBuf};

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
}

/// Everything needed to work it out beside the game.
pub struct Work {
    dir: PathBuf,
    runs: Vec<(Line, usize)>,
    charts: Vec<Vec<Note>>,
}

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
    pub fn rating_work(&mut self) -> Work {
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
        }
    }
}

impl Work {
    /// Takes a while the first time. After that only new runs are looked at.
    pub fn done(self) -> Player {
        let file = self.dir.join("ratings.txt");
        let mut known = read(&fs::read_to_string(&file).unwrap_or_default());
        let mut new = false;
        // the best score for each chart and speed
        let mut best: HashMap<(usize, u64), (f64, [f32; 8])> = HashMap::new();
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
            let top = best
                .entry((*chart, (line.rate * 100.).round() as u64))
                .or_insert((0., [0.; 8]));
            if rated.score > top.0 {
                *top = (rated.score, rated.skills)
            }
        }
        if new {
            let text: String = known.iter().map(|(file, x)| write(file, x)).collect();
            let _ = crate::store::put(&file, text.as_bytes());
        }
        // two speeds of a chart count, the best two
        let mut of_chart: HashMap<usize, Vec<[f32; 8]>> = HashMap::new();
        for ((chart, _), (_, skills)) in best {
            of_chart.entry(chart).or_default().push(skills)
        }
        let mut all = vec![];
        for mut l in of_chart.into_values() {
            l.sort_by(|a, b| b[0].partial_cmp(&a[0]).unwrap_or(Ordering::Equal));
            all.extend(l.into_iter().take(2))
        }
        if !all.is_empty() {
            player.skills = msd::player(&all)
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
