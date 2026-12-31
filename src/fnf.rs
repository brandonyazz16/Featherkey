//! Friday Night Funkin' mods: Codename, Psych, the base game (V-Slice) and Kade, which older mods use as well. Their
//! songs are turned into charts and sounds the rest of the importer knows.
use crate::import::{dir_of, ext, is_sound, stem, text, Item};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
    sync::Arc,
};

/// One difficulty, with the side you play and the one you play against.
#[derive(Default)]
struct Side {
    title: String,
    artist: String,
    level: String,
    keys: usize,
    /// ms, column, ms it ends or 0
    notes: Vec<(f64, usize, f64)>,
    enemy: Vec<(f64, usize, f64)>,
    enemy_keys: usize,
    /// Who sings: you, and the enemy.
    cast: [String; 2],
    /// ms, BPM
    tempo: Vec<(f64, f64)>,
    preview: f64,
    /// Names the sounds may have, best first: the song without voices, then each voice.
    inst: Vec<String>,
    voices: Vec<Vec<String>>,
    /// Only used when none of those voices are there.
    or: Vec<String>,
    /// Other names the folder of the song may have.
    known: String,
}

pub(crate) fn num(v: &Value) -> f64 {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        .unwrap_or(0.)
}

pub(crate) fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], |l| l)
}

pub(crate) fn word<'a>(v: &'a Value) -> &'a str {
    v.as_str().map_or("", |s| s.trim())
}

/// The same song is written "Dad Battle", "dad-battle" and "dadbattle".
pub(crate) fn plain(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// "dad-battle" as people write it.
pub(crate) fn pretty(s: &str) -> String {
    if s.chars().any(|c| c.is_uppercase()) {
        return s.trim().replace('_', " ");
    }
    let up = |w: &str| {
        let mut c = w.chars();
        c.next()
            .map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
    };
    s.split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .map(up)
        .collect::<Vec<_>>()
        .join(" ")
}

fn last_dir(p: &str) -> &str {
    dir_of(p).trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

/// The first thing in a file. Some old charts have rubbish after it.
fn json(f: &Item) -> Option<Value> {
    let t = text(&f.bytes().ok()?);
    serde_json::Deserializer::from_str(&t).into_iter().next()?.ok()
}

/// Notes you are meant to miss.
fn harmful(kind: &str) -> bool {
    let k = kind.to_lowercase();
    ["hurt", "mine", "bomb", "death", "poison", "fire", "kill", "avoid"]
        .iter()
        .any(|w| k.contains(w))
}

/// What a song's folder knows about it: Codename's meta.json, Kade's _meta.json.
struct Near<'a> {
    files: &'a HashMap<String, usize>,
    list: &'a [Item],
}

impl Near<'_> {
    fn read(&self, path: String) -> Option<Value> {
        json(&self.list[*self.files.get(&path.to_lowercase())?])
    }
}

/// Which difficulty a file is, by its name: "bopeebo-hard.json", or "hard.json".
fn level_of(p: &str) -> String {
    let (s, d) = (stem(p), last_dir(p));
    if plain(&s) == plain(d) {
        return "Normal".into();
    }
    // the name of the song may be spelled a bit differently
    let cut = (1..s.len()).find(|&i| s.is_char_boundary(i) && s[i..].starts_with('-') && plain(&s[..i]) == plain(d));
    pretty(cut.map_or(&s, |i| &s[i + 1..]))
}

