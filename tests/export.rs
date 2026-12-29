use featherkey::{chart, export::*, store::Store};
#[test]
fn writes_what_it_always_wrote() {
    let Ok(d) = std::env::var("FK_CORPUS") else { return };
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{d}/exp.json")).unwrap()).unwrap();
    let (mut n, mut bad) = (0, 0);
    let mut chk = |what: String, a: &str, b: &str| {
        n += 1;
        let near = |p: &str, q: &str| {
            p == q
                || p.split_once(',').zip(q.split_once(',')).map_or(false, |(x, y)| {
                    x.1 == y.1
                        && x.0
                            .parse::<f64>()
                            .ok()
                            .zip(y.0.parse::<f64>().ok())
                            .map_or(false, |(x, y)| (x - y).abs() < 0.0011)
                })
        };
        if a.lines().count() != b.lines().count() || !a.lines().zip(b.lines()).all(|(p, q)| near(p, q)) {
            bad += 1;
            if bad < 10 {
                let x = a.lines().zip(b.lines()).find(|(p, q)| p != q);
                println!("{what}: {x:?} {} {}", a.lines().count(), b.lines().count())
            }
        }
    };
    for s in v.as_array().unwrap() {
        let t = s["text"].as_str().unwrap();
        let song = chart::parse(t);
        chk(
            format!("{} text", song.title),
            t.replace(&t[t.find("audio ").unwrap()..t.find("\nlength").unwrap()], "audio own")
                .as_str(),
            &chart::write(&song, false),
        );
        for (i, c) in song.charts.iter().enumerate() {
            chk(
                format!("{} osu", song.title),
                s["osu"][i].as_str().unwrap(),
                &to_osu(&song, c, "audio.ogg"),
            );
            chk(
                format!("{} qua", song.title),
                s["qua"][i].as_str().unwrap(),
                &to_qua(&song, c, "audio.ogg"),
            );
            chk(
                format!("{} sm", song.title),
                s["sm"][i].as_str().unwrap(),
                &to_sm(&song, &[c], "audio.ogg"),
            )
        }
        let l: Vec<_> = song.charts.iter().filter(|c| c.tempo == song.charts[0].tempo).collect();
        chk(
            format!("{} all", song.title),
            s["all"].as_str().unwrap(),
            &to_sm(&song, &l, "audio.ogg"),
        )
    }
    println!("{n} files compared, {bad} different");
    assert_eq!(bad, 0);
}

#[test]
fn backup_and_back() {
    let Ok(p) = std::env::var("FK_BACKUP") else { return };
    let d = std::env::temp_dir().join("fk-bk");
    let _ = std::fs::remove_dir_all(&d);
    std::env::set_var("FEATHERKEY_HOME", d.join("a"));
    let mut a = Store::open();
    a.load_backup(p.as_ref(), &mut |_| {}).unwrap();
    let z = d.join("out.zip");
    println!(
        "{}",
        backup(
            &a,
            Want {
                songs: true,
                skins: true,
                settings: true,
                scores: true
            },
            &z,
            &mut |_| {}
        )
        .unwrap()
    );
    std::env::set_var("FEATHERKEY_HOME", d.join("b"));
    let mut b = Store::open();
    println!("{}", b.load_backup(&z, &mut |_| {}).unwrap());
    let f = |s: &Store| {
        let mut l: Vec<_> = s
            .songs
            .iter()
            .map(|x| {
                (
                    x.id.clone(),
                    chart::write(x, false),
                    x.pack.clone(),
                    s.folder_of(x),
                    (x.preview * 1000.) as i64,
                    std::fs::read(x.audio.clone().unwrap_or_default()).map_or(0, |a| a.len()),
                )
            })
            .collect();
        l.sort();
        l
    };
    assert_eq!(f(&a), f(&b));
    assert_eq!(
        a.skins.iter().map(|s| (s.id.clone(), s.slots(4))).collect::<Vec<_>>(),
        b.skins.iter().map(|s| (s.id.clone(), s.slots(4))).collect::<Vec<_>>()
    );
    let (x, y) = (a.settings.write(), b.settings.write());
    for k in [
        "speed", "judge", "keys", "mods", "looks", "star", "pin", "folders", "where", "best", "skin",
    ] {
        assert_eq!(x[k], y[k], "{k}")
    }
    let n =
        |d: &str| std::fs::read_dir(std::env::temp_dir().join("fk-bk").join(d).join("runs")).map_or(0, |x| x.count());
    assert_eq!(n("a"), n("b"));
    println!("{} runs", n("b"));
}

