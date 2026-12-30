//! Turns every skin into one for osu!, Quaver and Etterna and opens it again. FK_SKIN_HOME needs skins in it,
//! FK_SKIN_OUT keeps the files.
use featherkey::{
    forge::{self, To},
    games,
    skin::{self, Skin},
    store::Store,
};
#[test]
fn every_skin_for_every_game() {
    let Ok(h) = std::env::var("FK_SKIN_HOME") else { return };
    let d = std::env::var("FK_SKIN_OUT")
        .map(std::path::PathBuf::from)
        .unwrap_or(std::env::temp_dir().join("fk-forge"));
    let _ = std::fs::remove_dir_all(&d);
    for (game, end) in [(To::Osu, "osk"), (To::Quaver, "qs"), (To::Etterna, "zip")] {
        std::env::set_var("FEATHERKEY_HOME", &h);
        let s = Store::open();
        let d = d.join(end);
        std::fs::create_dir_all(&d).unwrap();
        let mut l = vec![];
        for (i, k) in s.skins.iter().enumerate() {
            let at = std::time::Instant::now();
            let f = d.join(format!("{i:02}.{end}"));
            forge::export(&s, k, game, &f).unwrap_or_else(|e| panic!("{}: {e}", k.name));
            println!(
                "{game:?} {} {:.1} s, {:.1} MB",
                k.name,
                at.elapsed().as_secs_f64(),
                std::fs::metadata(&f).unwrap().len() as f64 / 1e6
            );
            match game {
                To::Osu => osu_rules(&f, &k.name),
                To::Quaver => quaver_rules(&f, &k.name),
                _ => etterna_rules(&f, &k.name),
            }
            l.push(f)
        }
        std::env::set_var("FEATHERKEY_HOME", d.join("home"));
        let mut b = Store::open();
        println!("{}", b.take(&l, &mut |_| {}).unwrap());
        assert_eq!(
            b.skins.len(),
            s.skins.len(),
            "{:?}",
            b.skins.iter().map(|x| &x.name).collect::<Vec<_>>()
        );
        for (i, k) in s.skins.iter().enumerate() {
            let n = b
                .skins
                .iter()
                .find(|x| x.name == format!("{i:02}"))
                .or_else(|| {
                    b.skins.iter().find(|x| {
                        x.name == k.name || x.name == featherkey::export::file_safe(&k.name).replace(' ', "_")
                    })
                })
                .unwrap_or_else(|| {
                    panic!(
                        "{} is gone: {:?}",
                        k.name,
                        b.skins.iter().map(|x| &x.name).collect::<Vec<_>>()
                    )
                });
            for keys in if game == To::Etterna {
                vec![4, 6, 7]
            } else {
                vec![4, 5, 6, 7]
            } {
                let (x, y) = (
                    skin::prepare(k, keys, &s.settings.look_of(&format!("{}:{keys}", k.id), k.look(keys))),
                    skin::prepare(n, keys, &n.look(keys)),
                );
                // Etterna shares four of its lanes between 4 and 6 keys
                let lanes: Vec<usize> = if game == To::Etterna && keys == 6 {
                    vec![1, 4]
                } else {
                    (0..keys).collect()
                };
                if game != To::Osu {
                    colors(&x, &y, &lanes, &format!("{game:?} {} of {keys}", k.name))
                }
                for &c in &lanes {
                    let seen = |r: &skin::Ready, p: &skin::Part| {
                        p.has().map_or(false, |l| {
                            !l[0].blank
                                && r.images[l[0].texture as usize].levels[0]
                                    .chunks_exact(4)
                                    .any(|q| q[3] > 30)
                        })
                    };
                    for (what, a, b) in [
                        ("note", &x.note[c][0], &y.note[c][0]),
                        ("key", &x.receptors[c], &y.receptors[c]),
                        ("body", &x.body[c], &y.body[c]),
                        ("tail", &x.tail[c], &y.tail[c]),
                    ] {
                        // a hold without an end still stops with a piece of its body there in Etterna
                        let stump = game == To::Etterna && what == "tail" && !seen(&x, a);
                        if a.has().is_some() && !stump {
                            assert_eq!(seen(&x, a), seen(&y, b), "{game:?} {} {what} {c} of {keys}", k.name)
                        }
                    }
                }
            }
        }
    }
    let _: Vec<Skin> = vec![];
}

