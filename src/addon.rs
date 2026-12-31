//! The add-on for Friday Night Funkin' mods, a program of its own next to the game, see the folder `fnf`. It reads a mod
//! and gives back songs and skins the game knows, so none of that has to be in here.
//!
//! They talk through a folder. The game puts `ask.json` in it: the files and folders to read. The add-on says how far it
//! is, a line at a time, and leaves `list.json`: which files belong to which songs and skins, and where they are.
use crate::import::{ext, is_inst, is_song, Item};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Command, Stdio},
};

/// Goes up when `list.json` changes, so an add-on that is too old says so.
pub const FORMAT: u64 = 1;

pub const NAME: &str = if cfg!(windows) {
    "Featherkey-FNF.exe"
} else {
    "Featherkey-FNF"
};

/// Where it belongs.
pub fn place() -> Option<PathBuf> {
    match std::env::var_os("FEATHERKEY_FNF") {
        Some(p) => Some(p.into()),
        None => Some(std::env::current_exe().ok()?.with_file_name(NAME)),
    }
}

pub fn is_there() -> bool {
    place().map_or(false, |p| p.is_file())
}

/// Takes it away again. Songs that came through it are the game's own by now.
pub fn remove() -> std::io::Result<()> {
    place().map_or(Ok(()), fs::remove_file)
}

/// Whether these files are one of those mods.
pub fn is_mod(names: &[String]) -> bool {
    if names.iter().any(|n| ext(n) == "fnfc") {
        return true;
    }
    if names.iter().any(|n| is_inst(n)) && names.iter().any(|n| ext(n) == "json") {
        // a pack of beatmaps can have one in it as well
        return !names.iter().any(|n| matches!(ext(n).as_str(), "osz" | "qp"));
    }
    // only pictures: every sheet has a list with the same name next to it
    let lists: HashSet<String> = names
        .iter()
        .filter(|n| ext(n) == "xml")
        .map(|n| n.to_lowercase())
        .collect();
    !lists.is_empty()
        && !names
            .iter()
            .any(|n| is_song(n) || n.to_lowercase().ends_with("skin.ini"))
        && names
            .iter()
            .any(|n| ext(n) == "png" && lists.contains(&format!("{}xml", &n[..n.len() - 3]).to_lowercase()))
}

/// What came out of a mod. Its files are gone when this is.
pub struct Got {
    pub songs: Vec<Item>,
    pub skins: Vec<(String, Vec<Item>)>,
    pub bad: Vec<String>,
    dir: PathBuf,
}

impl Drop for Got {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Reads mods: where each is, and the folder it was in.
pub fn read(mods: &[(PathBuf, String)], say: &mut dyn FnMut(String)) -> Result<Got, String> {
    let exe = place()
        .filter(|p| p.is_file())
        .ok_or("FNF mods need the FNF add-on. Get it in Settings, Customize.")?;
    let failed = |e: std::io::Error| format!("The FNF add-on did not work: {e}");
    let mut got = Got {
        songs: vec![],
        skins: vec![],
        bad: vec![],
        dir: std::env::temp_dir().join(format!("featherkey-fnf-{}", std::process::id())),
    };
    let dir = got.dir.clone();
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).map_err(failed)?;
    let ask: Vec<Value> = mods
        .iter()
        .map(|(p, at)| json!([std::path::absolute(p).unwrap_or(p.clone()).to_string_lossy(), at]))
        .collect();
    fs::write(dir.join("ask.json"), Value::from(ask).to_string()).map_err(failed)?;
    let mut c = Command::new(&exe);
    c.arg(&dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    let mut run = c.spawn().map_err(failed)?;
    if let Some(o) = run.stdout.take() {
        BufReader::new(o).lines().map_while(Result::ok).for_each(&mut *say)
    }
    let _ = run.wait();
    let list: Value = fs::read(dir.join("list.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or("The FNF add-on could not read that mod.")?;
    if list["format"] != FORMAT {
        // so you can get another one
        let _ = fs::remove_file(exe);
        return Err("The FNF add-on is from another version. Get it again in Settings, Customize.".into());
    }
    let word = |v: &Value| v.as_str().unwrap_or("").to_string();
    // files that were fine as they are stay where they were
    let items = |v: &Value| -> Vec<Item> {
        let l = v.as_array().map_or(&[][..], |l| l);
        l.iter().map(|x| Item::at(word(&x[0]), dir.join(word(&x[1])))).collect()
    };
    got.songs = items(&list["songs"]);
    for s in list["skins"].as_array().map_or(&[][..], |l| l) {
        got.skins.push((word(&s["name"]), items(&s["files"])))
    }
    got.bad = list["bad"].as_array().map_or(vec![], |l| l.iter().map(word).collect());
    Ok(got)
}
