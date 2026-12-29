//! Finds osu!, Quaver and Etterna on this computer and puts skins into them.
use crate::{export::file_safe, forge::To};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// What the game is called.
pub fn name(game: To) -> &'static str {
    match game {
        To::Osu => "osu!",
        To::Quaver => "Quaver",
        To::Etterna => "Etterna",
        To::AsItWas => "Featherkey",
    }
}

/// Is this the folder the game is installed in?
pub fn is_home(game: To, dir: &Path) -> bool {
    let has = |name: &str| dir.join(name).exists();
    match game {
        To::Osu => has("osu!.exe"),
        To::Quaver => has("Quaver.exe") || has("quaver.cfg"),
        To::Etterna => has("NoteSkins") && has("Assets"),
        To::AsItWas => false,
    }
}

/// Looks in the places the game's installer uses.
pub fn find(game: To) -> Option<PathBuf> {
    // for tests: a folder with the three games in it
    if let Some(all) = std::env::var_os("FEATHERKEY_GAMES") {
        let dir = PathBuf::from(all).join(name(game));
        return is_home(game, &dir).then_some(dir);
    }
    let mut places: Vec<PathBuf> = vec![];
    let drives: Vec<PathBuf> = ('C'..='Z').map(|c| PathBuf::from(format!("{c}:\\"))).collect();
    let drives: Vec<&PathBuf> = drives.iter().filter(|d| d.exists()).collect();
    let mut on_drives = |list: &[&str]| {
        for drive in &drives {
            places.extend(list.iter().map(|p| drive.join(p)))
        }
    };
    match game {
        To::Osu => {
            on_drives(&[
                "osu!",
                "Games\\osu!",
                "Program Files\\osu!",
                "Program Files (x86)\\osu!",
            ]);
            if let Some(local) = std::env::var_os("LOCALAPPDATA") {
                places.insert(0, PathBuf::from(local).join("osu!"))
            }
        }
        To::Etterna => on_drives(&[
            "Games\\Etterna",
            "Etterna",
            "Program Files\\Etterna",
            "Program Files (x86)\\Etterna",
        ]),
        To::Quaver => {
            on_drives(&[
                "Program Files (x86)\\Steam",
                "Program Files\\Steam",
                "Steam",
                "SteamLibrary",
                "Games\\Steam",
                "Games\\SteamLibrary",
                "Program Files (x86)\\SteamLibrary",
            ]);
            let mut libraries = vec![];
            for steam in &places {
                // Steam writes down where its other libraries are
                let list = fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")).unwrap_or_default();
                libraries.extend(steam_libraries(&list))
            }
            places.extend(libraries);
            for place in &mut places {
                *place = place.join("steamapps").join("common").join("Quaver")
            }
        }
        To::AsItWas => {}
    }
    places.into_iter().find(|dir| is_home(game, dir))
}

/// The folders in Steam's list: lines like `"path"  "D:\\SteamLibrary"`.
fn steam_libraries(list: &str) -> Vec<PathBuf> {
    list.lines()
        .filter_map(|line| line.trim().strip_prefix("\"path\""))
        .map(|rest| PathBuf::from(rest.trim().trim_matches('"').replace("\\\\", "\\")))
        .collect()
}

/// The folder a skin gets in a game.
pub fn place(game: To, home: &Path, skin: &str) -> PathBuf {
    let name = file_safe(skin);
    match game {
        To::Etterna => home
            .join("NoteSkins")
            .join("dance")
            .join(crate::to_etterna::folder(skin)),
        // Quaver can keep its skins somewhere else
        To::Quaver => quaver_skins(home).join(name),
        _ => home.join("Skins").join(name),
    }
}

fn quaver_skins(home: &Path) -> PathBuf {
    let settings = fs::read_to_string(home.join("quaver.cfg")).unwrap_or_default();
    settings
        .lines()
        .filter_map(|line| line.split_once('='))
        .find(|(key, _)| key.trim() == "SkinDirectory")
        .map(|(_, dir)| PathBuf::from(dir.trim()))
        .filter(|dir| dir.is_dir())
        .unwrap_or(home.join("Skins"))
}

/// Puts a skin into a game, in place of the one with its name.
pub fn put(game: To, home: &Path, skin: &str, files: &[(String, Vec<u8>)]) -> Result<PathBuf, String> {
    let dir = place(game, home, skin);
    let say = |e: std::io::Error| e.to_string();
    // everything goes into a folder beside it first, so a full disk doesn't leave half a skin
    let new = dir.with_file_name(format!("{}.new", dir.file_name().unwrap_or_default().to_string_lossy()));
    let _ = fs::remove_dir_all(&new);
    fs::create_dir_all(&new).map_err(say)?;
    if game == To::Etterna {
        // the copy for 7 keys has nothing else in it either
        let _ = fs::remove_dir_all(home.join("NoteSkins").join("kb7").join(crate::to_etterna::folder(skin)));
    }
    let inside = format!("NoteSkins/dance/{}/", crate::to_etterna::folder(skin));
    for (path, bytes) in files {
        let to = match game {
            To::Etterna => match path.strip_prefix(&inside) {
                Some(rest) => new.join(rest),
                None => home.join(path),
            },
            _ => new.join(path),
        };
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent).map_err(say)?
        }
        fs::write(&to, bytes).map_err(say)?
    }
    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|e| {
            let _ = fs::remove_dir_all(&new);
            format!("The old skin is still in use. {e}")
        })?
    }
    fs::rename(&new, &dir).map_err(say)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_steams_list() {
        let list = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"label\"\t\t\"\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\Games\"\n\t}\n}";
        let found = steam_libraries(list);
        assert_eq!(
            found,
            [
                PathBuf::from("C:\\Program Files (x86)\\Steam"),
                PathBuf::from("D:\\Games")
            ]
        )
    }
}