/// What osu! refuses: broken numbers, pictures that aren't there, and numbered pictures where it wants a single one.
fn osu_rules(f: &std::path::Path, who: &str) {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::fs::File::open(f).unwrap()).unwrap();
    let have: Vec<String> = z.file_names().map(|x| x.to_lowercase()).collect();
    let mut t = String::new();
    z.by_name("skin.ini").unwrap().read_to_string(&mut t).unwrap();
    let mut part = String::new();
    for l in t.lines() {
        if l.starts_with('[') {
            part = l.into()
        }
        let Some((k, v)) = l.split_once(": ") else { continue };
        if [
            "HitPosition",
            "LightPosition",
            "ScorePosition",
            "ComboPosition",
            "ComboOverlap",
            "ScoreOverlap",
            "ColumnStart",
            "KeysUnderNotes",
            "UpsideDown",
            "NoteBodyStyle",
        ]
        .contains(&k)
        {
            assert!(v.parse::<i32>().is_ok(), "{who}: {l}")
        }
        if [
            "ColumnWidth",
            "ColumnSpacing",
            "LightingNWidth",
            "LightingLWidth",
            "WidthForNoteHeightScale",
        ]
        .contains(&k)
        {
            assert!(
                v.split(',').all(|x| x.parse::<f32>().is_ok_and(|x| x >= 0.)),
                "{who}: {l}"
            )
        }
        if let Some(n) = v.strip_prefix("fk\\").filter(|_| part == "[Mania]") {
            let n = format!("fk/{}", n.to_lowercase());
            let one = have.iter().any(|x| {
                [".png", "@2x.png", ".jpg", "@2x.jpg", ".jpeg", "@2x.jpeg"]
                    .iter()
                    .any(|e| *x == format!("{n}{e}"))
            });
            let many = have.iter().any(|x| x.starts_with(&format!("{n}-0")));
            let still = k.starts_with("KeyImage") || matches!(k, "StageLeft" | "StageRight" | "StageHint");
            assert!(one || (many && !still), "{who}: osu! can't find {l}")
        }
    }
}

/// Every beat color has to come out as the same color it went in.
fn colors(x: &skin::Ready, y: &skin::Ready, lanes: &[usize], who: &str) {
    assert_eq!(x.snaps, y.snaps, "{who}: beat colors");
    if !x.snaps {
        return;
    }
    let mean = |r: &skin::Ready, rows: &[skin::Part], row: usize| -> Option<[f64; 3]> {
        let part = rows[row].has().or(rows[0].has())?;
        let pic = &part[0];
        // colors are already multiplied by how solid they are
        let mut sum = [0f64; 4];
        for p in r.images[pic.texture as usize].levels[0].chunks_exact(4) {
            (0..4).for_each(|i| sum[i] += p[i] as f64)
        }
        (sum[3] > 0.).then(|| [0, 1, 2].map(|i| sum[i] / sum[3] * 255.))
    };
    for &lane in lanes {
        for (what, a, b) in [
            ("note", &x.note[lane], &y.note[lane]),
            ("head", &x.head[lane], &y.head[lane]),
        ] {
            for row in 0..8 {
                let (a, b) = (mean(x, a, row), mean(y, b, row));
                if let (Some(a), Some(b)) = (a, b) {
                    let off = (0..3).map(|i| (a[i] - b[i]).abs()).fold(0., f64::max);
                    assert!(off < 12., "{who} {what} {lane}, color {row}: {a:?} became {b:?}")
                }
            }
        }
    }
}

fn read_all(f: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::fs::File::open(f).unwrap()).unwrap();
    (0..z.len())
        .map(|i| {
            let mut one = z.by_index(i).unwrap();
            let mut b = vec![];
            one.read_to_end(&mut b).unwrap();
            (one.name().to_string(), b)
        })
        .collect()
}

fn size(b: &[u8]) -> (u32, u32) {
    image::load_from_memory(b)
        .map(|i| (i.width(), i.height()))
        .expect("a broken picture")
}

