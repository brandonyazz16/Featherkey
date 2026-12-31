//! Finding a new version and putting it in place of the old one.
use featherkey::update;
use std::io::Write;

#[test]
fn updates() {
    assert_eq!(
        update::sha256(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        update::sha256(&[b'a'; 1000]),
        "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
    );
    let answer = |tag: &str, name: &str| {
        format!(
            r#"{{"tag_name":"{tag}","name":"{name}","assets":[{{"name":"a.txt"}},{{"name":"Featherkey-9.zip",
            "browser_download_url":"https://github.com/a/b.zip","digest":"sha256:AB"}}]}}"#
        )
    };
    let list = |l: &[(&str, &str)]| {
        let all: Vec<String> = l.iter().map(|x| answer(x.0, x.1)).collect();
        format!("[{}]", all.join(","))
    };
    let read = |l: &[(&str, &str)], own: &str| update::read(list(l).as_bytes(), own);
    assert!(read(&[("v1.0.9", ""), ("v1.0.10", "")], "1.0.10").is_none());
    assert!(read(&[("nonsense", "")], "1.0.10").is_none() && update::read(b"<html>", "1.0.10").is_none());
    // the highest one, in whatever order they come
    let mixed = [("v1.0.9", ""), ("v1.0.12", "Featherkey v1.0.12"), ("v1.0.10", "")];
    let new = read(&mixed, "1.0.8").unwrap();
    assert!(new.version == "1.0.12" && !new.must);
    // from far behind, straight to the last one
    let all: Vec<String> = (1..=20).map(|n| format!("v1.0.{n}")).collect();
    let all: Vec<(&str, &str)> = all.iter().map(|t| (t.as_str(), "")).collect();
    assert_eq!(read(&all, "1.0.14").unwrap().version, "1.0.20");
    let skipped = [("v1.1.0", ""), ("v1.0.99", "Fix [Security]")];
    assert!(read(&skipped, "1.0.9").unwrap().must && !read(&skipped, "1.0.99").unwrap().must);

    // the add-on of this version, or the last one before it
    let with = |tag: &str| {
        let file = format!(
            r#"{{"name":"{}","browser_download_url":"https://github.com/{tag}","digest":"sha256:CD"}},{{"name":"a.txt"}}"#,
            featherkey::addon::NAME
        );
        answer(tag, "").replace(r#"{"name":"a.txt"}"#, &file)
    };
    let all = format!("[{},{},{}]", with("v1.0.8"), answer("v1.0.9", ""), with("v1.0.10"));
    let of = |own: &str| update::addon_for(all.as_bytes(), own).map(|x| x.0);
    assert_eq!(of("1.0.9").as_deref(), Some("https://github.com/v1.0.8"));
    assert_eq!(of("1.0.10").as_deref(), Some("https://github.com/v1.0.10"));
    assert!(of("1.0.7").is_none());

    let dir = std::env::temp_dir().join("fk-update");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("Featherkey.exe");
    std::fs::write(&exe, "old").unwrap();
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let o = zip::write::SimpleFileOptions::default();
    z.start_file("Featherkey/Featherkey.exe", o).unwrap();
    z.write_all(b"new").unwrap();
    let zip = z.finish().unwrap().into_inner();
    assert!(update::swap(&zip, "wrong", &exe).is_err());
    assert_eq!(std::fs::read(&exe).unwrap(), b"old");
    update::swap(&zip, &update::sha256(&zip), &exe).unwrap();
    assert_eq!(std::fs::read(&exe).unwrap(), b"new");
    assert_eq!(std::fs::read(dir.join("Featherkey.old")).unwrap(), b"old");
}

/// The real thing, on Windows, where the game runs.
#[cfg(windows)]
#[test]
fn reaches_github() {
    let found = update::latest_for("0.0.1").expect("no answer from GitHub");
    println!("{found:?}");
    assert!(found.version.starts_with("1."));
    let file = update::download(&found).unwrap();
    assert_eq!(update::sha256(&file), found.sum)
}
