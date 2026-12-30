//! An osu! beatmap can have a different song, title and picture for every difficulty.
use featherkey::store::Store;
use std::io::Write;

fn osu(title: &str, artist: &str, audio: &str, name: &str, at: i32) -> String {
    let notes: String = (0..40)
        .map(|i| format!("{},192,{},1,0,0:0:0:0:\n", 64 + 128 * (i % 4), at + i * 200))
        .collect();
    format!(
        "osu file format v14\n\n[General]\nAudioFilename: {audio}\nMode: 3\n\n[Metadata]\nTitle:{title}\n\
         Artist:{artist}\nVersion:{name}\n\n[Difficulty]\nCircleSize:4\nOverallDifficulty:5\n\n[TimingPoints]\n\
         0,300,4,2,0,50,1,0\n\n[HitObjects]\n{notes}"
    )
}

#[test]
fn every_difficulty_keeps_its_own_song() {
    let d = std::env::temp_dir().join("fk-sets");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::env::set_var("FEATHERKEY_HOME", d.join("home"));
    let file = d.join("123 Someone - Dan Course.osz");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
    let mut add = |n: &str, b: &[u8]| {
        z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b).unwrap()
    };
    // the first two are exactly as big
    add("a.mp3", &[1; 5000]);
    add("b.mp3", &[2; 5000]);
    add("c.mp3", &[3; 7000]);
    add(
        "Voiid ChroniclesTeam - Voiid Chronicles (somebody with a name) [1].osu",
        osu("Dan", "Various", "a.mp3", "First", 0).as_bytes(),
    );
    add(
        "Voiid ChroniclesTeam - Voiid Chronicles (somebody with a name) [2].osu",
        osu("Dan", "Various", "a.mp3", "First hard", 50).as_bytes(),
    );
    add(
        "Voiid ChroniclesTeam - Voiid Chronicles (somebody with a name) [3].osu",
        osu("Dan", "Various", "b.mp3", "Second", 100).as_bytes(),
    );
    add(
        "Voiid ChroniclesTeam - Voiid Chronicles (somebody with a name) [4].osu",
        osu("Dan", "Various", "c.mp3", "Third", 150).as_bytes(),
    );
    add(
        "Voiid ChroniclesTeam - Voiid Chronicles (somebody with a name) [5].osu",
        osu("Another", "Else", "c.mp3", "Fourth", 200).as_bytes(),
    );
    z.finish().unwrap();
    let mut s = Store::open();
    let had = s.songs.len();
    println!("{}", s.take(&[file.clone()], &mut |_| {}).unwrap());
    let sound = |s: &Store, chart: &str| {
        let song = s
            .songs
            .iter()
            .find(|x| x.charts.iter().any(|c| c.name == chart))
            .unwrap();
        std::fs::read(song.audio.as_ref().unwrap()).unwrap()[0]
    };
    for x in &s.songs[had..] {
        let l: Vec<&str> = x.charts.iter().map(|c| c.name.as_str()).collect();
        println!("{} by {}: {l:?} in {:?}", x.title, x.artist, s.folder_of(x))
    }
    for (chart, first) in [
        ("First", 1),
        ("First hard", 1),
        ("Second", 2),
        ("Third", 3),
        ("Fourth", 3),
    ] {
        assert_eq!(sound(&s, chart), first, "{chart} plays the wrong song")
    }
    assert_eq!(s.songs.len() - had, 4);
    let read = s.songs[had..].iter().all(|x| s.od(x, &x.charts[0]) == 5.);
    assert!(read, "the files can't be read back");
    // they came together, so they stay together
    assert!(s.songs[had..]
        .iter()
        .all(|x| s.folder_of(x).is_empty() && s.big_title(x) == "Dan"));
    assert_eq!(s.members(had + 1), (had..had + 4).collect::<Vec<_>>());
    assert_eq!(s.members(0), [0]);
    let mut titles: Vec<&str> = s.songs[had..].iter().map(|x| x.title.as_str()).collect();
    titles.sort();
    assert_eq!(titles, ["Another", "First", "Second", "Third"]);
    assert_eq!(s.take(&[file], &mut |_| {}).unwrap(), "You already have that.");
    assert_eq!(s.songs.len() - had, 4);
    all_of_it_comes_back(&s, had, &d);
    old_ones_are_sorted_out(&d.join("old"))
}