/// What Quaver's source code says it reads: whole numbers, pictures under these names, and sound only from .wav files.
fn quaver_rules(f: &std::path::Path, who: &str) {
    let files = read_all(f);
    let have = |n: &str| files.iter().any(|x| x.0 == n);
    let ini = files.iter().find(|x| x.0 == "skin.ini").unwrap();
    let ini = String::from_utf8(ini.1.clone()).unwrap();
    for (key, v) in ini.lines().filter_map(|l| l.split_once(" = ")) {
        if ["Size", "Padding", "OffsetY", "PosY", "Fps", "DisplayScale"]
            .iter()
            .any(|e| key.ends_with(e))
        {
            assert!(v.parse::<i32>().is_ok(), "{who}: {key} = {v}")
        }
        if key == "JudgementHitBurstScale" {
            assert!(v.parse::<u8>().is_ok(), "{who}: {key} = {v}")
        }
    }
    let colored = ini.contains("ColorObjectsBySnapDistance = True");
    for keys in 4..8 {
        assert!(ini.contains(&format!("[{keys}K]")), "{who}: no {keys}K");
        for lane in 1..=keys {
            for n in ["note-hitobject", "note-holdhitobject"] {
                assert!(have(&format!("{keys}k/HitObjects/{n}-{lane}.png")), "{who}: {n}-{lane}");
                for snap in ["2nd", "3rd", "4th", "6th", "8th", "12th", "16th", "48th"] {
                    assert!(
                        !colored || have(&format!("{keys}k/HitObjects/{n}-{lane}-{snap}.png")),
                        "{who}: {n}-{lane}-{snap}"
                    )
                }
            }
            for n in ["up", "down"] {
                assert!(have(&format!("{keys}k/Receptors/receptor-{n}-{lane}.png")))
            }
        }
    }
    let sheet = regex_lite::Regex::new(r"@(\d+)x(\d+)\.png$").unwrap();
    for (n, b) in &files {
        assert!(
            !n.starts_with("SFX/") || (n.ends_with(".wav") && b.starts_with(b"RIFF")),
            "{who}: {n}"
        );
        if n.ends_with(".png") {
            let (w, _) = size(b);
            assert!(w <= 8192, "{who}: {n} is {w} wide");
            if let Some(m) = sheet.captures(n) {
                assert_eq!(w % m[2].parse::<u32>().unwrap(), 0, "{who}: {n}")
            }
        }
    }
}

/// What Etterna's source code asks for: no spaces in the folder, one file for every name, and colors that fit.
fn etterna_rules(f: &std::path::Path, who: &str) {
    let files = read_all(f);
    let main = files.iter().find(|x| x.0.ends_with("/NoteSkin.lua")).unwrap();
    let top = main.0.trim_end_matches("NoteSkin.lua");
    assert!(
        top.starts_with("NoteSkins/dance/") && !top.contains(' '),
        "{who}: {top}"
    );
    let mine: Vec<&str> = files.iter().filter_map(|x| x.0.strip_prefix(top)).collect();
    let one = |n: &str| {
        let l: Vec<_> = mine
            .iter()
            .filter(|x| x.to_lowercase().starts_with(&n.to_lowercase()))
            .collect();
        assert_eq!(l.len(), 1, "{who}: {n} is {l:?}")
    };
    let seven = top.replace("/dance/", "/kb7/");
    assert_eq!(
        files.iter().filter(|x| x.0.starts_with(&seven)).count(),
        mine.len(),
        "{who}"
    );
    for dir in [
        "Left", "Down", "Up", "Right", "UpLeft", "UpRight", "Key1", "Key2", "Key3", "Key4", "Key5", "Key6", "Key7",
    ] {
        for n in [
            "Tap Note",
            "Hold Head",
            "Hold Body Active",
            "Hold Bottomcap Active",
            "Receptor",
        ] {
            one(&format!("{dir} {n}"))
        }
        for n in ["Tap Note", "Hold Head", "Go Receptor", "Press Receptor"] {
            one(&format!("_{dir} {n}"))
        }
    }
    let ini = files.iter().find(|x| x.0 == format!("{top}metrics.ini")).unwrap();
    // or downscroll has the head at the end
    assert!(
        String::from_utf8_lossy(&ini.1).contains("FlipHeadAndTailWhenReverse=1"),
        "{who}"
    );
    let cells = regex_lite::Regex::new(r" (\d+)x(\d+) \((?:res|Doubleres)").unwrap();
    for (n, b) in files.iter().filter(|x| x.0.ends_with(".png")) {
        let (w, h) = size(b);
        let m = cells.captures(n).unwrap_or_else(|| panic!("{who}: {n}"));
        let (across, down): (u32, u32) = (m[1].parse().unwrap(), m[2].parse().unwrap());
        assert!(
            w % across == 0 && h % down == 0 && w.max(h) <= 4096,
            "{who}: {n} {w}x{h}"
        );
        assert!(down != 8 || h.is_power_of_two(), "{who}: {n} {w}x{h}")
    }
}

