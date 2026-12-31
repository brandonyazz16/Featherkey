//! New versions: finds them on GitHub, and puts one in place of the game when you say so. Windows does the downloading.
use serde_json::Value;
use std::{
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
};

const HOST: &str = "api.github.com";
// not "releases/latest": GitHub decides by itself which one that is, and it isn't always the highest version
const RELEASES: &str = "/repos/brandonyazz16/Featherkey/releases?per_page=30";

/// A version that is newer than this one.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub version: String,
    /// A security fix is the only thing you can't say no to.
    pub must: bool,
    url: String,
    /// What the file has to add up to, or it isn't used.
    pub sum: String,
    /// The add-on of that version: where it is, and what it has to add up to.
    pub addon: Option<(String, String)>,
}

/// Asks GitHub for the latest version. None if it is this one, an error if GitHub can't be asked.
pub fn check() -> Result<Option<Found>, String> {
    // for tests: GitHub's answer in a file
    let answer = match std::env::var_os("FEATHERKEY_UPDATE") {
        Some(file) => fs::read(file).map_err(|e| e.to_string())?,
        None => get(HOST, RELEASES)?,
    };
    if !serde_json::from_slice::<Value>(&answer).map_or(false, |v| v.is_array()) {
        return Err("GitHub's answer made no sense. Try again later.".into());
    }
    Ok(read(&answer, env!("CARGO_PKG_VERSION")))
}

/// The latest version, if it is newer than the one given.
pub fn latest_for(own: &str) -> Option<Found> {
    read(&get(HOST, RELEASES).ok()?, own)
}

/// The highest version in a list of releases, if it is newer than the one given.
pub fn read(answer: &[u8], own: &str) -> Option<Found> {
    let all: Value = serde_json::from_slice(answer).ok()?;
    let own = numbers(own)?;
    let mut new: Vec<(Vec<u32>, Found)> = all
        .as_array()?
        .iter()
        .filter(|x| x["draft"] != true && x["prerelease"] != true)
        .filter_map(one)
        .filter(|x| x.0 > own)
        .collect();
    new.sort_by(|a, b| a.0.cmp(&b.0));
    // a security fix you skipped still counts
    let must = new.iter().any(|x| x.1.must);
    let (_, found) = new.pop()?;
    Some(Found { must, ..found })
}