fn codename(v: &Value, f: &Item, near: &Near) -> Option<Side> {
    // songs/name/charts/hard.json, or songs/name/charts/variant/hard.json
    let (home, inner) = match f.path.rfind("/charts/") {
        Some(i) => (&f.path[..=i], &f.path[i + 8..]),
        None => (dir_of(&f.path), ""),
    };
    let variant = inner.rsplit_once('/').map_or("", |x| x.0);
    let level = stem(&f.path);
    let mut metas = vec![];
    if !variant.is_empty() {
        metas.push(format!("{home}meta-{variant}-{level}.json"));
        metas.push(format!("{home}meta-{variant}.json"))
    }
    metas.push(format!("{home}meta-{level}.json"));
    metas.push(format!("{home}meta.json"));
    let own = metas[..metas.len() - 2]
        .iter()
        .any(|m| near.files.contains_key(&m.to_lowercase()));
    let meta = metas.into_iter().find_map(|p| near.read(p)).unwrap_or_default();
    let get = |k: &str| {
        let x = &v["meta"][k];
        if x.is_null() { &meta[k] } else { x }.clone()
    };
    let folder = last_dir(home).to_string();
    let title = get("displayName");
    let mut title = if word(&title).is_empty() {
        pretty(&folder)
    } else {
        word(&title).into()
    };
    if !variant.is_empty() && !own {
        title += &format!(" {}", pretty(variant))
    }
    let mut o = Side {
        title,
        level: pretty(&level),
        known: folder,
        ..Default::default()
    };
    if v["codenameChart"] == true || v["codenameChart"] == "true" {
        let kinds = list(&v["noteTypes"]);
        let notes = |l: &Value| -> Vec<(f64, usize, f64)> {
            list(&l["notes"])
                .iter()
                .filter(|n| {
                    let k = num(&n["type"]) as usize;
                    k == 0 || !kinds.get(k - 1).map_or(false, |k| harmful(word(k)))
                })
                .filter(|n| num(&n["id"]) >= 0.)
                .map(|n| {
                    let (t, long) = (num(&n["time"]), num(&n["sLen"]));
                    (t, num(&n["id"]) as usize, if long > 0. { t + long } else { 0. })
                })
                .collect()
        };
        let lines = list(&v["strumLines"]);
        let keys = |l: &Value| match num(&l["keyCount"]) as usize {
            0 => 4,
            k => k,
        };
        // the busiest one, when a side has a few
        let side = |kind: f64| {
            lines
                .iter()
                .filter(|l| num(&l["type"]) == kind)
                .max_by_key(|l| list(&l["notes"]).len())
        };
        let who = |l: &Value| word(&l["characters"][0]).to_string();
        if let Some(l) = side(1.) {
            (o.keys, o.notes, o.cast[0]) = (keys(l), notes(l), who(l))
        }
        if let Some(l) = side(0.) {
            (o.enemy_keys, o.enemy, o.cast[1]) = (keys(l), notes(l), who(l))
        }
        o.tempo.push((0., num(&get("bpm"))));
        let more = near.read(format!("{home}events.json")).unwrap_or_default();
        for e in list(&v["events"]).iter().chain(list(&more["events"])) {
            if word(&e["name"]) == "BPM Change" || e["type"] == 2 {
                o.tempo.push((num(&e["time"]), num(&e["params"][0])))
            }
        }
        for l in lines {
            let own = word(&l["vocalsSuffix"]);
            if !own.is_empty() {
                o.voices
                    .push(vec![format!("Voices{own}-{level}"), format!("Voices{own}")])
            }
        }
    } else {
        // it also takes charts of the older kind as they are
        let old = older(v, f, near)?;
        (o.keys, o.notes, o.tempo) = (old.keys, old.notes, old.tempo);
        (o.enemy_keys, o.enemy, o.cast) = (old.enemy_keys, old.enemy, old.cast);
        o.voices = old.voices
    }
    let (inst, voice) = (get("instSuffix"), get("vocalsSuffix"));
    let (inst, voice) = (word(&inst), word(&voice));
    o.inst = vec![format!("Inst{inst}-{level}"), format!("Inst{inst}"), "Inst".into()];
    if get("needsVoices") == false {
        o.voices.clear()
    } else {
        // the shared voices play next to those of each side
        o.voices
            .push(vec![format!("Voices{voice}-{level}"), format!("Voices{voice}")])
    }
    Some(o)
}

