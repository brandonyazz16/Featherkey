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
    // like a wave: neighbors are never more than a step apart
    let off: Vec<f64> = shown.hits.iter().map(|x| x.1.unwrap_or(0.2)).collect();
    let limits = [0.0225, 0.045, 0.09, 0.135, 0.18];
    let step = |d: &f64| limits.iter().filter(|l| d.abs() > **l).count() as i32;
    assert!(off.iter().any(|d| *d < -0.1) && off.iter().any(|d| *d > 0.1));
    let mut by_time: Vec<(f64, i32)> = shown
        .hits
        .iter()
        .map(|x| (x.0 - x.1.unwrap_or(0.18), x.1.map_or(5, |d| step(&d))))
        .collect();
    by_time.sort_by(|a, b| a.0.total_cmp(&b.0));
    for w in by_time.windows(2) {
        assert!((w[0].1 - w[1].1).abs() <= 1 || w[1].0 - w[0].0 > 0.5, "{w:?}")
    }
    let normal = play(None);
    assert_eq!(normal.counts[1..], [0; 5]);
}
