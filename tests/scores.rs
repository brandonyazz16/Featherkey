//! Every finished run keeps its details, also when an old best without any is in the way, and they are still there after a restart.
use featherkey::store::{Record, Store};
#[test]
fn details_are_kept() {
    let d = std::env::temp_dir().join("fk-scores");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::env::set_var("FEATHERKEY_HOME", &d);
    let run = |p: f64| Record {
        at: p,
        p,
        rate: 1.,
        judge: 4,
        counts: [3, 0, 0, 0, 0, 1],
        hits: vec![(1., Some(0.004)), (2., None)],
        end: 10.,
        ..Default::default()
    };
    let mut s = Store::open();
    let k = Store::key(&s.songs[0], 0);
    s.set.best.insert(format!("{k}|1|4"), 99.);
    s.finish(0, 0, &run(95.12345));
    for (p, want) in [
        (90., 95.12345),
        (95.12345, 95.12345),
        (96., 96.),
        (99.5, 99.5),
        (97., 99.5),
    ] {
        s.finish(0, 0, &run(p));
        let mut t = Store::open();
        let m = Default::default();
        let b = t.best_run(&k, m).expect("details");
        assert_eq!(b.p, want);
        assert_eq!((b.counts, b.hits.len()), ([3, 0, 0, 0, 0, 1], 2));
        assert_eq!(t.run(&format!("{k}|last")).unwrap().p, p);
        s = t
    }
}