/// Psych, Kade, and everything made before them.
fn older(v: &Value, f: &Item, near: &Near) -> Option<Side> {
    let s = if v["song"].is_object() { &v["song"] } else { v };
    let parts = s["notes"].as_array()?;
    if !parts.iter().any(|p| p["sectionNotes"].is_array()) {
        return None;
    }
    let dir = dir_of(&f.path);
    let meta = near.read(format!("{dir}_meta.json")).unwrap_or_default();
    let sides = word(&s["format"]).starts_with("psych_v1");
    let kade = !s["chartVersion"].is_null() || !s["eventObjects"].is_null();
    // more than four keys is written down by the mods that have it
    let most = parts
        .iter()
        .flat_map(|p| list(&p["sectionNotes"]))
        .map(|n| num(&n[1]) as i64)
        .max()
        .unwrap_or(0);
    let keys = if num(&s["mania"]) > 0. && most >= 8 {
        (most / 2 + 1) as usize
    } else {
        4
    };
    let mut bpm = num(&s["bpm"]);
    let mut tempo = vec![(0., bpm)];
    let (mut you, mut them) = (vec![], vec![]);
    let mut at = 0.;
    for p in parts {
        let new = num(&p["bpm"]);
        if p["changeBPM"] == true && new > 0. && new != bpm {
            bpm = new;
            tempo.push((at, bpm))
        }
        let steps = match (num(&p["sectionBeats"]), num(&p["lengthInSteps"])) {
            (b, _) if b > 0. => b * 4.,
            (_, l) if l > 0. => l,
            _ => 16.,
        };
        at += steps * 15000. / bpm.max(1.);
        for n in list(&p["sectionNotes"]) {
            let (t, c, long) = (num(&n[0]), num(&n[1]), num(&n[2]));
            // events were kept between the notes once
            if c < 0. || harmful(word(&n[3])) || (!kade && n[3] == 3) {
                continue;
            }
            let c = c as usize;
            let first = c < keys;
            let yours = if sides {
                first
            } else {
                first == (p["mustHitSection"] == true)
            };
            let l = if yours { &mut you } else { &mut them };
            l.push((t, c % keys, if long > 0. { t + long } else { 0. }))
        }
    }
    if kade && tempo.len() == 1 {
        // Kade's editor counts in beats
        let (mut t, mut beat, mut now) = (0., 0., tempo[0].1);
        for e in list(&s["eventObjects"]) {
            if word(&e["type"]) == "BPM Change" && num(&e["position"]) > beat {
                let to = num(&e["position"]);
                t += (to - beat) * 60000. / f64::max(now, 1.);
                (beat, now) = (to, num(&e["value"]));
                tempo.push((t, now))
            }
        }
    }
    let song = word(&s["song"]);
    let title = [word(&meta["name"]), word(&s["songName"]), song, last_dir(dir)]
        .into_iter()
        .find(|x| !x.is_empty())
        .map(pretty)
        .unwrap_or(stem(&f.path));
    let level = level_of(&f.path);
    Some(Side {
        title,
        artist: word(&s["artist"]).into(),
        level,
        keys,
        notes: you,
        enemy: them,
        enemy_keys: keys,
        cast: ["player1", "player2"].map(|k| word(&s[k]).into()),
        tempo,
        inst: vec!["Inst".into()],
        voices: if s["needsVoices"] == false {
            vec![]
        } else {
            vec![vec!["Voices-Player".into()], vec!["Voices-Opponent".into()]]
        },
        or: if s["needsVoices"] == false {
            vec![]
        } else {
            vec!["Voices".into()]
        },
        known: song.into(),
        ..Default::default()
    })
}