/// A library from before, with a score on a song that was only numbered.
fn old_ones_are_sorted_out(home: &std::path::Path) {
    std::env::set_var("FEATHERKEY_HOME", home);
    let put = |f: &str, b: &[u8]| {
        let p = home.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b).unwrap()
    };
    let made = |n: usize, title: &str, was: &str, chart: &str, set: &str, home: &str| {
        let mut o = featherkey::import::read("x.osu", &osu("Pack", "Team", "a.mp3", chart, n as i32 * 40));
        let c = o.charts.remove(0);
        let song = featherkey::chart::Song {
            id: format!("own:77-{n}"),
            title: title.into(),
            original_title: was.into(),
            artist: "Team".into(),
            length: 10.,
            tempo: featherkey::import::tidy_bpm(c.bpm),
            charts: vec![featherkey::chart::Chart {
                keys: 4,
                name: chart.into(),
                notes: featherkey::import::tidy_notes(c.notes, 4),
                tempo: None,
                editable: true,
            }],
            audio: None,
            preview: 0.,
            pack: String::new(),
        };
        let text = osu("Pack", "Team", "a.mp3", chart, 0) + &format!("\nBeatmapSetID:{set}\n");
        put(
            &format!("songs/{home}/chart.txt"),
            featherkey::chart::write(&song, false).as_bytes(),
        );
        put(
            &format!("songs/{home}/source/1 Voiid ChroniclesTeam - Voiid Chronicles (somebody with a na"),
            text.as_bytes(),
        );
        put(&format!("songs/{home}/audio"), &[n as u8; 100]);
        let j = serde_json::json!({ "id": song.id, "title": title, "preview": 0, "pack": "", "was": was });
        put(&format!("songs/{home}/song.json"), j.to_string().as_bytes());
    };
    // the folders are named after the ids, so ask for them
    std::fs::create_dir_all(home).unwrap();
    let ask = Store::open();
    let at = |n: usize| {
        ask.song_dir(&format!("own:77-{n}"))
            .file_name()
            .unwrap()
            .to_string_lossy()
            .to_string()
    };
    made(1, "Pack", "", "Greedoom", "55", &at(1));
    made(2, "Pack 2", "Pack", "Pack", "55", &at(2));
    made(3, "Pack 3", "Pack", "Last one", "55", &at(3));
    // the same title, from somewhere else
    made(4, "Pack 4", "Pack", "Other", "66", &at(4));
    put(
        "settings.json",
        serde_json::json!({ "best": { "Pack|4|Greedoom": 91.5, "Pack 2|4|Pack|m:cover": 80, "Pack 4|4|Other": 70 },
            "song": "Pack 3", "bestOsu": {}, "sets": true })
        .to_string()
        .as_bytes(),
    );
    let line =
        |file: &str, key: &str| serde_json::json!([file, key, 1, 91.5, 90, 1, 4, 3, 0, false, "", 0]).to_string();
    put(
        "history/list.txt",
        (line("a", "Pack|4|Greedoom") + "\n" + &line("b", "Pack 4|4|Other") + "\n").as_bytes(),
    );
    for round in 0..3 {
        if round == 2 {
            // how 1.0.24 left it: named, but in a folder, each with stars of its own
            let mut s = Store::open();
            s.settings.together.clear();
            for n in 1..4 {
                s.settings.folder_of.insert(format!("own:77-{n}"), "Mine/Pack".into());
            }
            s.settings.starred = vec!["own:77-2".into(), "own:77-3".into()];
            std::sync::Arc::make_mut(&mut s.settings.rest).insert("sets".into(), 2.into());
            s.save()
        }
        let mut s = Store::open();
        let l = |s: &Store, f: &dyn Fn(&featherkey::chart::Song) -> String| -> Vec<String> {
            let mut l: Vec<String> = s.songs[1..].iter().map(|x| f(x)).collect();
            l.sort();
            l
        };
        let of = if round == 2 { "Mine" } else { "" };
        assert_eq!(
            l(&s, &|x| format!("{}|{}|{}", x.title, s.big_title(x), s.folder_of(x))),
            [
                format!("Greedoom|Pack|{of}"),
                format!("Last one|Pack|{of}"),
                "Pack 4|Pack 4|".to_string(),
                format!("Pack|Pack|{of}")
            ]
        );
        if round == 2 {
            assert_eq!(s.settings.starred, [s.whole("own:77-3")]);
            assert_eq!(s.all_folders(), ["Mine"])
        }
        let best: Vec<&str> = s.settings.best.keys().map(|k| k.as_str()).collect();
        assert_eq!(best, ["Greedoom|4|Greedoom", "Pack 4|4|Other", "Pack|4|Pack|m:cover"]);
        assert_eq!(s.settings.song, "Last one");
        assert!(s.songs[1..].iter().all(|x| s.od(x, &x.charts[0]) == 5.));
        let past: Vec<String> = s.past().iter().map(|x| x.key.clone()).collect();
        assert_eq!(past, ["Greedoom|4|Greedoom", "Pack 4|4|Other"])
    }
}

