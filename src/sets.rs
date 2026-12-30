//! Songs that belong together: one beatmap can have a different song for every difficulty, all with the same title.
//! The list shows those as one song. Each is named after its difficulties, and keeps its own music, picture and scores.
use crate::{
    history::Line,
    store::{put, Store},
};
use regex_lite::Regex;
use serde_json::{json, Value};
use std::{collections::HashMap, fs, path::PathBuf};

/// Names for songs that share a title, from the names of their charts.
pub fn names(title: &str, songs: &[Vec<String>]) -> Vec<String> {
    let speed = Regex::new(r"(?i)\b(\d\.\d{1,2})\s?x|\bx\s?(\d\.\d{1,2})\b").unwrap();
    let speeds: Vec<Option<String>> = songs
        .iter()
        .map(|l| {
            let c = speed.captures(l.first()?)?;
            Some(c.get(1).or(c.get(2))?.as_str().to_string())
        })
        .collect();
    // the same song at other speeds
    if speeds.iter().flatten().count() + 1 >= songs.len().max(2) {
        return speeds
            .iter()
            .map(|s| match s {
                Some(s) => format!("{title} {s}x"),
                None => title.to_string(),
            })
            .collect();
    }
    songs.iter().map(|l| shared(l)).collect()
}

/// What a few names start with, in whole words. The first name if that is nothing.
fn shared(l: &[String]) -> String {
    let Some(first) = l.first() else { return String::new() };
    let words: Vec<&str> = first.split_whitespace().collect();
    let same = (0..words.len())
        .take_while(|&i| l.iter().all(|x| x.split_whitespace().nth(i) == Some(words[i])))
        .count();
    let start = words[..same].join(" ");
    let start = start.trim_end_matches([' ', '-', '(', '[', ':', '|']);
    if start.is_empty() {
        first.clone()
    } else {
        start.into()
    }
}

/// Which beatmap a file is from: its number if it has one, or else who made it.
pub fn number(text: &str) -> Option<String> {
    let find = Regex::new(r"(?m)^\s*(BeatmapSetID|MapSetId|Creator)\s*:\s*(.+?)\s*$").unwrap();
    let all: Vec<(String, String)> = find
        .captures_iter(text)
        .map(|c| (c[1].to_string(), c[2].to_string()))
        .collect();
    let number = all
        .iter()
        .find(|x| x.0 != "Creator" && x.1.parse::<i64>().map_or(false, |n| n > 0));
    number.or(all.iter().find(|x| x.0 == "Creator")).map(|x| x.1.clone())
}

impl Store {
    /// Puts songs from before this together, that were only numbered or in a folder. Happens once, and for old backups.
    /// Scores move along.
    pub(crate) fn tidy_sets(&mut self) {
        self.name_files();
        let mut sets: HashMap<[String; 3], Vec<usize>> = HashMap::new();
        for (i, s) in self.songs.iter().enumerate() {
            let Some(id) = s.id.strip_prefix("own:") else { continue };
            let title = if s.original_title.is_empty() {
                &s.title
            } else {
                &s.original_title
            };
            // only songs that share a title are worth reading
            if !self.songs.iter().any(|x| x.original_title == *title) {
                continue;
            }
            let Some(from) = self.set_of(&s.id) else { continue };
            // a number says enough. A mapper can have made more than one, so those have to be added together too
            let time = if from.parse::<i64>().is_ok() {
                ""
            } else {
                id.split('-').next().unwrap_or("")
            };
            sets.entry([title.clone(), from, time.to_string()]).or_default().push(i)
        }
        let mut moved: HashMap<String, String> = HashMap::new();
        for ([title, ..], l) in sets.into_iter().filter(|x| x.1.len() > 1) {
            let whole = self.whole(&self.songs[l[0]].id).to_string();
            if l.iter().all(|&i| {
                self.settings
                    .together
                    .get(&self.songs[i].id)
                    .map_or(false, |x| x.0 == whole)
            }) {
                continue;
            }
            self.join(&l, &title);
            let charts: Vec<Vec<String>> = l
                .iter()
                .map(|&i| self.songs[i].charts.iter().map(|c| c.name.clone()).collect())
                .collect();
            let new = names(&title, &charts);
            for (&i, name) in l.iter().zip(new) {
                let old = self.songs[i].title.clone();
                // only the ones that were numbered, not what you named yourself
                let end = old.strip_prefix(title.as_str()).map(|x| x.trim_start());
                if !end.map_or(false, |x| x.is_empty() || x.parse::<u32>().is_ok()) {
                    continue;
                }
                let name = self.free_title(&title, name, Some(i));
                if name == old {
                    continue;
                }
                let mut s = crate::chart::Song::clone(&self.songs[i]);
                s.original_title = title.clone();
                s.title = name.clone();
                if self.keep_song(&mut s, None, &[]).is_err() {
                    continue;
                }
                for c in 0..s.charts.len() {
                    moved.insert(Self::key(&self.songs[i], c), Self::key(&s, c));
                }
                if self.settings.song == old {
                    self.settings.song = name
                }
                self.songs[i] = s.into()
            }
        }
        if !moved.is_empty() {
            self.move_scores(&moved)
        }
    }

