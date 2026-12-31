//! Reads Friday Night Funkin' mods for Featherkey, which starts this by itself. How the two talk is in the game's
//! `addon.rs`.
#![windows_subsystem = "windows"]
mod arrows;
mod cast;
mod songs;

use featherkey::{
    addon::FORMAT,
    import::{ext, is_inst, is_pack, is_sound, stem, unpack, walk, Item},
};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn main() {
    let Some(dir) = std::env::args_os().nth(1).map(PathBuf::from) else {
        #[cfg(windows)]
        rfd::MessageDialog::new()
            .set_title("Featherkey FNF add-on")
            .set_description("Put this next to Featherkey.exe, then drop a mod into the game.")
            .show();
        return;
    };
    if let Err(e) = work(&dir) {
        eprintln!("{e}");
        std::process::exit(1)
    }
}

fn say(s: String) {
    let _ = writeln!(std::io::stdout(), "{s}");
}

/// What is worth unpacking. Those mods are mostly pictures and videos.
fn worth(names: &[String]) -> Vec<bool> {
    let all: HashSet<String> = names.iter().map(|n| n.to_lowercase()).collect();
    let part = |p: &str| cast::is_part(p) || arrows::is_part(p);
    names
        .iter()
        .map(|p| match ext(p).as_str() {
            "json" | "fnfc" => true,
            "png" => part(p) && all.contains(&format!("{}xml", &p[..p.len() - 3]).to_lowercase()),
            "xml" => part(p),
            _ => is_sound(p) && (is_inst(p) || stem(p).to_lowercase().starts_with("voices")),
        })
        .collect()
}

/// Everything in a .zip, also what is in the songs in it.
fn open(p: &Path, at: &str) -> Result<Vec<Item>, String> {
    let name = stem(&p.to_string_lossy().replace('\\', "/"));
    let mut o = vec![];
    for mut x in unpack(fs::read(p).map_err(|e| e.to_string())?, worth)? {
        if ext(&x.path) == "fnfc" {
            let song = stem(&x.path);
            for mut y in unpack(x.bytes().map_err(|e| e.to_string())?, worth).unwrap_or_default() {
                y.path = format!("{at}{name}/{song}/{}", y.path);
                o.push(y)
            }
        } else {
            x.path = format!("{at}{name}/{}", x.path);
            o.push(x)
        }
    }
    Ok(o)
}

/// Writes files down for the game, and lists them. Whatever is a file already isn't copied.
struct Out<'a> {
    dir: &'a Path,
    n: usize,
}

impl Out<'_> {
    fn put(&mut self, l: Vec<Item>) -> Result<Value, String> {
        let mut o = vec![];
        for f in l {
            let at = match f.file() {
                Some(p) => p.to_string_lossy().to_string(),
                None => {
                    self.n += 1;
                    // one that can't be read is left empty, and the game says which song has no sound
                    let b = f.bytes().unwrap_or_default();
                    fs::write(self.dir.join(self.n.to_string()), b).map_err(|e| e.to_string())?;
                    self.n.to_string()
                }
            };
            o.push(json!([f.path, at]))
        }
        Ok(o.into())
    }
}

fn work(dir: &Path) -> Result<(), String> {
    let ask = fs::read(dir.join("ask.json")).map_err(|e| e.to_string())?;
    let ask: Vec<(PathBuf, String)> = serde_json::from_slice::<Value>(&ask)
        .map_err(|e| e.to_string())?
        .as_array()
        .ok_or("nothing to do")?
        .iter()
        .map(|x| (x[0].as_str().unwrap_or("").into(), x[1].as_str().unwrap_or("").into()))
        .collect();
    let (mut piles, mut loose, mut bad) = (vec![], vec![], vec![]);
    for (p, at) in ask {
        let name = p.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string());
        if p.is_dir() || !is_pack(&name) {
            // the game asks for every .zip by itself
            let mut l = vec![];
            walk(&p, "", &mut l);
            loose.extend(l.into_iter().filter(|f| !is_pack(&f.path)))
        } else {
            say(format!("Unpacking {name}"));
            match open(&p, &at) {
                Ok(l) => piles.push(l),
                Err(e) => bad.push(format!("{name}: {e}")),
            }
        }
    }
    piles.push(loose);
    let mut out = Out { dir, n: 0 };
    let (mut all, mut skins) = (vec![], vec![]);
    for l in piles {
        let arrows = arrows::find(&l);
        for (name, files) in arrows::skins(&arrows) {
            skins.push(json!({ "name": name, "files": out.put(files)? }))
        }
        if let Value::Array(l) = out.put(songs::songs(l, &arrows, &mut say))? {
            all.extend(l)
        }
    }
    let list = json!({ "format": FORMAT, "songs": all, "skins": skins, "bad": bad });
    fs::write(dir.join("list.json"), list.to_string()).map_err(|e| e.to_string())
}