#[test]
fn pictures_travel() {
    let Ok(h) = std::env::var("FK_ART") else { return };
    std::env::set_var("FEATHERKEY_HOME", &h);
    let a = Store::open();
    let d = std::env::temp_dir().join("fk-art");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let rd = |s: &Store, id: &str, f: &str| std::fs::read(s.song_dir(id).join(f)).ok();
    let mut n = 0;
    for s in a.songs.iter().filter(|s| s.id.starts_with("own")).step_by(6) {
        for k in [Kind::Osu, Kind::Quaver, Kind::Etterna] {
            let z = d.join(format!("x.{}", k.ext()));
            export(&a, s, &[0], k, &z).unwrap();
            let home = d.join(format!("h{n}"));
            std::env::set_var("FEATHERKEY_HOME", &home);
            let mut b = Store::open();
            println!("{} {k:?}: {}", s.title, b.take(&[z], &mut |_| {}).unwrap());
            let q = b.songs.iter().find(|x| x.id.starts_with("own")).unwrap();
            assert!(rd(&a, &s.id, "back") == rd(&b, &q.id, "back"));
            assert_eq!(rd(&b, &q.id, "card").is_some(), k == Kind::Etterna);
            n += 1
        }
    }
    let z = d.join("all.zip");
    backup(
        &a,
        Want {
            songs: true,
            skins: false,
            settings: false,
            scores: false,
        },
        &z,
        &mut |_| {},
    )
    .unwrap();
    std::env::set_var("FEATHERKEY_HOME", d.join("b"));
    let mut b = Store::open();
    b.load_backup(&z, &mut |_| {}).unwrap();
    let mut m = 0;
    for s in &a.songs {
        for f in ["back", "card"] {
            let x = rd(&a, &s.id, f);
            m += x.is_some() as i32;
            assert!(x == rd(&b, &s.id, f), "{} {f}", s.title)
        }
    }
    println!("{n} exports and {m} backed up pictures are the same");
    let _ = std::fs::remove_dir_all(&d);
}

/// A chart of our own with 7 keys, out to every game and back in.
#[test]
fn seven_keys_travel() {
    use featherkey::chart::{Chart, Note, Song, Tempo};
    let home = std::env::temp_dir().join("fk-seven");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let notes: Vec<Note> = (0..56)
        .map(|i| Note {
            time: 1. + i as f64 * 0.125,
            lane: i % 7,
            end: if i % 5 == 0 { 1.25 + i as f64 * 0.125 } else { 0. },
        })
        .collect();
    let song = Song {
        title: "Seven".into(),
        artist: "Me".into(),
        tempo: vec![Tempo {
            at: 0.,
            bpm: 120.,
            beat: 0.,
        }],
        charts: vec![Chart {
            keys: 7,
            name: "All".into(),
            notes,
            tempo: None,
            editable: true,
        }],
        ..Default::default()
    };
    let same = |l: &[Note]| {
        assert_eq!(l.len(), song.charts[0].notes.len());
        for (a, b) in l.iter().zip(&song.charts[0].notes) {
            assert!(a.lane == b.lane && (a.time - b.time).abs() < 0.003 && (a.end - b.end).abs() < 0.003)
        }
    };
    let back = featherkey::chart::parse(&featherkey::chart::write(&song, false));
    assert_eq!(back.charts[0].keys, 7);
    same(&back.charts[0].notes);
    let c = &song.charts[0];
    for (path, text) in [
        ("a.osu", to_osu(&song, c, "a.mp3")),
        ("a.qua", to_qua(&song, c, "a.mp3")),
        ("a.sm", to_sm(&song, &[c], "a.mp3")),
    ] {
        let mut found = featherkey::import::read(path, &text);
        assert_eq!(found.charts.len(), 1, "{path}");
        assert_eq!(found.charts[0].keys, 7, "{path}");
        same(&featherkey::import::tidy_notes(
            std::mem::take(&mut found.charts[0].notes),
            7,
        ))
    }
}