/// One release, if it has a zip that can be checked.
fn one(v: &Value) -> Option<(Vec<u32>, Found)> {
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_string();
    let find = |end: &str| {
        let file = v["assets"]
            .as_array()?
            .iter()
            .find(|x| x["name"].as_str().map_or(false, |n| n.ends_with(end)))?;
        let sum = file["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase();
        Some((file["browser_download_url"].as_str()?.to_string(), sum))
    };
    let (url, sum) = find(".zip")?;
    let found = Found {
        must: v["name"].as_str().unwrap_or("").to_lowercase().contains("[security]"),
        addon: find(crate::addon::NAME),
        url,
        sum,
        version,
    };
    Some((numbers(&found.version)?, found))
}

fn numbers(version: &str) -> Option<Vec<u32>> {
    version.split('.').map(|x| x.parse().ok()).collect()
}

/// Downloads the newest version and puts it where this one is. Gives back what to start.
pub fn install(found: &Found) -> Result<PathBuf, String> {
    // an even newer one may have come out since the question
    let newest = check().ok().flatten();
    let found = newest.as_ref().unwrap_or(found);
    let file = download(found)?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    // both have to be there before anything changes, since they belong together
    let addon = match &found.addon {
        Some(a) if crate::addon::is_there() => Some(checked(a)?),
        _ => None,
    };
    swap(&file, &found.sum, &exe)?;
    if let Some(b) = addon {
        put_addon(&b)?
    }
    Ok(exe)
}

/// Gets the add-on that belongs to this version. One from an earlier version will do if this one came without.
pub fn get_addon() -> Result<(), String> {
    let own = env!("CARGO_PKG_VERSION");
    let a = addon_for(&get(HOST, RELEASES)?, own).ok_or("There is no FNF add-on for this version yet.")?;
    put_addon(&checked(&a)?)
}

pub fn addon_for(answer: &[u8], own: &str) -> Option<(String, String)> {
    let all: Value = serde_json::from_slice(answer).ok()?;
    let own = numbers(own)?;
    let l = all.as_array()?.iter().filter(|x| x["draft"] != true).filter_map(one);
    l.filter(|x| x.0 <= own && x.1.addon.is_some())
        .max_by(|a, b| a.0.cmp(&b.0))?
        .1
        .addon
}

fn checked((url, sum): &(String, String)) -> Result<Vec<u8>, String> {
    let b = from(url)?;
    if sha256(&b) != *sum {
        return Err("The download was damaged. Try again.".into());
    }
    Ok(b)
}

fn put_addon(b: &[u8]) -> Result<(), String> {
    let to = crate::addon::place().ok_or("Can't find the Featherkey folder.")?;
    let fresh = to.with_extension("new");
    let e = |e| format!("Can't write to the Featherkey folder: {e}");
    fs::write(&fresh, b).map_err(e)?;
    fs::rename(&fresh, &to).map_err(e)
}

pub fn download(found: &Found) -> Result<Vec<u8>, String> {
    from(&found.url)
}

fn from(url: &str) -> Result<Vec<u8>, String> {
    let (host, path) = url
        .strip_prefix("https://")
        .and_then(|x| x.split_once('/'))
        .ok_or("GitHub sent a strange link.")?;
    get(host, &format!("/{path}"))
}

/// Checks the download, then changes the game for the one in it. Windows lets a program that runs be renamed, but not
/// replaced, so the old one steps aside until the next start.
pub fn swap(file: &[u8], sum: &str, exe: &Path) -> Result<(), String> {
    if sha256(file) != sum {
        return Err("The download was damaged. Try again.".into());
    }
    let mut zip = zip::ZipArchive::new(Cursor::new(file)).map_err(|e| e.to_string())?;
    let name = (0..zip.len())
        .filter_map(|i| Some(zip.by_index(i).ok()?.name().to_string()))
        .find(|n| n.to_lowercase().ends_with("featherkey.exe"))
        .ok_or("There is no Featherkey.exe in the download.")?;
    let mut new = vec![];
    zip.by_name(&name)
        .map_err(|e| e.to_string())?
        .read_to_end(&mut new)
        .map_err(|e| e.to_string())?;
    let (fresh, old) = (exe.with_extension("new"), old_of(exe));
    let _ = fs::remove_file(&old);
    fs::write(&fresh, new).map_err(|e| format!("Can't write to the Featherkey folder: {e}"))?;
    fs::rename(exe, &old).map_err(|e| e.to_string())?;
    if let Err(e) = fs::rename(&fresh, exe) {
        let _ = fs::rename(&old, exe);
        return Err(e.to_string());
    }
    Ok(())
}

fn old_of(exe: &Path) -> PathBuf {
    exe.with_extension("old")
}

/// Throws away the version from before an update, once it has closed.
pub fn clean() {
    let Ok(exe) = std::env::current_exe() else { return };
    let old = old_of(&exe);
    if !old.exists() {
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..20 {
            if fs::remove_file(&old).is_ok() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(500))
        }
    });
}

