//! Previews go through every judgment, and nothing else plays that way.
use featherkey::{
    game::{Extras, Mods, Run},
    store::Store,
};

#[test]
fn previews_show_every_judgment() {
    let home = std::env::temp_dir().join("fk-preview");
    let _ = std::fs::remove_dir_all(&home);
    std::env::set_var("FEATHERKEY_HOME", &home);
    let store = Store::open();
    let song = &store.songs[0];
    let play = |show: Option<f64>| {
        let chart = &song.charts[0];
        let mut run = Run::new(song, chart, true, 1., 4, false, Mods::default(), 7, &Extras::default());
        run.show = show;
        let mut now = run.start - 1.;
        while now < run.end + 1. {
            run.update(now);
            now += 0.004
        }
        assert_eq!(run.judged as usize, chart.notes.len());
        run
    };
    let shown = play(Some(1.));
    assert!(shown.counts.iter().all(|n| *n > 20), "{:?}", shown.counts);
    assert!(shown.percent() > 20. && shown.percent() < 90., "{}", shown.percent());
    let normal = play(None);
    assert_eq!(normal.counts[1..], [0; 5]);
}
