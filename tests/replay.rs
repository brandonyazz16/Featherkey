//! A replay ends up with the same judgments as the run, however many frames there are, also after saving it. Runs
//! from before the keys were saved come close.
use featherkey::{
    chart::{Chart, Note, Tempo},
    game::{Extras, Mods, Run},
    replay::{Act, Replay},
    store::{Record, Store},
};

#[test]
fn it_goes_the_same_way() {
    let home = std::env::temp_dir().join("fk-replay");
    let _ = std::fs::remove_dir_all(&home);
    std::env::set_var("FEATHERKEY_HOME", &home);
    let mut seed = 99u64;
    let mut any = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut notes = vec![];
    for i in 0..500 {
        for lane in 0..4 {
            if any() < 0.35 {
                let time = 1. + i as f64 * 0.16;
                let hold = any() < 0.2 && i % 4 == 0;
                let free = !notes
                    .iter()
                    .any(|n: &Note| n.lane == lane && n.end > 0. && n.end + 0.1 > time);
                if free {
                    let end = if hold { time + 0.3 } else { 0. };
                    notes.push(Note { time, lane, end })
                }
            }
        }
    }
    let mut song = featherkey::chart::Song::clone(&Store::open().songs[0]);
    song.tempo = vec![Tempo {
        at: 0.,
        beat: 0.,
        bpm: 150.,
    }];
    song.charts = vec![Chart {
        name: "Test".into(),
        keys: 4,
        notes,
        ..Default::default()
    }];
    let mut date = 0.;
    for (releases, random, rate, pause) in [
        (false, false, 1., false),
        (false, true, 1.3, false),
        (true, false, 0.8, false),
        (true, true, 1.5, true),
        (false, false, 1., true),
    ] {
        let mods = Mods {
            random,
            ..Default::default()
        };
        let new = |of: Option<&Record>| {
            let seed = of.map_or(4321, |r| r.seed);
            Run::new(
                &song,
                &song.charts[0],
                false,
                rate,
                4,
                releases,
                mods,
                seed,
                &Extras::default(),
            )
        };
        // someone who is off by a bit, misses some, lets go early sometimes and hits keys for nothing
        let mut run = new(None);
        let mut plan = vec![];
        for (lane, notes) in run.lanes.iter().enumerate() {
            for note in notes {
                if any() < 0.05 {
                    continue;
                }
                let at = note.time + (any() - 0.5) * 0.12 * rate;
                let end = if note.end > 0. {
                    note.end - if any() < 0.2 { 0.2 } else { (any() - 0.5) * 0.08 }
                } else {
                    at + 0.05
                };
                plan.push((at, Act::Press(lane as u8)));
                plan.push((end.max(at + 0.01), Act::Release(lane as u8)));
                if any() < 0.03 {
                    plan.push((at + 0.055, Act::Press(lane as u8)));
                    plan.push((at + 0.065, Act::Release(lane as u8)))
                }
            }
        }
        if pause {
            plan.push((20., Act::Pause))
        }
        plan.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut now, mut next) = (-2., 0);
        while now < run.end + 1.3 * rate {
            while next < plan.len() && plan[next].0 <= now {
                run.play(plan[next].1, plan[next].0);
                next += 1
            }
            run.update(now);
            now += 0.001
        }
        date += 1000.;
        let kept = Record::of(&run, date);
        let mut store = Store::open();
        store.finish(0, 0, &kept);
        let line = store.past().last().unwrap().clone();
        let saved = Store::open().past_run(&line).unwrap();
        assert_eq!((saved.keys.len(), saved.seed), (plan.len(), 4321));
        let watch = |of: &Record, step: f64| {
            let mut run = new(Some(of));
            let mut replay = Replay::new(of.clone());
            replay.rewind(&run);
            let mut now = -2.;
            while !replay.over(&run, now) {
                replay.go(&mut run, now);
                now += step
            }
            run
        };
        for step in [0.002, 1. / 60.] {
            let again = watch(&saved, step);
            println!(
                "{releases} {random} {rate} {pause} {step}: {:?} {:?}",
                run.counts, again.counts
            );
            assert_eq!((again.counts, again.drops), (run.counts, run.drops));
            assert_eq!(again.osu_counts, run.osu_counts);
            assert!((again.wife() - run.wife()).abs() < 0.01);
        }
        let old = Record {
            keys: vec![],
            seed: 0,
            ..saved.clone()
        };
        assert_eq!((saved.osu_counts, saved.od), (run.osu_counts, Some(run.od)));
        // the menu shows osu!'s judgments for old runs by going through them again
        let mut whole = new(Some(&saved));
        Replay::finish(saved, &mut whole);
        assert_eq!(whole.osu_counts, run.osu_counts);
        let mut whole = new(Some(&old));
        Replay::finish(old.clone(), &mut whole);
        println!("  osu {:?} {:?}", run.osu_counts, whole.osu_counts);
        let again = watch(&old, 0.005);
        println!(
            "  without keys: {:?}, drops {} {}",
            again.counts, run.drops, again.drops
        );
        let far: i32 = (0..6)
            .map(|i| (again.counts[i] as i32 - run.counts[i] as i32).abs())
            .sum();
        assert!(far <= run.judged as i32 / 50, "{far} of {}", run.judged);
    }
}
