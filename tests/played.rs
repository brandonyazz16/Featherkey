//! How long you played, a line for every day.
use featherkey::played::*;
use std::time::{Duration, Instant};

#[test]
fn a_line_a_day() {
    let d = |open, playing, songs| Day { open, playing, songs };
    let t = add("", "2026-12-31", &d(3725., 60., 2));
    assert_eq!(t, "2026-12-31  open 1:02:05  playing 0:01:00  songs 2\n");
    let t = add(&(t + "my own note\n"), "2027-01-01", &d(10., 5., 1));
    let t = add(&t, "2027-01-01", &d(50., 5., 1));
    assert_eq!(
        t,
        "2026-12-31  open 1:02:05  playing 0:01:00  songs 2\nmy own note\n2027-01-01  open 0:01:00  playing 0:00:10  songs 2\n"
    );
    assert_eq!(
        show(&t),
        [
            "All  open 1:03:05  playing 0:01:10  songs 4",
            "",
            "2027-01-01  open 0:01:00  playing 0:00:10  songs 2",
            "2026-12-31  open 1:02:05  playing 0:01:00  songs 2",
        ]
    );
    assert!(show("").is_empty());
}

#[test]
fn only_counts_in_front() {
    let file = std::env::temp_dir().join("fk-played").join("played.txt");
    let _ = std::fs::remove_file(&file);
    let t = Instant::now();
    let at = |s: u64| t + Duration::from_secs(s);
    let mut p = Played::default();
    p.tick(at(0), false);
    p.tick(at(10), false);
    p.tick(at(40), true);
    p.away();
    p.tick(at(1000), false);
    p.tick(at(1005), false);
    p.song();
    p.save(file.clone(), "2027-01-01".into());
    // nothing new, so nothing is written twice
    p.save(file.clone(), "2027-01-01".into());
    p.wait();
    let t = std::fs::read_to_string(&file).unwrap();
    assert_eq!(t, "2027-01-01  open 0:00:45  playing 0:00:30  songs 1\n");
}
