//! Writes songs for osu!, Quaver and Etterna, and saves everything you have as one backup file.
use crate::{
    chart::{Chart, Song, Tempo},
    import::clean,
    store::Store,
};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs,
    io::{BufWriter, Write},
    path::Path,
};
use unicode_normalization::UnicodeNormalization;
use zip::{write::SimpleFileOptions, CompressionMethod};

fn whole(t: f64) -> i64 {
    (t * 1000. + 0.5).floor() as i64
}

fn plain(s: &str) -> String {
    s.nfkd()
        .filter(|c| (' '..='~').contains(c))
        .collect::<String>()
        .trim()
        .into()
}

pub fn file_safe(s: &str) -> String {
    let t: String = clean(s)
        .chars()
        .filter(|c| !"<>:\"/\\|?*".contains(*c) && *c >= ' ')
        .collect();
    let t: String = t.trim_end_matches(['.', ' ']).chars().take(80).collect();
    if t.is_empty() {
        "Song".into()
    } else {
        t
    }
}

fn chart_name(c: &Chart) -> String {
    format!("{}K {}", c.keys, clean(&c.name))
}

fn or<'a>(a: &'a str, b: &'a str) -> &'a str {
    if a.is_empty() {
        b
    } else {
        a
    }
}

fn round(v: f64, n: usize) -> f64 {
    format!("{v:.n$}").parse::<f64>().unwrap_or(v) + 0.
}

pub fn to_osu(s: &Song, c: &Chart, audio: &str) -> String {
    let (l, m) = (s.tempo_of(c), s.main_bpm(c));
    let mut red = vec![];
    for t in l {
        let at = round(t.at * 1000., 3);
        red.push(format!("{at},{},4,2,0,100,1,0", 60000. / t.bpm));
        if l.len() > 1 {
            red.push(format!("{at},{},4,2,0,100,0,0", -100. * (t.bpm / m).clamp(0.1, 10.)))
        }
    } // osu! speeds the scroll up with the tempo; the second line cancels that
    let (pt, pa, ca) = (plain(&s.title), plain(&s.artist), clean(&s.artist));
    let mut o: Vec<String> = ["osu file format v14", "", "[General]"].map(String::from).to_vec();
    o.push(format!("AudioFilename: {audio}"));
    o.extend(
        [
            "AudioLeadIn: 0",
            "PreviewTime: -1",
            "Countdown: 0",
            "SampleSet: Soft",
            "StackLeniency: 0.7",
            "Mode: 3",
            "LetterboxInBreaks: 0",
            "SpecialStyle: 0",
            "WidescreenStoryboard: 0",
            "",
            "[Editor]",
            "DistanceSpacing: 1",
            "BeatDivisor: 4",
            "GridSize: 4",
            "TimelineZoom: 1",
            "",
            "[Metadata]",
        ]
        .map(String::from),
    );
    o.extend([
        format!("Title:{}", or(&pt, "Song")),
        format!("TitleUnicode:{}", clean(&s.title)),
        format!("Artist:{}", or(&pa, "Unknown")),
        format!("ArtistUnicode:{}", or(&ca, "Unknown")),
        "Creator:Featherkey".into(),
        format!("Version:{}", chart_name(c)),
        "Source:".into(),
        "Tags:".into(),
        "BeatmapID:0".into(),
        "BeatmapSetID:-1".into(),
        "".into(),
        "[Difficulty]".into(),
        "HPDrainRate:8".into(),
        format!("CircleSize:{}", c.keys),
    ]);
    o.extend(
        [
            "OverallDifficulty:8",
            "ApproachRate:5",
            "SliderMultiplier:1.4",
            "SliderTickRate:1",
            "",
            "[Events]",
            "//Background and Video events",
            "//Break Periods",
            "",
            "[TimingPoints]",
        ]
        .map(String::from),
    );
    o.extend(red);
    o.extend(["".into(), "[HitObjects]".to_string()]);
    o.extend(c.notes.iter().map(|n| {
        let x = ((n.lane as f64 + 0.5) * 512. / c.keys as f64).floor();
        if n.end > 0. {
            format!(
                "{x},192,{},128,0,{}:0:0:0:0:",
                whole(n.time),
                whole(n.end).max(whole(n.time) + 1)
            )
        } else {
            format!("{x},192,{},1,0,0:0:0:0:", whole(n.time))
        }
    }));
    o.push(String::new());
    o.join("\r\n")
}