/// The base game since 2024: every difficulty in one file, and everything else in another.
fn base_game(v: &Value, f: &Item, near: &Near) -> Vec<Side> {
    let s = stem(&f.path);
    let (id, variant) = s.split_once("-chart").unwrap_or((&s, ""));
    let end = if variant.is_empty() {
        String::new()
    } else {
        format!("-{}", variant.trim_start_matches('-'))
    };
    let dir = dir_of(&f.path);
    let meta = near.read(format!("{dir}{id}-metadata{end}.json")).unwrap_or_default();
    let play = &meta["playData"];
    let who = &play["characters"];
    let mut title = match word(&meta["songName"]) {
        "" => pretty(id),
        x => x.to_string(),
    };
    let variant = pretty(end.trim_start_matches('-'));
    if !variant.is_empty() && !title.to_lowercase().contains(&variant.to_lowercase()) {
        title += &format!(" {variant}")
    }
    let mut voices = vec![];
    for (many, one) in [("playerVocals", "player"), ("opponentVocals", "opponent")] {
        let mut l: Vec<&str> = list(&who[many]).iter().map(word).collect();
        if l.is_empty() {
            l.push(word(&who[one]))
        }
        for name in l.into_iter().filter(|x| !x.is_empty()) {
            // "bf-car" may only have the voice of "bf"
            let parts: Vec<&str> = name.split('-').collect();
            let shorter = |e: &str| {
                (1..=parts.len())
                    .rev()
                    .map(|n| format!("Voices-{}{e}", parts[..n].join("-")))
                    .collect::<Vec<_>>()
            };
            let mut l = shorter(&end);
            if !end.is_empty() {
                l.extend(shorter(""))
            }
            voices.push(l)
        }
    }
    let mut inst = vec![];
    if !word(&who["instrumental"]).is_empty() {
        inst.push(format!("Inst-{}", word(&who["instrumental"])))
    }
    inst.push(format!("Inst{end}"));
    inst.push("Inst".into());
    let off = num(&meta["offsets"]["instrumental"]);
    let tempo: Vec<(f64, f64)> = list(&meta["timeChanges"])
        .iter()
        .map(|t| (num(&t["t"]) - off, num(&t["bpm"])))
        .collect();
    let Some(levels) = v["notes"].as_object() else {
        return vec![];
    };
    levels
        .iter()
        .map(|(level, l)| {
            let side = |from: usize| -> Vec<(f64, usize, f64)> {
                list(l)
                    .iter()
                    .filter(|n| !harmful(word(&n["k"])) && num(&n["d"]) >= 0.)
                    .filter(|n| num(&n["d"]) as usize / 4 == from)
                    .map(|n| {
                        let (t, long) = (num(&n["t"]) - off, num(&n["l"]));
                        (t, num(&n["d"]) as usize % 4, if long > 0. { t + long } else { 0. })
                    })
                    .collect()
            };
            Side {
                title: title.clone(),
                artist: match word(&meta["artist"]) {
                    "Unknown" => String::new(),
                    a => a.into(),
                },
                level: pretty(level),
                keys: 4,
                notes: side(0),
                enemy: side(1),
                enemy_keys: 4,
                cast: ["player", "opponent"].map(|k| word(&who[k]).into()),
                tempo: tempo.clone(),
                // a share of the song in some files, ms in the others
                preview: Some(num(&play["previewStart"])).filter(|x| *x > 1.).unwrap_or(0.),
                inst: inst.clone(),
                voices: voices.clone(),
                or: vec![format!("Voices{end}"), "Voices".into()],
                known: id.into(),
            }
        })
        .collect()
}

/// Any of them. Nothing if it isn't a chart.
fn read(f: &Item, near: &Near) -> Vec<Side> {
    let Some(v) = json(f) else { return vec![] };
    if v["scrollSpeed"].is_object() && v["notes"].is_object() {
        return base_game(&v, f, near);
    }
    let of_codename = f.path.contains("/charts/") || v["strumLines"].is_array();
    let one = if of_codename {
        codename(&v, f, near)
    } else {
        older(&v, f, near)
    };
    one.into_iter().collect()
}

/// The chart, written the way osu! does.
fn written(s: &Side, audio: &str) -> String {
    let one = |x: &str| x.replace(['\r', '\n'], " ");
    let mut o = format!(
        "osu file format v14\n\n[General]\nAudioFilename: {audio}\nPreviewTime: {}\nMode: 3\n\n[Metadata]\n\
         Title:{}\nArtist:{}\nVersion:{}\n\n[Difficulty]\nCircleSize:{}\n\n[TimingPoints]\n",
        s.preview.round(),
        one(&s.title),
        one(&s.artist),
        one(&s.level),
        s.keys
    );
    let mut l: Vec<(f64, f64)> = s.tempo.iter().copied().filter(|t| t.1 > 0.).collect();
    l.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (t, bpm) in l {
        let _ = writeln!(o, "{t},{},4,0,0,0,1,0", 60000. / bpm);
    }
    o += "\n[HitObjects]\n";
    for (t, c, e) in &s.notes {
        let x = (*c as f64 + 0.5) * 512. / s.keys as f64;
        let t = t.max(0.);
        let _ = if *e > 0. {
            writeln!(o, "{x},192,{t},128,0,{}:0:0:0:0:", e.round())
        } else {
            writeln!(o, "{x},192,{t},1,0,0:0:0:0:")
        };
    }
    o
}

