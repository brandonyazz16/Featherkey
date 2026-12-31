//! Friday Night Funkin' mods, as each of its engines keeps them.
use featherkey::{
    export::{export_all, wav, Kind},
    store::Store,
};
use std::path::Path;

fn put(p: &Path, b: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, b).unwrap()
}

/// A second of one level.
fn sound(level: i16, seconds: usize) -> Vec<u8> {
    let n = (8000 * seconds * 2) as u32;
    let mut o = b"RIFF".to_vec();
    o.extend((n + 36).to_le_bytes());
    o.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    o.extend(8000u32.to_le_bytes());
    o.extend(16000u32.to_le_bytes());
    o.extend(b"\x02\0\x10\0data");
    o.extend(n.to_le_bytes());
    (0..8000 * seconds).for_each(|_| o.extend(level.to_le_bytes()));
    o
}

fn fresh(d: &Path) -> Store {
    std::env::set_var("FEATHERKEY_HOME", d);
    std::env::set_var("FEATHERKEY_FNF", env!("CARGO_BIN_EXE_Featherkey-FNF"));
    Store::open()
}

#[test]
fn mods_of_every_engine() {
    let d = std::env::temp_dir().join("fk-fnf");
    let _ = std::fs::remove_dir_all(&d);
    let m = d.join("in");
    let old = |extra: &str, notes: &str| {
        format!(
            r#"{{"song":{{"song":"Test Song","bpm":120,"needsVoices":true{extra},"notes":[
            {{"mustHitSection":true,"lengthInSteps":16,"sectionNotes":[{notes}]}},
            {{"mustHitSection":false,"lengthInSteps":16,"changeBPM":true,"bpm":240,
              "sectionNotes":[[2000,5,250],[2500,1,0]]}}]}}}} rubbish"#
        )
    };
    let sounds = |at: &Path, voices: &[&str]| {
        put(&at.join("Inst.wav"), &sound(8000, 3));
        for v in voices {
            put(&at.join(v), &sound(4000, 2))
        }
    };
    let notes = "[0,0,0],[500,3,0],[1000,4,0],[1500,2,0,\"Hurt Note\"]";
    // Kade, and all of the old ones
    put(
        &m.join("Kade/assets/data/test-song/test-song-hard.json"),
        old("", notes).as_bytes(),
    );
    sounds(&m.join("Kade/assets/songs/test-song"), &["Voices.wav"]);
    // Psych, whose new charts say the side with the column
    let p = old(r#","format":"psych_v1""#, notes).replace("[2000,5,250],[2500,1,0]", "[2000,1,250],[2500,5,0]");
    put(&m.join("mods/Psych Mod/data/test-song/test-song.json"), p.as_bytes());
    sounds(
        &m.join("mods/Psych Mod/songs/test-song"),
        &["Voices.wav", "Voices-Player.wav", "Voices-Opponent.wav"],
    );
    // Codename
    let c = m.join("Codename/songs/test song");
    put(&c.join("meta.json"), br#"{"displayName":"Codename Song","bpm":120}"#);
    put(
        &c.join("charts/Insane.json"),
        br#"{"codenameChart":true,"noteTypes":["Hurt Note"],"events":[{"name":"BPM Change","time":2000,"params":[240]}],
        "strumLines":[{"type":0,"notes":[{"time":1000,"id":0,"type":0,"sLen":0}]},{"type":1,"notes":[
        {"time":0,"id":0,"type":0,"sLen":0},{"time":500,"id":3,"type":0,"sLen":0},{"time":1500,"id":2,"type":1,"sLen":0},
        {"time":2000,"id":1,"type":0,"sLen":250}]}]}"#,
    );
    sounds(&c.join("song"), &["Voices.wav"]);
    // the base game, with a second version of the song
    let b = m.join("Base/data/songs/test");
    let meta = |name: &str, bf: &str| {
        format!(
            r#"{{"version":"2.2.4","songName":"{name}","artist":"Someone","timeChanges":[{{"t":0,"bpm":120}},{{"t":2000,"bpm":240}}],
            "playData":{{"characters":{{"player":"{bf}","opponent":"dad"}}}}}}"#
        )
    };
    let chart = br#"{"version":"2.0.0","scrollSpeed":{"easy":1},"events":[],"notes":{"easy":[{"t":0,"d":0},{"t":500,"d":3,"l":0},
        {"t":1000,"d":4},{"t":1500,"d":2,"k":"hurt"},{"t":2000,"d":1,"l":250}],"hard":[{"t":0,"d":0}]}}"#;
    put(&b.join("test-metadata.json"), meta("Base Song", "bf-car").as_bytes());
    put(&b.join("test-chart.json"), chart);
    put(&b.join("test-metadata-erect.json"), meta("Base Song", "bf").as_bytes());
    put(&b.join("test-chart-erect.json"), chart);
    sounds(
        &m.join("Base/songs/test"),
        &["Voices-bf.wav", "Voices-dad.wav", "Voices-bf-erect.wav"],
    );
    put(&m.join("Base/songs/test/Inst-erect.wav"), &sound(2000, 3));

    let mut s = fresh(&d.join("home"));
    let had = s.songs.len();
    println!("{}", s.take(&[m.clone()], &mut |_| {}).unwrap());
    let find = |s: &Store, t: &str| s.songs.iter().find(|x| x.title == t).cloned();
    let want = [(0., 0, 0.), (0.5, 3, 0.), (2., 1, 2.25)];
    // both are called the same, so one gets a number
    let two: Vec<_> = s.songs[had..]
        .iter()
        .filter(|x| x.title.starts_with("Test Song"))
        .cloned()
        .collect();
    assert_eq!(two.len(), 2);
    let base = find(&s, "Base Song").unwrap();
    let erect = find(&s, "Base Song Erect").unwrap();
    let code = find(&s, "Codename Song").unwrap();
    for x in two.iter().chain([&base, &erect, &code]) {
        let c = x.charts.iter().max_by_key(|c| c.notes.len()).unwrap();
        // the other side is a chart of its own
        let enemy = x
            .charts
            .iter()
            .find(|e| e.name == format!("{} (enemy)", c.name))
            .unwrap();
        assert_eq!(enemy.notes[0].time, 1., "{}", x.title);
        assert_eq!(enemy.notes[0].lane, 0);
        let got: Vec<_> = c.notes.iter().map(|n| (n.time, n.lane, n.end)).collect();
        assert_eq!(got, want, "{}", x.title);
        assert_eq!(c.keys, 4);
        let t: Vec<_> = x.tempo_of(c).iter().map(|t| (t.at, t.bpm.round())).collect();
        assert_eq!(t, [(0., 120.), (2., 240.)], "{}", x.title);
    }
    assert!(code.charts.iter().any(|c| c.name == "Insane"));
    assert_eq!(code.charts.len(), 2);
    assert_eq!((base.charts.len(), base.artist.as_str()), (3, "Someone"));
    let names = two.iter().flat_map(|x| x.charts.iter().map(|c| c.name.as_str()));
    let mut names: Vec<_> = names.filter(|n| !n.contains("enemy")).collect();
    names.sort();
    assert_eq!(names, ["Hard", "Normal"]);

    // the voices are in the sound: over the first two seconds, and in the right number
    let level = |s: &Store, x: &featherkey::chart::Song| {
        let p = featherkey::audio::decode(s.audio(x).unwrap()).unwrap();
        assert!((p.seconds() - 3.).abs() < 0.01);
        [100, p.data.len() - 100].map(|i| (p.data[i][0] * 32768.).round() as i32)
    };
    assert_eq!(level(&s, &code), [12000, 8000]);
    assert_eq!(level(&s, &base), [16000, 8000]);
    assert_eq!(level(&s, &erect), [10000, 2000]);
    let mut l: Vec<_> = two.iter().map(|x| level(&s, x)).collect();
    l.sort();
    assert_eq!(l, [[12000, 8000], [16000, 8000]]);

    // other games get one ordinary sound
    let to = d.join("out.osz");
    export_all(&s, &[(&code, vec![0])], Kind::Osu, &to).unwrap();
    let mut z = zip::ZipArchive::new(std::fs::File::open(&to).unwrap()).unwrap();
    assert!(z.by_name("audio.wav").unwrap().size() > 44 + 8000 * 3 * 4 - 8);
    assert!(wav(s.audio(&code).unwrap()).unwrap().starts_with(b"RIFF"));

    // twice is not double
    let n = s.songs.len();
    assert_eq!(s.take(&[m.clone()], &mut |_| {}).unwrap(), "You already have that.");
    assert_eq!(s.songs.len(), n);
    let again = fresh(&d.join("home"));
    assert_eq!(again.songs.len(), n);

    // zipped, on its own or inside of another, and next to a song of another game
    let zipped = |to: &Path, l: &[(&str, Vec<u8>)]| {
        let mut z = zip::ZipWriter::new(std::fs::File::create(to).unwrap());
        for (n, b) in l {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut z, b).unwrap()
        }
        z.finish().unwrap();
    };
    let fnfc = d.join("test.fnfc");
    zipped(
        &fnfc,
        &[
            ("manifest.json", br#"{"version":"1.0.0","songId":"test"}"#.to_vec()),
            ("test-metadata.json", meta("Zipped Song", "bf").into_bytes()),
            ("test-chart.json", chart.to_vec()),
            ("Inst.wav", sound(8000, 3)),
            ("Voices-bf.wav", sound(4000, 2)),
        ],
    );
    let psych = d.join("psych.zip");
    zipped(
        &psych,
        &[
            (
                "My Mod/data/a-b/a-b-hard.json",
                p.replace("Test Song", "a-b").into_bytes(),
            ),
            ("My Mod/songs/a-b/Inst.wav", sound(8000, 3)),
            ("My Mod/sounds/click.wav", sound(8000, 1)),
            ("My Mod/characters/bf.json", b"{}".to_vec()),
            ("My Mod/more/test.fnfc", std::fs::read(&fnfc).unwrap()),
        ],
    );
    let mut s = fresh(&d.join("zips"));
    assert_eq!(s.take(&[fnfc], &mut |_| {}).unwrap(), "Added 1 song, 3 charts.");
    assert_eq!(level(&s, &find(&s, "Zipped Song").unwrap()), [12000, 8000]);
    let mut s = fresh(&d.join("zips 2"));
    assert_eq!(s.take(&[psych], &mut |_| {}).unwrap(), "Added 2 songs, 5 charts.");
    assert_eq!(
        find(&s, "A B").unwrap().charts.iter().map(|c| c.notes.len()).max(),
        Some(3)
    );
    assert!(find(&s, "Zipped Song").is_some());
    let both = d.join("both");
    sounds(&both.join("mod/songs/x"), &[]);
    put(&both.join("mod/data/x/x.json"), p.replace("Test Song", "x").as_bytes());
    put(&both.join("osu/audio.wav"), &sound(8000, 3));
    put(
        &both.join("osu/a.osu"),
        b"osu file format v14\n[General]\nAudioFilename: audio.wav\nMode: 3\n[Metadata]\nTitle:Other\nVersion:Hard\n\
          [Difficulty]\nCircleSize:4\n[TimingPoints]\n0,500,4,0,0,0,1,0\n[HitObjects]\n64,192,500,1,0,0:0:0:0:\n",
    );
    let mut s = fresh(&d.join("two"));
    assert_eq!(s.take(&[both], &mut |_| {}).unwrap(), "Added 2 songs, 3 charts.");

    // a song that was added when only your side was: the enemy joins it
    let kade = m.join("Kade");
    let file = kade.join("assets/data/test-song/test-song-hard.json");
    let full = std::fs::read(&file).unwrap();
    put(
        &file,
        old("", "[0,0,0],[500,3,0]")
            .replace("[2500,1,0]", "")
            .replace("250],", "250]")
            .as_bytes(),
    );
    let mut s = fresh(&d.join("later"));
    assert_eq!(s.take(&[kade.clone()], &mut |_| {}).unwrap(), "Added 1 song, 1 chart.");
    put(&file, &full);
    assert_eq!(s.take(&[kade], &mut |_| {}).unwrap(), "Added 1 chart.");
    let one = find(&s, "Test Song").unwrap();
    let names: Vec<_> = one.charts.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Hard", "Hard (enemy)"]);

    // voices by who sings, a file that only looks like a chart, and more sound than fits
    let who = d.join("who");
    put(
        &who.join("mod/data/loud/loud-hard.json"),
        p.replace("Test Song", "loud").as_bytes(),
    );
    put(
        &who.join("mod/data/loud/commands.json"),
        p.replace("Test Song", "loud").as_bytes(),
    );
    put(&who.join("mod/songs/loud/Inst.wav"), &sound(8000, 3));
    put(&who.join("mod/songs/loud/Voices-bf.wav"), &sound(20000, 1));
    put(&who.join("mod/songs/loud/Voices-tabi.wav"), &sound(20000, 1));
    let mut s = fresh(&d.join("voices"));
    assert_eq!(s.take(&[who], &mut |_| {}).unwrap(), "Added 1 song, 2 charts.");
    let p2 = p.clone();
    let p = featherkey::audio::decode(s.audio(&find(&s, "Loud").unwrap()).unwrap()).unwrap();
    assert!(p.data.iter().all(|x| x[0] <= 1.), "too loud");
    assert!(p.data[4000][0] > 0.99);
    assert!(
        (p.data[20000][0] * 32768. - 8000.).abs() < 1.,
        "the rest keeps its volume"
    );

    // who sings: one described by the mod, one only known by the names on the sheet, and one that isn't there
    let sing = d.join("sing");
    let chart = p2
        .replace("Test Song", "Duet")
        .replace(r#""bpm""#, r#""player1":"bf-cool","player2":"horns","bpm""#);
    put(&sing.join("mod/data/duet/duet.json"), chart.as_bytes());
    put(&sing.join("mod/songs/duet/Inst.wav"), &sound(8000, 3));
    let sheet = |names: &[&str]| {
        let l = names.iter().enumerate().map(|(i, n)| {
            format!(r#"<SubTexture name="{n}0000" x="{}" y="0" width="20" height="40" frameX="-5" frameY="0" frameWidth="30" frameHeight="40"/>"#, i * 20)
        });
        format!("<TextureAtlas>{}</TextureAtlas>", l.collect::<String>())
    };
    let picture = {
        let mut o = std::io::Cursor::new(vec![]);
        image::RgbaImage::from_pixel(200, 40, image::Rgba([200, 30, 30, 255]))
            .write_to(&mut o, image::ImageFormat::Png)
            .unwrap();
        o.into_inner()
    };
    put(&sing.join("mod/images/characters/COOL.png"), &picture);
    put(
        &sing.join("mod/images/characters/COOL.xml"),
        sheet(&["rest", "l", "d", "u", "r"]).as_bytes(),
    );
    let moves = [
        ("idle", "rest"),
        ("singLEFT", "l"),
        ("singDOWN", "d"),
        ("singUP", "u"),
        ("singRIGHT", "r"),
    ]
    .map(|(a, n)| format!(r#"{{"anim":"{a}","name":"{n}","fps":24,"offsets":[3,4],"indices":[]}}"#));
    let who = format!(
        r#"{{"image":"characters/COOL","scale":2,"flip_x":true,"animations":[{}]}}"#,
        moves.join(",")
    );
    put(&sing.join("mod/characters/bf-cool.json"), who.as_bytes());
    put(&sing.join("mod/images/tabi/HORNS.png"), &picture);
    let names = [
        "Horns idle",
        "Horns left",
        "Horns left miss",
        "Horns down",
        "Horns up",
        "Horns right",
    ];
    put(&sing.join("mod/images/tabi/HORNS.xml"), sheet(&names).as_bytes());
    let home = d.join("stage");
    let mut s = fresh(&home);
    assert_eq!(s.take(&[sing], &mut |_| {}).unwrap(), "Added 1 song, 2 charts.");
    let song = find(&s, "Duet").unwrap();
    let both = featherkey::cast::find(&home, &s.song_dir(&song.id));
    let both = [0, 1].map(|i| both[i].clone().expect("someone is missing"));
    assert!(both.iter().all(|p| featherkey::cast::load(p).is_some()));
    let kept = std::fs::read(&both[0]).unwrap();
    let head = String::from_utf8_lossy(kept.split(|c| *c == b'\n').next().unwrap()).to_string();
    // drawn as they are, twice as big, moved by what the mod says
    assert!(head.contains(r#""flip":false,"body":[7.0,-4.0,40.0,80.0]"#), "{head}");
    let pick = song.charts.iter().position(|c| c.name == "Normal").unwrap();
    let (you, other) = featherkey::cast::other_of(&song, pick);
    assert_eq!((you, song.charts[other.unwrap()].name.as_str()), (0, "Normal (enemy)"));

    // arrows come along as a skin, but the skin in use stays. On their own they are put on
    let arrows = d.join("arrows");
    let mut names = vec![];
    for (side, color) in [("left", "purple"), ("down", "blue"), ("up", "green"), ("right", "red")] {
        names.extend([
            format!("arrow{}", side.to_uppercase()),
            format!("{side} press"),
            color.to_string(),
        ]);
        names.extend([format!("{color} hold piece"), format!("{color} hold end")])
    }
    let names: Vec<&str> = names.iter().map(|n| n.as_str()).collect();
    let wide = image::RgbaImage::from_pixel(400, 40, image::Rgba([200, 30, 30, 255]));
    let mut o = std::io::Cursor::new(vec![]);
    wide.write_to(&mut o, image::ImageFormat::Png).unwrap();
    put(&arrows.join("mod/images/NOTE_assets.png"), &o.into_inner());
    put(&arrows.join("mod/images/NOTE_assets.xml"), sheet(&names).as_bytes());
    let mut s = fresh(&d.join("skin"));
    assert_eq!(s.take(&[arrows.clone()], &mut |_| {}).unwrap(), "Added the skin mod.");
    assert_eq!(s.settings.skin, "skin:mod");
    put(&arrows.join("mod/songs/x/Inst.wav"), &sound(8000, 3));
    put(
        &arrows.join("mod/data/x/x.json"),
        p2.replace("Test Song", "x").as_bytes(),
    );
    let mut s = fresh(&d.join("skin 2"));
    let said = s.take(&[arrows], &mut |_| {}).unwrap();
    assert_eq!(
        said,
        "Added 1 song, 2 charts. Added the skin mod. Pick it in Settings, Customize."
    );
    assert_ne!(s.settings.skin, "skin:mod");

    // without the add-on it says what is missing
    std::env::set_var("FEATHERKEY_FNF", d.join("nothing"));
    let mut s = Store::open();
    assert_eq!(
        s.take(&[m.clone()], &mut |_| {}).unwrap(),
        "FNF mods need the FNF add-on. Get it in Settings, Customize."
    );

    // the engines themselves, when they are around: the same song is the same in all of them
    let Ok(real) = std::env::var("FK_FNF") else { return };
    let mut all = std::collections::BTreeMap::<String, Vec<(String, Vec<(i64, usize)>, usize)>>::new();
    for e in ["CodenameEngine", "FNF-PsychEngine", "Kade-Engine", "funkin.assets"] {
        let t = std::time::Instant::now();
        let mut s = fresh(&d.join(e));
        let had = s.songs.len();
        println!("{e}: {}", s.take(&[Path::new(&real).join(e)], &mut |_| {}).unwrap());
        println!("  {:.1} s, {:?}", t.elapsed().as_secs_f64(), s.all_folders());
        for x in &s.songs[had..] {
            assert!(s.audio(x).is_ok());
            for c in &x.charts {
                let l = c
                    .notes
                    .iter()
                    .map(|n| ((n.time * 1000.).round() as i64, n.lane))
                    .collect();
                let name: String = x.title.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
                all.entry(format!("{name} {}", c.name)).or_default().push((
                    e[..3].into(),
                    l,
                    c.notes.iter().filter(|n| n.end > 0.).count(),
                ))
            }
        }
    }
    for (k, l) in &all {
        let same = l.iter().all(|x| {
            x.1.len() == l[0].1.len()
                && x.1
                    .iter()
                    .zip(&l[0].1)
                    .all(|(a, b)| a.1 == b.1 && (a.0 - b.0).abs() < 3)
        });
        let n: Vec<_> = l.iter().map(|x| (&x.0, x.1.len(), x.2)).collect();
        println!("{} {k}: {n:?}", if same { "same" } else { "DIFF" });
    }
}