pub fn sha256(data: &[u8]) -> String {
    // the constants are the fractions of the roots of the first primes
    let primes: Vec<u32> = (2u32..312).filter(|n| (2..*n).all(|d| n % d != 0)).collect();
    let part = |x: f64| (x.fract() * 4294967296.) as u32;
    let mut state: Vec<u32> = primes[..8].iter().map(|p| part((*p as f64).sqrt())).collect();
    let k: Vec<u32> = primes[..64].iter().map(|p| cube(*p)).collect();
    let mut all = data.to_vec();
    all.push(0x80);
    while all.len() % 64 != 56 {
        all.push(0)
    }
    all.extend((data.len() as u64 * 8).to_be_bytes());
    for block in all.chunks_exact(64) {
        let mut w: Vec<u32> = block
            .chunks_exact(4)
            .map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        for i in 16..64 {
            let a = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ w[i - 15] >> 3;
            let b = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ w[i - 2] >> 10;
            w.push(w[i - 16].wrapping_add(a).wrapping_add(w[i - 7]).wrapping_add(b))
        }
        let mut s = state.clone();
        for i in 0..64 {
            let a = s[4].rotate_right(6) ^ s[4].rotate_right(11) ^ s[4].rotate_right(25);
            let pick = s[4] & s[5] ^ !s[4] & s[6];
            let one = s[7]
                .wrapping_add(a)
                .wrapping_add(pick)
                .wrapping_add(k[i])
                .wrapping_add(w[i]);
            let b = s[0].rotate_right(2) ^ s[0].rotate_right(13) ^ s[0].rotate_right(22);
            let most = s[0] & s[1] ^ s[0] & s[2] ^ s[1] & s[2];
            let two = b.wrapping_add(most);
            s.rotate_right(1);
            s[4] = s[4].wrapping_add(one);
            s[0] = one.wrapping_add(two)
        }
        for (a, b) in state.iter_mut().zip(s) {
            *a = a.wrapping_add(b)
        }
    }
    state.iter().map(|x| format!("{x:08x}")).collect()
}

/// The first 32 bits after the point of a cube root, exactly.
fn cube(n: u32) -> u32 {
    let (mut low, mut high) = (0u128, 1u128 << 36);
    while high - low > 1 {
        let middle = (low + high) / 2;
        if middle * middle * middle <= (n as u128) << 96 {
            low = middle
        } else {
            high = middle
        }
    }
    low as u32
}

#[cfg(not(windows))]
fn get(_: &str, _: &str) -> Result<Vec<u8>, String> {
    Err("Updates only work on Windows.".into())
}

/// Downloads something over https. Follows links to other places.
#[cfg(windows)]
fn get(host: &str, path: &str) -> Result<Vec<u8>, String> {
    use std::{ffi::c_void, ptr::null};
    use windows_sys::Win32::Networking::WinHttp::*;

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let failed = || "Could not download it. Check your internet.".to_string();
    let open = |h: *mut c_void| if h.is_null() { Err(failed()) } else { Ok(Handle(h)) };
    let sure = |ok: i32| if ok == 0 { Err(failed()) } else { Ok(()) };
    unsafe {
        let agent = wide(concat!("Featherkey/", env!("CARGO_PKG_VERSION")));
        let all = open(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        WinHttpSetTimeouts(all.0, 10000, 10000, 20000, 20000);
        let to = open(WinHttpConnect(all.0, wide(host).as_ptr(), 443, 0))?;
        let ask = open(WinHttpOpenRequest(
            to.0,
            wide("GET").as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        sure(WinHttpSendRequest(ask.0, null(), 0, null(), 0, 0, 0))?;
        sure(WinHttpReceiveResponse(ask.0, std::ptr::null_mut()))?;
        let (mut status, mut size) = (0u32, 4u32);
        sure(WinHttpQueryHeaders(
            ask.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            &mut status as *mut u32 as *mut c_void,
            &mut size,
            std::ptr::null_mut(),
        ))?;
        if status != 200 {
            return Err(format!("GitHub said no ({status}). Try again later."));
        }
        let mut data = vec![];
        let mut part = vec![0u8; 65536];
        loop {
            let mut got = 0;
            sure(WinHttpReadData(
                ask.0,
                part.as_mut_ptr() as *mut c_void,
                part.len() as u32,
                &mut got,
            ))?;
            if got == 0 {
                return Ok(data);
            }
            data.extend(&part[..got as usize]);
            if data.len() > 200_000_000 {
                return Err(failed());
            }
        }
    }
}