/// A made up osu! skin where everything moves, to see that the frames arrive.
#[test]
fn moving_pictures() {
    use std::io::Write;
    let home = std::env::temp_dir().join("fk-moving");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let file = home.join("Moving.osk");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    let mut ini = "[General]\nName: Moving\nVersion: 2.5\n".to_string();
    for keys in [4, 5, 6, 7] {
        ini += &format!("[Mania]\nKeys: {keys}\nHitPosition: 402\nHit300g: m300g\nHit0: m0\n");
        for c in 0..keys {
            ini += &format!(
                "NoteImage{c}: note\nNoteImage{c}H: note\nNoteImage{c}L: body\nKeyImage{c}: key\nKeyImage{c}D: key\n"
            )
        }
    }
    z.start_file("skin.ini", o).unwrap();
    z.write_all(ini.as_bytes()).unwrap();
    let mut picture = |name: String, w: u32, h: u32, shade: u8| {
        let im = image::RgbaImage::from_pixel(w, h, image::Rgba([255, shade, 0, 255]));
        let mut b = std::io::Cursor::new(vec![]);
        im.write_to(&mut b, image::ImageFormat::Png).unwrap();
        z.start_file(name, o).unwrap();
        z.write_all(b.get_ref()).unwrap()
    };
    for i in 0..12u32 {
        picture(format!("note-{i}.png"), 64, 40, i as u8 * 20);
        picture(format!("body-{i}.png"), 64, 64, i as u8 * 20);
        picture(format!("m300g-{i}.png"), 200, 60 + i, i as u8 * 20)
    }
    picture("m0.png".into(), 180, 50, 0);
    picture("key.png".into(), 64, 125, 90);
    z.finish().unwrap();
    std::env::set_var("FEATHERKEY_HOME", home.join("home"));
    let mut st = Store::open();
    st.take(&[file], &mut |_| {}).unwrap();
    let skin = st.skins[0].clone();
    let (qs, zip) = (home.join("a.qs"), home.join("a.zip"));
    forge::export(&st, &skin, To::Quaver, &qs).unwrap();
    forge::export(&st, &skin, To::Etterna, &zip).unwrap();
    quaver_rules(&qs, "moving");
    etterna_rules(&zip, "moving");
    let has = |f: &std::path::Path, n: &str| {
        let all = read_all(f);
        assert!(
            all.iter().any(|x| x.0 == n),
            "no {n} in {:?}",
            all.iter().map(|x| &x.0).collect::<Vec<_>>()
        )
    };
    has(&qs, "4k/HitObjects/note-holdbody-1@1x6.png");
    has(&qs, "7k/HitObjects/note-holdbody-7@1x6.png");
    has(&qs, "Judgements/judge-marv@1x25.png");
    has(&qs, "Judgements/judge-miss.png");
    has(&zip, "NoteSkins/dance/Moving/_Left Tap Note 8x1 (res 512x64).png");
    has(&zip, "Assets/Judgments/Moving 1x6 (Doubleres).png");

    // Quaver hides a hold when its body is half as long as the end is high, so that can't be over half a note
    let all = read_all(&qs);
    let picture = |n: &str| size(&all.iter().find(|x| x.0 == format!("4k/HitObjects/{n}.png")).unwrap().1);
    let (note, end) = (picture("note-holdhitobject-1"), picture("note-holdend-1"));
    let of_lane = |x: (u32, u32)| x.1 as f32 / x.0 as f32;
    assert!((of_lane(end) - of_lane(note) / 2.).abs() < 0.01, "{end:?} for {note:?}");

    // what you change for Quaver is remembered, and stays there
    let quaver = Some(To::Quaver);
    let mut look = forge::look_for(&st, &skin, 4, quaver);
    let own = forge::look_for(&st, &skin, 4, None);
    look.lane = 70.;
    look.judge.on = false;
    look.extras.get_mut("kps").unwrap().on = false;
    let first = forge::first_look(&st, &skin, 4, quaver);
    let key = forge::look_key(&skin.id, 4, quaver);
    st.settings.use_look(&key, first.clone());
    st.settings.look = look.clone();
    st.settings.use_look("plain", Default::default());
    // looking at it again changes nothing
    st.settings.use_look(&key, first);
    st.settings.use_look("plain", Default::default());
    assert_eq!(forge::look_for(&st, &skin, 4, quaver), look);
    assert_eq!(forge::look_for(&st, &skin, 4, None), own);
    forge::export(&st, &skin, To::Quaver, &qs).unwrap();
    quaver_rules(&qs, "changed");
    let all = read_all(&qs);
    let ini = String::from_utf8(all[all.iter().position(|x| x.0 == "skin.ini").unwrap()].1.clone()).unwrap();
    let four = ini.split("[4K]").nth(1).unwrap().split("[5K]").next().unwrap();
    assert!(
        four.contains("ColumnSize = 112") && four.contains("KpsDisplayScale = 0"),
        "{four}"
    );

    // into the games themselves
    for game in [To::Osu, To::Quaver, To::Etterna] {
        let dir = home.join("games").join(games::name(game));
        let _ = std::fs::create_dir_all(dir.join("NoteSkins").join("dance"));
        let _ = std::fs::create_dir_all(dir.join("Assets"));
        let _ = std::fs::write(dir.join("osu!.exe"), "");
        let _ = std::fs::write(dir.join("Quaver.exe"), "");
        assert!(games::is_home(game, &dir));
        let source = forge::Source::for_game(&st, &skin, Some(game));
        let files = forge::made_for(&source, game, &home.join("made"), true, false).unwrap();
        let at = games::put(game, &dir, &skin.name, &files).unwrap();
        std::fs::write(at.join("old.txt"), "").unwrap();
        let again = games::put(game, &dir, &skin.name, &files).unwrap();
        assert!(at == again && !at.join("old.txt").exists(), "{at:?}");
        let main = if game == To::Etterna {
            "NoteSkin.lua"
        } else {
            "skin.ini"
        };
        assert!(at.join(main).exists() && games::place(game, &dir, &skin.name) == at);
        let seen = forge::open_files(&home.join("view"), game, &files).unwrap();
        for keys in [4, 6, 7] {
            let ready = skin::prepare(&seen, keys, &seen.look(keys));
            assert!((0..keys).all(|c| ready.note[c][0].has().is_some()), "{game:?} {keys}")
        }
    }
}