    /// Makes these one song in the list.
    fn join(&mut self, l: &[usize], title: &str) {
        let ids: Vec<String> = l.iter().map(|&i| self.songs[i].id.clone()).collect();
        // the folder they had for themselves goes away
        let was = self.folder_of(&self.songs[l[0]]);
        let own = was.rsplit('/').next() == Some(title.replace(['/', '\\'], "-").as_str())
            && self
                .songs
                .iter()
                .all(|s| ids.contains(&s.id) || self.folder_of(s) != was);
        let to = if own {
            was.rsplit_once('/').map_or("", |x| x.0).to_string()
        } else {
            was.clone()
        };
        let s = &mut self.settings;
        if own {
            s.folders.retain(|x| *x != was);
            s.pinned.retain(|x| x.strip_prefix("pack:") != Some(&was));
            if s.open == was {
                s.open = to.clone()
            }
        }
        for list in [&mut s.starred, &mut s.pinned] {
            if list.iter().any(|x| ids.contains(x)) {
                list.retain(|x| !ids.contains(x));
                list.push(ids[0].clone())
            }
        }
        for id in &ids {
            s.folder_of.remove(id);
            s.together.insert(id.clone(), (ids[0].clone(), title.to_string()));
        }
        s.folder_of.insert(ids[0].clone(), to);
    }

    /// Files with long names used to lose their ending, and with it what game they are from.
    fn name_files(&self) {
        for s in &self.songs {
            for f in fs::read_dir(self.song_dir(&s.id).join("source"))
                .into_iter()
                .flatten()
                .flatten()
            {
                let path = f.path();
                if crate::import::is_song(&path.to_string_lossy()) {
                    continue;
                }
                let Ok(b) = fs::read(&path) else { continue };
                let text = String::from_utf8_lossy(&b);
                let end = if text.contains("osu file format") {
                    "osu"
                } else if text.contains("#NOTEDATA") {
                    "ssc"
                } else if text.contains("#NOTES") {
                    "sm"
                } else if text.contains("HitObjects:") && text.contains("Mode: Keys") {
                    "qua"
                } else {
                    continue;
                };
                let mut name = path.clone().into_os_string();
                name.push(format!(".{end}"));
                let _ = fs::rename(&path, name);
            }
        }
    }

    /// A title no other song has.
    pub(crate) fn free_title(&self, set: &str, name: String, own: Option<usize>) -> String {
        let taken = |t: &str| {
            self.songs
                .iter()
                .enumerate()
                .any(|(i, s)| Some(i) != own && s.title == t)
        };
        let base = if taken(&name) && !name.starts_with(set) {
            format!("{set} {name}")
        } else {
            name
        };
        let (mut t, mut n) = (base.clone(), 2);
        while taken(&t) {
            t = format!("{base} {n}");
            n += 1
        }
        t
    }

    /// Which beatmap a song came with: its number, or who made it.
    fn set_of(&self, id: &str) -> Option<String> {
        for f in fs::read_dir(self.song_dir(id).join("source")).ok()?.flatten() {
            let path = f.path();
            if !path.extension().map_or(false, |x| x == "osu" || x == "qua") {
                continue;
            }
            let text = String::from_utf8_lossy(&fs::read(path).ok()?).to_string();
            return number(&text);
        }
        None
    }

    /// Scores are kept by title, so they follow a new one.
    fn move_scores(&mut self, moved: &HashMap<String, String>) {
        let to = |k: &str| -> Option<String> {
            // a key can have the mods after it
            if let Some(x) = moved.get(k) {
                return Some(x.clone());
            }
            k.match_indices('|')
                .rev()
                .find_map(|(i, _)| Some(moved.get(&k[..i])?.clone() + &k[i..]))
        };
        for best in [&mut self.settings.best, &mut self.settings.best_osu] {
            *best = std::mem::take(best)
                .into_iter()
                .map(|(k, v)| (to(&k).unwrap_or(k), v))
                .collect()
        }
        let json = |p: &PathBuf| -> Option<Value> { serde_json::from_slice(&fs::read(p).ok()?).ok() };
        let mut runs = vec![];
        for e in fs::read_dir(self.dir.join("runs")).into_iter().flatten().flatten() {
            let Some(mut v) = json(&e.path()) else { continue };
            let Some(id) = v["id"].as_str().and_then(to) else {
                continue;
            };
            v["id"] = id.clone().into();
            // all are taken away before any is written, since one can move to where another was
            let _ = fs::remove_file(e.path());
            runs.push((id, v))
        }
        for (id, v) in runs {
            let _ = put(&self.run_path(&id), v.to_string().as_bytes());
        }
        self.runs.clear();
        self.past();
        let mut lines: Vec<Line> = self.past.take().unwrap_or_default();
        for line in &mut lines {
            let Some(key) = to(&line.key) else { continue };
            let file = self.past_file(&line.file);
            if let Some(v) = json(&file) {
                let _ = put(&file, json!({ "key": key, "run": v["run"] }).to_string().as_bytes());
            }
            line.key = key
        }
        let text: String = lines.iter().map(Line::write).collect();
        let _ = put(&self.past_list(), text.as_bytes());
        self.past = Some(lines)
    }
}
