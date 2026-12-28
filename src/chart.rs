//! Songs and charts, in Featherkey's own plain text format, plus the timing helpers.
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    pub time: f64,
    pub lane: usize,
    pub end: f64,
} // end is 0 for a tap

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tempo {
    pub at: f64,
    pub bpm: f64,
    pub beat: f64,
} // beat: which beat of the bar it starts on

#[derive(Clone, Debug, Default)]
pub struct Chart {
    pub keys: usize,
    pub name: String,
    pub notes: Vec<Note>,
    pub tempo: Option<Vec<Tempo>>,
    pub editable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub length: f64,
    pub tempo: Vec<Tempo>,
    pub charts: Vec<Chart>,
    pub audio: Option<PathBuf>,
    pub preview: f64,
    pub pack: String,
    pub original_title: String,
}

fn tempo_line(v: &str) -> Option<Tempo> {
    let mut p = v.split(' ').map(|x| x.parse::<f64>());
    Some(Tempo {
        at: p.next()?.ok()? / 1000.,
        bpm: p.next()?.ok()?,
        beat: p.next().and_then(|x| x.ok()).unwrap_or(0.),
    })
}

pub fn parse(text: &str) -> Song {
    let mut s = Song::default();
    for line in text.lines() {
        let Some(c) = line.bytes().next() else { continue };
        if c == b'#' {
            continue;
        }
        if (c == b'-' || c.is_ascii_digit()) && !s.charts.is_empty() {
            let mut p = line.split(' ');
            let (Some(t), Some(l)) = (
                p.next().and_then(|x| x.parse::<f64>().ok()),
                p.next().and_then(|x| x.parse().ok()),
            ) else {
                continue;
            };
            let end = p.next().and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.) / 1000.;
            let ch = s.charts.last_mut().unwrap();
            if l < ch.keys {
                ch.notes.push(Note {
                    time: t / 1000.,
                    lane: l,
                    end,
                })
            }
            continue;
        }
        let (k, v) = line.split_once(' ').unwrap_or((line, ""));
        match k {
            "title" => s.title = v.into(),
            "artist" => s.artist = v.into(),
            "length" => s.length = v.parse().unwrap_or(0.),
            "bpm" => {
                if let Some(t) = tempo_line(v) {
                    match s.charts.last_mut() {
                        Some(c) => c.tempo.get_or_insert_with(Vec::new).push(t),
                        None => s.tempo.push(t),
                    }
                }
            }
            "chart" => {
                let (n, name) = v.split_once(' ').unwrap_or((v, "Chart"));
                s.charts.push(Chart {
                    keys: n.parse().unwrap_or(4),
                    name: name.into(),
                    ..Default::default()
                })
            }
            _ => {}
        }
    }
    if s.tempo.is_empty() {
        s.tempo.push(Tempo {
            at: 0.,
            bpm: 120.,
            beat: 0.,
        })
    }
    s.charts.retain(|c| (4..=6).contains(&c.keys));
    s
}

/// Writes the song file. Times are in milliseconds, with two decimals.
pub fn write(s: &Song, only_mine: bool) -> String {
    let ms = |t: f64| ((t * 1e5 + 0.5).floor() / 100.).to_string();
    let clean = |t: &str| t.replace(['\r', '\n'], " ").trim().to_string();
    let bpm = |l: &[Tempo]| {
        l.iter()
            .map(|t| {
                format!(
                    "bpm {} {}{}",
                    (t.at * 1e7).round() / 1e4,
                    t.bpm,
                    if t.beat != 0. {
                        format!(" {}", t.beat)
                    } else {
                        String::new()
                    }
                )
            })
            .collect::<Vec<_>>()
    };
    let mut o = vec![
        "featherkey 1".to_string(),
        format!("title {}", clean(&s.title)),
        format!("artist {}", clean(&s.artist)),
        "audio own".into(),
        format!("length {}", s.length),
    ];
    o.extend(bpm(&s.tempo));
    for c in s.charts.iter().filter(|c| !only_mine || c.editable) {
        let n = clean(&c.name);
        o.push(format!("chart {} {}", c.keys, if n.is_empty() { "Chart" } else { &n }));
        if let Some(t) = &c.tempo {
            o.extend(bpm(t))
        }
        o.extend(c.notes.iter().map(|n| {
            if n.end > 0. {
                format!("{} {} {}", ms(n.time), n.lane, ms(n.end))
            } else {
                format!("{} {}", ms(n.time), n.lane)
            }
        }))
    }
    o.join("\n")
}

pub fn seg_at(l: &[Tempo], t: f64) -> usize {
    l.partition_point(|x| x.at <= t + 1e-6).saturating_sub(1)
}

/// How many beats into the song a moment is.
pub fn beat_at(l: &[Tempo], t: f64) -> f64 {
    let x = &l[seg_at(l, t)];
    x.beat + (t - x.at) * x.bpm / 60.
}

impl Song {
    pub fn tempo_of<'a>(&'a self, c: &'a Chart) -> &'a [Tempo] {
        c.tempo.as_deref().unwrap_or(&self.tempo)
    }

    /// The tempo the chart spends the most time at.
    pub fn main_bpm(&self, c: &Chart) -> f64 {
        let l = self.tempo_of(c);
        let end = self.length.max(l[l.len() - 1].at + 1.);
        let mut by: Vec<(i64, f64)> = vec![];
        for (i, x) in l.iter().enumerate() {
            let d = (l.get(i + 1).map_or(end, |n| n.at) - x.at.max(0.)).max(0.);
            let k = (x.bpm * 10.).round() as i64;
            match by.iter_mut().find(|b| b.0 == k) {
                Some(b) => b.1 += d,
                None => by.push((k, d)),
            }
        }
        by.iter().fold((0, -1.), |a, b| if b.1 > a.1 { *b } else { a }).0 as f64 / 10.
    }
}

impl Chart {
    /// Notes per second along the song, at `n` spots: every one counts the notes in the second around it, at this
    /// speed.
    pub fn busy(&self, len: f64, n: usize, rate: f64) -> Vec<u32> {
        let (mut a, mut b) = (0, 0);
        (0..n)
            .map(|i| {
                let t = (i as f64 + 0.5) / n as f64 * len;
                while a < self.notes.len() && self.notes[a].time < t - rate / 2. {
                    a += 1
                }
                while b < self.notes.len() && self.notes[b].time < t + rate / 2. {
                    b += 1
                }
                (b.max(a) - a) as u32
            })
            .collect()
    }

    pub fn nps(&self) -> f64 {
        if self.notes.len() < 2 {
            0.
        } else {
            self.notes.len() as f64 / (self.notes[self.notes.len() - 1].time - self.notes[0].time).max(1.)
        }
    }
}

/// Where the chart's author said the good part is, read from the original file.
pub fn preview_point(source: &str) -> f64 {
    if let Some(i) = source.find("PreviewTime:") {
        return source[i + 12..]
            .trim_start()
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .and_then(|x| x.parse::<f64>().ok())
            .unwrap_or(0.)
            / 1000.;
    }
    if let Some(i) = source.to_ascii_uppercase().find("#SAMPLESTART:") {
        return source
            .get(i + 13..)
            .unwrap_or("")
            .trim_start()
            .split(|c: char| !(c.is_ascii_digit() || c == '.'))
            .next()
            .and_then(|x| x.parse().ok())
            .unwrap_or(0.);
    }
    0.
}