/// The name of the mod a file is from.
pub(crate) fn mod_of(p: &str) -> String {
    let l: Vec<&str> = dir_of(p).split('/').filter(|x| !x.is_empty()).collect();
    let inside = |x: &str| {
        matches!(
            x.to_lowercase().as_str(),
            "data" | "songs" | "assets" | "shared" | "preload" | "images" | "base_game" | "week_assets"
        )
    };
    let mods = l
        .iter()
        .rposition(|x| matches!(x.to_lowercase().as_str(), "mods" | "addons"));
    if let Some(x) = mods.and_then(|i| l.get(i + 1)).filter(|x| !inside(x)) {
        return x.to_string();
    }
    let i = l
        .iter()
        .position(|x| inside(x) || matches!(x.to_lowercase().as_str(), "mods" | "addons"))
        .unwrap_or(1);
    i.checked_sub(1).and_then(|i| l.get(i)).unwrap_or(&"").to_string()
}

pub fn is_inst(p: &str) -> bool {
    let s = stem(p).to_lowercase();
    is_sound(p) && (s == "inst" || s.starts_with("inst-"))
}

/// Finds their songs in a pile of files. They come back as charts with one sound each; what is not theirs stays.
pub fn songs(list: Vec<Item>, arrows: &[crate::arrows::Found], say: &mut dyn FnMut(String)) -> Vec<Item> {
    let maybe = |p: &str| {
        let s = stem(p).to_lowercase();
        ext(p) == "json"
            && !matches!(s.as_str(), "_meta" | "meta" | "manifest" | "preload" | "dialogue")
            && !s.starts_with("events")
            && !s.contains("-metadata")
    };
    if !list.iter().any(|f| is_inst(&f.path)) || !list.iter().any(|f| maybe(&f.path)) {
        return list;
    }
    let files: HashMap<String, usize> = list
        .iter()
        .enumerate()
        .map(|(i, f)| (f.path.to_lowercase(), i))
        .collect();
    // every folder with a song in it, by the name of that song
    let mut homes: Vec<(String, String)> = vec![];
    for f in list.iter().filter(|f| is_inst(&f.path)) {
        let d = dir_of(&f.path);
        let name = match last_dir(&f.path) {
            // Codename has them one deeper
            "song" => last_dir(d.trim_end_matches('/')),
            x => x,
        };
        let h = (plain(name), d.to_string());
        if !homes.contains(&h) {
            homes.push(h)
        }
    }
    let near = Near {
        files: &files,
        list: &list,
    };
    let charts: Vec<&Item> = list
        .iter()
        .filter(|f| maybe(&f.path) && f.size() < 60_000_000)
        .collect();
    // "bopeebo-hard.json" is a chart, and "commands.json" next to it only looks like one
    let named = |p: &str| plain(&stem(p)).starts_with(&plain(last_dir(p)));
    let proper: HashSet<&str> = charts
        .iter()
        .filter(|f| named(&f.path))
        .map(|f| dir_of(&f.path))
        .collect();
    let charts: Vec<&Item> = charts
        .into_iter()
        .filter(|f| named(&f.path) || !proper.contains(dir_of(&f.path)))
        .collect();
    // what each sound is made of, and which file it becomes
    let mut sounds: Vec<(Vec<usize>, String)> = vec![];
    let mut made: Vec<Item> = vec![];
    let mut wings = crate::cast::Wings::new(&list);
    let mut on_stage: HashSet<String> = HashSet::new();
    for (n, f) in charts.iter().enumerate() {
        if n % 20 == 0 {
            say(format!("Reading {} of {}", n + 1, charts.len()))
        }
        for s in read(f, &near) {
            // the last one is who the girl on the speakers shoots at, not something to play
            if (s.notes.is_empty() && s.enemy.is_empty()) || plain(&s.level) == "picospeaker" {
                continue;
            }
            let common = |d: &str| {
                d.split('/')
                    .zip(f.path.split('/'))
                    .take_while(|x| x.0.eq_ignore_ascii_case(x.1))
                    .count()
            };
            let names = [plain(&s.known), plain(last_dir(&f.path))];
            let home = names.iter().find_map(|n| {
                homes
                    .iter()
                    .filter(|h| h.0 == *n)
                    .max_by_key(|h| common(&h.1))
                    .map(|h| &h.1)
            });
            let find = |l: &[String]| {
                let home = home?;
                l.iter().find_map(|n| {
                    ["ogg", "opus", "wav", "flac", "mp3"]
                        .iter()
                        .find_map(|e| files.get(&format!("{home}{n}.{e}").to_lowercase()).copied())
                })
            };
            let mut parts: Vec<usize> = find(&s.inst).into_iter().collect();
            if !parts.is_empty() {
                let mut voices: Vec<usize> = s.voices.iter().filter_map(|l| find(l)).collect();
                if voices.is_empty() {
                    voices.extend(find(&s.or))
                }
                // or they go by the names of who sings
                if voices.is_empty() && !s.or.is_empty() {
                    let theirs = |p: &str| {
                        Some(dir_of(p)) == home.map(|h| h.as_str())
                            && is_sound(p)
                            && stem(p).to_lowercase().starts_with("voices-")
                    };
                    let mut had = vec![];
                    for (i, f) in list.iter().enumerate().filter(|f| theirs(&f.1.path)) {
                        let name = stem(&f.path).to_lowercase();
                        // the same one may be there as .ogg and .mp3
                        if !had.contains(&name) {
                            had.push(name);
                            voices.push(i)
                        }
                    }
                }
                for v in voices {
                    if !parts.contains(&v) {
                        parts.push(v)
                    }
                }
            }
            let safe = |x: &str| x.replace(['/', '\\', ':'], "-").trim().to_string();
            let folder = format!("{}/{}/", safe(&mod_of(&f.path)), safe(&s.title));
            let audio = if parts.is_empty() {
                "missing.ogg".into()
            } else {
                match sounds.iter().find(|x| x.0 == parts && x.1.starts_with(&folder)) {
                    Some(x) => x.1[folder.len()..].to_string(),
                    None => {
                        let name = format!("song {}.ogg", sounds.len() + 1);
                        sounds.push((parts, format!("{folder}{name}")));
                        name
                    }
                }
            };
            let path = crate::cast::file(&folder, 2);
            if on_stage.insert(path.clone()) {
                let b = crate::arrows::nearest(arrows, &f.path);
                made.push(Item::new(path, b.unwrap_or(b"{\"name\":\"arrows\"}".to_vec())))
            }
            for side in 0..2 {
                let path = crate::cast::file(&folder, side);
                if !on_stage.contains(&path) {
                    if let Some(who) = wings.who(&s.cast[side], side == 0, &f.path) {
                        on_stage.insert(path.clone());
                        made.push(Item::mix(path, vec![who]))
                    }
                }
            }
            let mut one = |s: &Side| {
                let path = format!("{folder}{} {}.osu", safe(&s.level), made.len() + 1);
                made.push(Item::new(path, written(s, &audio).into_bytes()))
            };
            if !s.notes.is_empty() {
                one(&s)
            }
            // when both sing the same, one is enough
            if !s.enemy.is_empty() && s.enemy != s.notes {
                one(&Side {
                    level: format!("{} (enemy)", s.level),
                    keys: s.enemy_keys,
                    notes: s.enemy.clone(),
                    ..s
                })
            }
        }
    }
    if made.is_empty() {
        return list;
    }
    let list: Vec<Arc<Item>> = list.into_iter().map(Arc::new).collect();
    for (parts, path) in sounds {
        made.push(Item::mix(path, parts.iter().map(|&i| list[i].clone()).collect()))
    }
    let theirs = |f: &Item| {
        ext(&f.path) == "json"
            || crate::cast::is_part(&f.path)
            || (is_sound(&f.path) && homes.iter().any(|h| h.1 == dir_of(&f.path)))
    };
    made.extend(
        list.into_iter()
            .filter(|f| !theirs(f))
            .filter_map(|f| Arc::try_unwrap(f).ok()),
    );
    made
}