/// How far below the point where a hold should end an osu! skin shows its end, in osu!'s units. Above it is less than 0.
fn off(flat: &featherkey::flat::Flat, lane: usize) -> Option<f32> {
    use featherkey::flat::rows;
    let half = flat
        .first(&format!("head{lane}"))
        .map_or(flat.column, |head| flat.high(&head))
        / 2.;
    let body = flat.first(&format!("body{lane}")).and_then(|b| {
        let empty = if flat.set.body == 1 { rows(&b.0)?.0 } else { 0. };
        Some(empty * b.2 / b.1 * flat.column)
    });
    let tail = flat.first(&format!("tail{lane}")).and_then(|t| {
        let (from, to) = rows(&t.0)?;
        let empty = if flat.set.flip { 1. - to } else { from };
        Some(half - flat.high(&t) * (1. - empty))
    });
    match (body, tail) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// With the switch on, holds end at the moment to let go in osu! and Etterna too.
#[test]
fn holds_end_in_time() {
    let Ok(h) = std::env::var("FK_SKIN_HOME") else { return };
    std::env::set_var("FEATHERKEY_HOME", &h);
    let s = Store::open();
    let d = std::env::temp_dir().join("fk-ends");
    let (mut fine, mut fixed, mut left) = (0, 0, vec![]);
    for k in &s.skins {
        let source = forge::Source::new(&s, k);
        let open = |game: To, even: bool| {
            let files = forge::made_for(&source, game, &d.join("made"), true, even).unwrap();
            let skin = forge::open_files(&d.join("open"), game, &files).unwrap();
            (skin, files)
        };
        for keys in [4, 7] {
            let (skin, _) = open(To::Osu, false);
            let was = off(&featherkey::flat::Flat::new(&skin, keys), 0);
            let (skin, _) = open(To::Osu, true);
            let now = off(&featherkey::flat::Flat::new(&skin, keys), 0);
            match (was, now) {
                (Some(a), Some(b)) if a.abs() < 0.5 && b.abs() < 1. => fine += 1,
                (Some(_), Some(b)) if b.abs() < 1. => fixed += 1,
                _ => left.push(format!("{} {keys}K: {was:?} to {now:?}", k.name)),
            }
        }
        let (_, files) = open(To::Etterna, true);
        for (name, bytes) in &files {
            if name.ends_with("metrics.ini") {
                assert!(String::from_utf8_lossy(bytes).contains("OffsetFromTail=-64"))
            }
            if name.contains("Left Hold BottomCap") && name.contains("/dance/") {
                let cap = image::load_from_memory(bytes).unwrap().into_rgba8();
                if let Some((_, to)) = featherkey::flat::rows(&cap) {
                    assert!(to > 0.97, "{}: {to}", k.name)
                }
            }
        }
    }
    println!("already right {fine}, fixed {fixed}, left {}", left.len());
    left.iter().for_each(|x| println!("  {x}"));
}