pub fn to_qua(s: &Song, c: &Chart, audio: &str) -> String {
    let q = |x: &str| serde_json::to_string(&clean(x)).unwrap();
    let mut o: Vec<String> = vec![
        format!("AudioFile: {audio}"),
        "SongPreviewTime: 0".into(),
        "BackgroundFile: ''".into(),
        "MapId: -1".into(),
        "MapSetId: -1".into(),
        format!("Mode: Keys{}", c.keys),
        format!("Title: {}", q(&s.title)),
        format!("Artist: {}", q(or(&s.artist, "Unknown"))),
        "Source: ''".into(),
        "Tags: ''".into(),
        "Creator: Featherkey".into(),
        format!("DifficultyName: {}", q(&chart_name(c))),
        "Description: Made in Featherkey".into(),
        "BPMDoesNotAffectScrollVelocity: true".into(),
        "EditorLayers: []".into(),
        "CustomAudioSamples: []".into(),
        "SoundEffects: []".into(),
        "TimingPoints:".into(),
    ];
    for t in s.tempo_of(c) {
        o.push(format!("- StartTime: {}", whole(t.at)));
        o.push(format!("  Bpm: {}", round(t.bpm, 4)))
    }
    o.extend(["SliderVelocities: []".into(), "HitObjects:".to_string()]);
    for n in &c.notes {
        o.push(format!("- StartTime: {}", whole(n.time)));
        o.push(format!("  Lane: {}", n.lane + 1));
        if n.end > 0. {
            o.push(format!("  EndTime: {}", whole(n.end).max(whole(n.time) + 1)))
        }
        o.push("  KeySounds: []".into())
    }
    o.push(String::new());
    o.join("\n")
}

