//! Every run is kept, also the ones from before that, and a backup has them all.
use featherkey::{
    export,
    game::{Extras, Mods, Run},
    store::{Record, Store},
};

#[test]
fn every_run_is_kept() {
    let home = std::env::temp_dir().join("fk-history");
    let _ = std::fs::remove_dir_all(&home);
    let open = |name: &str| {
        std::env::set_var("FEATHERKEY_HOME", home.join(name));
        Store::open()
    };
    let mut store = open("a");
    let play = |store: &Store, at: f64, show: Option<f64>| {
        let song = &store.songs[0];
        let mut run = Run::new(
            song,
            &song.charts[0],
            true,
            1.,
            4,
            false,
            Mods {
                mirror: true,
                cover: 20,
                ..Mods::default()
            },
            7,
            &Extras::default(),
        );
        run.show = show;
        let mut now = run.start - 1.;
        while now < run.end + 1. {
            run.update(now);
            now += 0.004
        }
        Record::of(&run, at)
    };
    let (good, bad) = (play(&store, 1000., None), play(&store, 2000., Some(1.)));
    store.finish(0, 0, &good);
    store.finish(0, 0, &bad);
    // a folder from before there was a list
    std::fs::remove_dir_all(home.join("a").join("history")).unwrap();
    let mut store = open("a");
    store.finish(0, 0, &play(&store, 3000., Some(2.)));
    let check = |store: &mut Store| {
        let lines = store.past().to_vec();
        let at: Vec<f64> = lines.iter().map(|x| x.at).collect();
        assert_eq!(at, [1000., 2000., 3000.]);
        assert!(lines[0].etterna > lines[1].etterna && lines[1].misses > 20);
        assert!(lines[0].mods.mirror && lines[0].mods.cover == 20);
        assert_eq!(lines[0].chart().0, store.songs[0].title);
        assert_eq!(lines[0].chart().1, store.songs[0].charts[0].keys);
        let run = store.past_run(&lines[1]).unwrap();
        assert_eq!(run.hits.len(), bad.hits.len());
        assert_eq!(run.counts, bad.counts);
    };
    check(&mut store);
    check(&mut open("a"));

    let all = export::Want {
        songs: false,
        skins: false,
        settings: false,
        scores: true,
    };
    let file = home.join("backup.zip");
    export::backup(&store, all, &file, &mut |_| {}).unwrap();
    let mut other = open("b");
    other.load_backup(&file, &mut |_| {}).unwrap();
    check(&mut other);
    other.load_backup(&file, &mut |_| {}).unwrap();
    check(&mut other)
}