#[test]
fn names_of_sets() {
    let names = |l: &[&[&str]]| {
        let l: Vec<Vec<String>> = l.iter().map(|x| x.iter().map(|y| y.to_string()).collect()).collect();
        featherkey::sets::names("Song", &l)
    };
    assert_eq!(
        names(&[&["Greedoom"], &["Boss Easy", "Boss Hard"], &["A", "B"]]),
        ["Greedoom", "Boss", "A"]
    );
    assert_eq!(
        names(&[&["Hard"], &["Hard 1.1x"], &["x1.25 Hard"]]),
        ["Song", "Song 1.1x", "Song 1.25x"]
    );
}

/// Everything goes out in one file and is the same when it comes back.
fn all_of_it_comes_back(s: &Store, had: usize, d: &std::path::Path) {
    use featherkey::export::{export_all, Kind};
    let all: Vec<(&featherkey::chart::Song, Vec<usize>)> = s.songs[had..]
        .iter()
        .map(|x| (&**x, (0..x.charts.len()).collect()))
        .collect();
    let list = |s: &Store, from: usize, big: bool| -> Vec<String> {
        let mut l = vec![];
        for x in &s.songs[from..] {
            let sound = std::fs::read(x.audio.as_ref().unwrap()).unwrap()[0];
            for c in &x.charts {
                let name = c.name.trim_start_matches("4K ");
                let big = if big { s.big_title(x) } else { "" };
                l.push(format!("{big} {name} {sound} {:.3}", c.notes[0].time))
            }
        }
        l.sort();
        l
    };
    for k in [Kind::Osu, Kind::Quaver, Kind::Etterna] {
        let f = d.join(format!("Dan.{}", k.ext()));
        println!("{}", export_all(s, &all, k, &f).unwrap());
        std::env::set_var("FEATHERKEY_HOME", d.join(format!("back {k:?}")));
        let mut t = Store::open();
        let n = t.songs.len();
        println!("{k:?}: {}", t.take(&[f], &mut |_| {}).unwrap());
        // Etterna can't have several songs as one, so there it is a pack
        let one = k != Kind::Etterna;
        assert_eq!(list(&t, n, one), list(s, had, one), "{k:?}");
        if !one {
            assert!(t.songs[n..].iter().all(|x| t.folder_of(x) == "Dan"))
        }
    }
    let f = d.join("Dan.zip");
    export_all(s, &all, Kind::Own, &f).unwrap();
    let z = zip::ZipArchive::new(std::fs::File::open(&f).unwrap()).unwrap();
    assert_eq!(z.len(), 4);
    std::env::set_var("FEATHERKEY_HOME", d.join("home"));
    let mut t = Store::open();
    let i = t.songs.iter().position(|x| x.title == "Third").unwrap();
    std::sync::Arc::make_mut(&mut t.songs[i]).charts[0].notes.truncate(5);
    println!("own: {}", t.take(&[f], &mut |_| {}).unwrap());
    assert_eq!(t.songs[i].charts.len(), 2)
}