/// Notes live on beats here, down to 1/192 of a bar.
pub fn to_sm(s: &Song, charts: &[&Chart], audio: &str) -> String {
    let v = |x: &str| clean(x).replace([':', ';', '#', '\\'], " ").trim().to_string();
    let mut seg: Vec<Tempo> = s.tempo_of(charts[0]).to_vec();
    let first = charts.iter().fold(1e9f64, |a, c| a.min(c.notes[0].time));
    while first < seg[0].at - 0.001 {
        seg[0].at -= 240. / seg[0].bpm
    }
    let mut beats = vec![0f64];
    for i in 1..seg.len() {
        let d = seg[i].at - seg[i - 1].at;
        let r = (d * seg[i - 1].bpm / 60. * 48. + 0.5).floor().max(1.);
        beats.push(beats[i - 1] + r / 48.);
        seg[i - 1].bpm = r / 48. * 60. / d
    } // every change lands on a row, so nothing drifts
    let row = |t: f64| {
        let mut i = seg.len() - 1;
        while i > 0 && seg[i].at > t + 1e-6 {
            i -= 1
        }
        ((beats[i] + (t - seg[i].at) * seg[i].bpm / 60.) * 48. + 0.5)
            .floor()
            .max(0.) as i64
    };
    let mut o = vec![
        format!("#TITLE:{};", v(&s.title)),
        "#SUBTITLE:;".into(),
        format!("#ARTIST:{};", v(or(&s.artist, "Unknown"))),
        "#CREDIT:Featherkey;".into(),
        format!("#MUSIC:{audio};"),
        format!("#OFFSET:{:.6};", 0. - seg[0].at),
        "#SAMPLESTART:0.000;".into(),
        "#SAMPLELENGTH:12.000;".into(),
        "#SELECTABLE:YES;".into(),
        format!(
            "#BPMS:{};",
            seg.iter()
                .zip(&beats)
                .map(|(t, b)| format!("{b:.6}={:.6}", t.bpm))
                .collect::<Vec<_>>()
                .join("\n,")
        ),
        "#STOPS:;".into(),
        "".into(),
    ];
    let mut l: Vec<&Chart> = charts.to_vec();
    l.sort_by_key(|c| (c.keys, c.notes.len()));
    let mut used: HashMap<usize, usize> = HashMap::new();
    for c in l {
        let i = *used.entry(c.keys).and_modify(|x| *x += 1).or_insert(0);
        let slot = ["Easy", "Medium", "Hard", "Challenge"].get(i).unwrap_or(&"Edit");
        let mut cells: HashMap<i64, [u8; 7]> = HashMap::new();
        let mut put = |mut r: i64, l: usize, x: u8| {
            while x == b'3' && r > 0 && cells.get(&r).map_or(false, |q| q[l] != b'0') {
                r -= 1
            }
            let q = cells.entry(r).or_insert([b'0'; 7]);
            if q[l] == b'0' {
                q[l] = x
            }
        };
        for n in &c.notes {
            put(row(n.time), n.lane, if n.end > 0. { b'2' } else { b'1' })
        }
        for n in &c.notes {
            if n.end > 0. {
                put((row(n.time) + 1).max(row(n.end)), n.lane, b'3')
            }
        }
        let last = cells.keys().max().unwrap_or(&0) / 192;
        let bars: Vec<String> = (0..=last)
            .map(|m| {
                let rows: Vec<i64> = (0..192).filter(|r| cells.contains_key(&(m * 192 + r))).collect();
                let d = [4, 8, 12, 16, 24, 32, 48, 64, 96, 192]
                    .into_iter()
                    .find(|d| rows.iter().all(|r| r % (192 / d) == 0))
                    .unwrap();
                (0..d)
                    .map(|j| {
                        cells.get(&(m * 192 + j * 192 / d)).map_or("0".repeat(c.keys), |q| {
                            String::from_utf8_lossy(&q[..c.keys]).to_string()
                        })
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .collect();
        let nps = c.notes.len() as f64 / (c.notes[c.notes.len() - 1].time - c.notes[0].time).max(1.);
        o.extend([
            "#NOTES:".into(),
            format!(
                "     {}:",
                ["dance-single", "pump-single", "dance-solo", "kb7-single"][c.keys - 4]
            ),
            format!("     {}:", v(&c.name)),
            format!("     {slot}:"),
            format!("     {}:", (nps * 2. + 0.5).floor().max(1.)),
            "     0,0,0,0,0:".into(),
            bars.join("\n,\n") + "\n;",
            "".into(),
        ])
    }
    o.join("\n")
}

/// Names the pictures inside a chart file that was just written.
fn with_art(k: Kind, t: String, back: &str, card: &str) -> String {
    match k {
        Kind::Osu if !back.is_empty() => t.replacen(
            "//Background and Video events",
            &format!("//Background and Video events\r\n0,0,\"{back}\",0,0"),
            1,
        ),
        Kind::Quaver if !back.is_empty() => t.replacen("BackgroundFile: ''", &format!("BackgroundFile: {back}"), 1),
        Kind::Etterna => {
            let mut m = String::new();
            if !back.is_empty() {
                m += &format!("#BACKGROUND:{back};\n")
            }
            if !card.is_empty() {
                m += &format!("#BANNER:{card};\n")
            }
            t.replacen("#MUSIC:", &format!("{m}#MUSIC:"), 1)
        }
        _ => t,
    }
}

/// What kind of sound file it is, by its first bytes.
fn sound_ext(b: &[u8]) -> &'static str {
    if crate::audio::is_mix(b) {
        // no other game knows these
        "mix"
    } else if b.starts_with(b"OggS") {
        if b.get(28..36) == Some(b"OpusHead") {
            "opus"
        } else {
            "ogg"
        }
    } else if b.starts_with(b"fLaC") {
        "flac"
    } else if b.starts_with(b"RIFF") {
        "wav"
    } else if b.get(4..8) == Some(b"ftyp") {
        "m4a"
    } else {
        "mp3"
    }
}

/// Any sound file as a .wav.
pub fn wav(b: Vec<u8>) -> Result<Vec<u8>, String> {
    let p = crate::audio::decode(b)?;
    let n = p.data.len() * 4;
    let r = p.rate as u32;
    let mut o = Vec::with_capacity(n + 44);
    o.extend(b"RIFF");
    o.extend((n as u32 + 36).to_le_bytes());
    o.extend(b"WAVEfmt ");
    o.extend(16u32.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    o.extend(2u16.to_le_bytes());
    o.extend(r.to_le_bytes());
    o.extend((r * 4).to_le_bytes());
    o.extend(4u16.to_le_bytes());
    o.extend(16u16.to_le_bytes());
    o.extend(b"data");
    o.extend((n as u32).to_le_bytes());
    for s in &p.data {
        for c in s {
            o.extend(((c.clamp(-1., 1.) * 32767.) as i16).to_le_bytes())
        }
    }
    Ok(o)
}

struct Zip<W: Write + std::io::Seek>(zip::ZipWriter<W>);

impl<W: Write + std::io::Seek> Zip<W> {
    fn add(&mut self, name: &str, b: &[u8]) -> Result<(), String> {
        let small = name.ends_with(".txt")
            || name.ends_with(".json")
            || matches!(name.rsplit('.').next(), Some("osu" | "qua" | "sm"));
        let o = SimpleFileOptions::default().compression_method(if small {
            CompressionMethod::Deflated
        } else {
            CompressionMethod::Stored
        });
        self.0.start_file(name, o).map_err(|e| e.to_string())?;
        self.0.write_all(b).map_err(|e| e.to_string())
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Osu,
    Quaver,
    Etterna,
    Own,
}

impl Kind {
    pub fn ext(self) -> &'static str {
        match self {
            Kind::Osu => "osz",
            Kind::Quaver => "qp",
            Kind::Etterna => "zip",
            Kind::Own => "txt",
        }
    }
}

/// Writes one song.
pub fn export(st: &Store, s: &Song, charts: &[usize], k: Kind, to: &Path) -> Result<String, String> {
    export_all(st, &[(s, charts.to_vec())], k, to)
}

/// Writes songs that came as one, as one. Each keeps its own sound and picture. The sound goes in as it is when the other
/// game can read it, so nothing is lost.
pub fn export_all(st: &Store, songs: &[(&Song, Vec<usize>)], k: Kind, to: &Path) -> Result<String, String> {
    let mut parts: Vec<(Song, Vec<Chart>)> = vec![];
    for (s, charts) in songs {
        let l: Vec<Chart> = charts
            .iter()
            .map(|&i| s.charts[i].clone())
            .filter(|c| !c.notes.is_empty())
            .collect();
        if !l.is_empty() {
            parts.push(((*s).clone(), l))
        }
    }
    let Some((first, _)) = parts.first() else {
        return Err("There are no notes to export yet.".into());
    };
    let pack = songs.len() > 1;
    let big = st.big_title(first).to_string();
    let text = |s: &Song, l: Vec<Chart>| {
        let one = Song { charts: l, ..s.clone() };
        crate::chart::write(&one, false)
    };
    if k == Kind::Own && !pack {
        let (s, l) = parts.remove(0);
        fs::write(to, text(&s, l)).map_err(|e| e.to_string())?;
        return Ok("Saved. Drop it on Featherkey to add it back.".into());
    }
    let mut z = Zip(zip::ZipWriter::new(BufWriter::new(
        fs::File::create(to).map_err(|e| e.to_string())?,
    )));
    // no two files with the same name
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut free = |n: String| {
        let q = seen.entry(n.to_lowercase()).and_modify(|v| *v += 1).or_insert(1);
        if *q > 1 {
            format!("{n} {q}")
        } else {
            n
        }
    };
    for (i, (mut s, l)) in parts.into_iter().enumerate() {
        if k == Kind::Own {
            let n = free(file_safe(&s.title));
            z.add(&format!("{n}.txt"), text(&s, l).as_bytes())?;
            continue;
        }
        let b = st.audio(&s).map_err(|e| format!("{}: {e}", s.title))?;
        let e = sound_ext(&b);
        let (b, e) = if matches!(e, "mp3" | "ogg") || (e == "wav" && k == Kind::Etterna) {
            (b, e)
        } else {
            (wav(b).map_err(|e| format!("{}: {e}", s.title))?, "wav")
        };
        // Etterna has a folder for each, the others share one
        let end = if i > 0 && k != Kind::Etterna {
            format!(" {}", i + 1)
        } else {
            String::new()
        };
        let audio = format!("audio{end}.{e}");
        let d = st.song_dir(&s.id);
        let pic = |f: &str, n: &str| {
            fs::read(d.join(f))
                .ok()
                .map(|b| (format!("{n}{end}.{}", crate::art::ext(&b)), b))
        };
        let (back, card) = (pic("back", "bg"), pic("card", "banner"));
        let (bn, cn) = (back.as_ref().map_or("", |x| &x.0), card.as_ref().map_or("", |x| &x.0));
        if k == Kind::Etterna {
            let mut sets: Vec<(Vec<Tempo>, Vec<&Chart>)> = vec![];
            for c in &l {
                let t = s.tempo_of(c);
                match sets.iter_mut().find(|x| x.0 == t) {
                    Some(x) => x.1.push(c),
                    None => sets.push((t.to_vec(), vec![c])),
                }
            }
            let folder = if pack {
                file_safe(&big)
            } else {
                "Featherkey".to_string()
            };
            for (_, l) in &sets {
                let d = free(file_safe(&s.title));
                z.add(
                    &format!("{folder}/{d}/{d}.sm"),
                    with_art(k, to_sm(&s, l, &audio), bn, cn).as_bytes(),
                )?;
                for (n, b) in back.iter().chain(&card) {
                    z.add(&format!("{folder}/{d}/{n}"), b)?
                }
                z.add(&format!("{folder}/{d}/{audio}"), &b)?
            }
            continue;
        }
        // these games put them together by their title
        if !s.original_title.is_empty() && s.original_title == big {
            s.title = big.clone()
        }
        for c in &l {
            let x = if k == Kind::Osu { "osu" } else { "qua" };
            let name = if s.artist.is_empty() {
                s.title.clone()
            } else {
                format!("{} - {}", s.artist, s.title)
            };
            let n = free(format!("{} [{}]", file_safe(&name), file_safe(&chart_name(c))));
            let t = if k == Kind::Osu {
                to_osu(&s, c, &audio)
            } else {
                to_qua(&s, c, &audio)
            };
            z.add(&format!("{n}.{x}"), with_art(k, t, bn, "").as_bytes())?
        }
        z.add(&audio, &b)?;
        if let Some((n, b)) = &back {
            z.add(n, b)?
        }
    }
    z.0.finish().map_err(|e| e.to_string())?;
    Ok(match k {
        Kind::Osu => "Saved. Double-click the .osz to add it to osu!.".into(),
        Kind::Quaver => "Saved. Double-click the .qp, or drag it onto Quaver.".into(),
        Kind::Etterna => format!(
            "Saved. Unzip it and put the {} folder in Etterna's Songs folder.",
            if pack { file_safe(&big) } else { "Featherkey".into() }
        ),
        Kind::Own => "Saved. Drop it on Featherkey to add it back.".into(),
    })
}

#[derive(Clone, Copy)]
pub struct Want {
    pub songs: bool,
    pub skins: bool,
    pub settings: bool,
    pub scores: bool,
}

const SORTING: [&str; 8] = ["star", "pin", "where", "together", "folders", "open", "song", "pick"];
/// Everything in one .zip.
pub fn backup(st: &Store, w: Want, to: &Path, say: &mut dyn FnMut(String)) -> Result<String, String> {
    let part = to.with_extension("part");
    let mut z = Zip(zip::ZipWriter::new(BufWriter::new(
        fs::File::create(&part).map_err(|e| e.to_string())?,
    )));
    let set = st.settings.write();
    let mut book = json!({ "featherkey": 1, "version": env!("CARGO_PKG_VERSION"), "app": true });
    let rd = |p: &Path| fs::read(p).map_err(|e| format!("{}: {e}", p.display()));
    if w.songs {
        let mut l = vec![];
        let mine: Vec<&Song> = st
            .songs
            .iter()
            .map(|s| &**s)
            .filter(|s| s.charts.iter().any(|c| c.editable))
            .collect();
        for (i, s) in mine.iter().enumerate() {
            say(format!("Packing songs, {} of {}", i + 1, mine.len()));
            let d = st.song_dir(&s.id);
            let n = format!("songs/{:04} {}", i + 1, file_safe(&s.title));
            z.add(&format!("{n}.txt"), &rd(&d.join("chart.txt"))?)?;
            let base = s.id.strip_prefix("built-in:");
            let audio = match (&s.audio, base) {
                (Some(a), None) => {
                    z.add(&format!("{n}.audio"), &rd(a)?)?;
                    Value::from(format!("{n}.audio"))
                }
                _ => Value::Null,
            };
            let mut art = vec![];
            for f in ["back", "card"] {
                art.push(match fs::read(d.join(f)) {
                    Ok(b) => {
                        let q = format!("{n}.{f}");
                        z.add(&q, &b)?;
                        Value::from(q)
                    }
                    Err(_) => Value::Null,
                })
            }
            let mut src: Vec<_> = fs::read_dir(d.join("source"))
                .map(|x| x.flatten().map(|e| e.path()).collect())
                .unwrap_or_default();
            let no = |p: &std::path::PathBuf| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| n.split_once(' '))
                    .and_then(|x| x.0.parse::<usize>().ok())
                    .unwrap_or(0)
            };
            src.sort_by_key(no);
            let mut from = vec![];
            for (j, p) in src.iter().enumerate() {
                let q = format!("{n}/{}.source.txt", j + 1);
                z.add(&q, &rd(p)?)?;
                let f = p.file_name().map_or(String::new(), |x| {
                    x.to_string_lossy()
                        .split_once(' ')
                        .map_or(String::new(), |x| x.1.into())
                });
                from.push(json!([
                    if s.pack.is_empty() {
                        f
                    } else {
                        format!("{}/{}/{f}", s.pack, file_safe(&s.title))
                    },
                    q
                ]))
            }
            l.push(json!({
                "id": s.id,
                "base": base,
                "was": if s.original_title.is_empty() { Value::Null } else { s.original_title.clone().into() },
                "text": format!("{n}.txt"),
                "audio": audio,
                "back": art[0],
                "card": art[1],
                "from": from,
            }))
        }
        let mut pics = vec![];
        for (i, s) in st
            .songs
            .iter()
            .filter(|s| !s.charts.iter().any(|c| c.editable))
            .enumerate()
        {
            if let Ok(b) = fs::read(st.song_dir(&s.id).join("back")) {
                let q = format!("songs/picture {}", i + 1);
                z.add(&q, &b)?;
                pics.push(json!([s.id, q]))
            }
        }
        book["pictures"] = pics.into();
        book["songs"] = l.into();
        book["sorting"] = SORTING
            .iter()
            .map(|k| (k.to_string(), set[*k].clone()))
            .collect::<serde_json::Map<_, _>>()
            .into()
    }
    if w.skins {
        let mut l = vec![];
        for (i, s) in st.skins.iter().enumerate() {
            say(format!("Packing skins, {} of {}", i + 1, st.skins.len()));
            let v: Value = serde_json::from_slice(&rd(&s.dir.join("skin.json"))?).map_err(|e| e.to_string())?;
            let mut files = vec![];
            for (j, f) in v["files"].as_array().map_or(&[][..], |x| x).iter().enumerate() {
                let (Some(p), Some(n)) = (f[0].as_str(), f[1].as_str()) else {
                    continue;
                };
                let q = format!(
                    "skins/{:04} {}/{:04}{}",
                    i + 1,
                    file_safe(&s.name),
                    j + 1,
                    p.rsplit('/')
                        .next()
                        .and_then(|x| x.rfind('.').map(|i| &x[i..]))
                        .unwrap_or("")
                );
                z.add(&q, &rd(&s.dir.join(n))?)?;
                files.push(json!([p, q]))
            }
            l.push(json!({ "meta": v["meta"], "files": files }))
        }
        book["skins"] = l.into()
    }
    if w.settings {
        book["settings"] = set
            .as_object()
            .unwrap()
            .iter()
            .filter(|(k, _)| *k != "best" && *k != "bestOsu" && *k != "ui" && !SORTING.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<serde_json::Map<_, _>>()
            .into()
    }
    if w.scores {
        book["best"] = set["best"].clone();
        let mut l = vec![];
        for e in fs::read_dir(st.dir.join("runs")).into_iter().flatten().flatten() {
            let Some(v) = fs::read(e.path())
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            else {
                continue;
            };
            let Some(id) = v["id"].as_str() else { continue };
            if let Some(x) = id.strip_suffix("|best") {
                l.push(json!({ "id": x, "last": null, "best": v["run"] }))
            } else if let Some(x) = id.strip_suffix("|osu") {
                l.push(json!({ "id": x, "last": null, "best": null, "osu": v["run"] }))
            } else {
                l.push(json!({ "id": id, "last": v["run"], "best": null }))
            }
        }
        book["runs"] = l.into();
        book["history"] = st.pack_past()
    }
    z.add("featherkey.json", book.to_string().as_bytes())?;
    let mut f = z.0.finish().map_err(|e| e.to_string())?;
    f.flush().map_err(|e| e.to_string())?;
    drop(f);
    fs::rename(&part, to).map_err(|e| e.to_string())?;
    Ok(format!(
        "Backup saved, {:.0} MB. Keep it somewhere safe.",
        fs::metadata(to).map_or(0, |m| m.len()) as f64 / 1e6
    ))
}
