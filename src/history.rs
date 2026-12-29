//! Every run you ever finished. Each one is a file of its own with all its hits, and one list has just enough of all of
//! them to show them.
use crate::{
    game::Mods,
    store::{hash, put, Record, Store},
};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

/// What the list shows of a run.
#[derive(Clone, Debug)]
pub struct Line {
    pub file: String,
    /// The title, key count and chart name, like scores are saved.
    pub key: String,
    pub at: f64,
    pub etterna: f64,
    pub osu: f64,
    pub rate: f64,
    pub judge: usize,
    pub combo: u32,
    pub misses: u32,
    pub failed: bool,
    pub mods: Mods,
}

impl Line {
    pub(crate) fn of(key: &str, r: &Record) -> Line {
        Line {
            file: format!("{:.0} {:016x}", r.at, hash(key)),
            key: key.into(),
            at: r.at,
            etterna: r.wife,
            osu: r.osu,
            rate: r.rate,
            judge: r.judge,
            combo: r.best_combo,
            misses: r.counts[5],
            failed: r.failed.is_some(),
            mods: r.mods,
        }
    }

    pub fn shown(&self, osu: bool) -> f64 {
        if osu {
            self.osu
        } else {
            self.etterna
        }
    }

    /// The title, key count and name of the chart. Titles and names can have a | in them, the number between can't.
    pub fn chart(&self) -> (&str, usize, &str) {
        let marks: Vec<usize> = self.key.match_indices('|').map(|x| x.0).collect();
        for pair in marks.windows(2) {
            if let Ok(keys) = self.key[pair[0] + 1..pair[1]].parse() {
                return (&self.key[..pair[0]], keys, &self.key[pair[1] + 1..]);
            }
        }
        (&self.key, 4, "")
    }

    pub(crate) fn write(&self) -> String {
        json!([
            self.file,
            self.key,
            self.at,
            self.etterna,
            self.osu,
            self.rate,
            self.judge,
            self.combo,
            self.misses,
            self.failed,
            self.mods.key(),
            self.mods.cover,
        ])
        .to_string()
            + "\n"
    }

    fn read(text: &str) -> Option<Line> {
        let v: Value = serde_json::from_str(text).ok()?;
        let n = |i: usize| v[i].as_f64().unwrap_or(0.);
        let mut mods = Mods::default();
        for name in v[10].as_str()?.split(',').filter(|x| !x.is_empty() && *x != "cover") {
            mods.set(name, true)
        }
        mods.cover = n(11) as u8;
        Some(Line {
            file: v[0].as_str()?.into(),
            key: v[1].as_str()?.into(),
            at: n(2),
            etterna: n(3),
            osu: n(4),
            rate: n(5),
            judge: n(6) as usize,
            combo: n(7) as u32,
            misses: n(8) as u32,
            failed: v[9].as_bool().unwrap_or(false),
            mods,
        })
    }
}

fn json_of(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

impl Store {
    pub(crate) fn past_file(&self, file: &str) -> PathBuf {
        self.dir.join("history").join(format!("{file}.json"))
    }

    pub(crate) fn past_list(&self) -> PathBuf {
        self.dir.join("history").join("list.txt")
    }

    /// Every run, oldest first.
    pub fn past(&mut self) -> &[Line] {
        if self.past.is_none() {
            let list = fs::read_to_string(self.past_list()).ok();
            let mut lines: Vec<Line> = list.iter().flat_map(|x| x.lines()).filter_map(Line::read).collect();
            lines.sort_by(|a, b| a.at.total_cmp(&b.at));
            self.past = Some(lines);
            if list.is_none() {
                self.gather()
            }
        }
        self.past.as_deref().unwrap_or(&[])
    }

    /// One run with all its hits.
    pub fn past_run(&self, line: &Line) -> Option<Record> {
        Record::read(&json_of(&self.past_file(&line.file))?["run"])
    }

    /// Adds the last and best runs of every chart. Those are all there is from before every run was kept, and what an
    /// old backup has.
    pub(crate) fn gather(&mut self) {
        let mut all = vec![];
        for e in fs::read_dir(self.dir.join("runs")).into_iter().flatten().flatten() {
            let Some(v) = json_of(&e.path()) else { continue };
            let (Some(id), Some(run)) = (v["id"].as_str(), Record::read(&v["run"])) else {
                continue;
            };
            let id = ["|last", "|best", "|osu"]
                .iter()
                .find_map(|x| id.strip_suffix(x))
                .unwrap_or(id);
            all.push((id.split("|m:").next().unwrap_or(id).to_string(), run))
        }
        all.sort_by(|a, b| a.1.at.total_cmp(&b.1.at));
        self.keep(all)
    }

    /// Saves runs that aren't there yet.
    pub(crate) fn keep(&mut self, runs: Vec<(String, Record)>) {
        self.past();
        let mut have: HashSet<String> = self.past.iter().flatten().map(|x| x.file.clone()).collect();
        let mut added = String::new();
        for (key, run) in runs {
            let line = Line::of(&key, &run);
            if have.contains(&line.file) {
                continue;
            }
            let text = json!({ "key": key, "run": run.write() }).to_string();
            if put(&self.past_file(&line.file), text.as_bytes()).is_err() {
                continue;
            }
            added += &line.write();
            have.insert(line.file.clone());
            self.past.get_or_insert_with(Vec::new).push(line)
        }
        if let Some(lines) = &mut self.past {
            lines.sort_by(|a, b| a.at.total_cmp(&b.at))
        }
        let _ = fs::create_dir_all(self.dir.join("history"));
        if let Ok(mut list) = fs::OpenOptions::new().create(true).append(true).open(self.past_list()) {
            let _ = list.write_all(added.as_bytes());
        }
    }

    /// Every run for a backup.
    pub(crate) fn pack_past(&self) -> Value {
        fs::read_dir(self.dir.join("history"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().map_or(false, |x| x == "json"))
            .filter_map(|p| json_of(&p))
            .collect::<Vec<_>>()
            .into()
    }

    /// The runs of a backup. Gives back how many were new.
    pub(crate) fn unpack_past(&mut self, all: &Value) -> usize {
        let before = self.past().len();
        self.gather();
        let mut runs: Vec<(String, Record)> = all
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| Some((v["key"].as_str()?.to_string(), Record::read(&v["run"])?)))
            .collect();
        runs.sort_by(|a, b| a.1.at.total_cmp(&b.1.at));
        self.keep(runs);
        self.past().len() - before
    }
}
