//! Every finished run keeps its details, also when an old best without any is in the way, and they are still there
//! after a restart.
use featherkey::store::{Record, Store};
#[test]
fn details_are_kept() {
    let d = std::env::temp_dir().join("fk-scores");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::env::set_var("FEATHERKEY_HOME", &d);
    let run = |p: f64| Record {
        at: p,
        wife: p,
        rate: 1.,
        judge: 4,
        counts: [3, 0, 0, 0, 0, 1],
        hits: vec![(1., Some(0.004)), (2., None)],
        end: 10.,
        ..Default::default()
    };
    let mut s = Store::open();
    let k = Store::key(&s.songs[0], 0);
    s.settings.best.insert(format!("{k}|1|4"), 99.);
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
        let b = t.run(&format!("{k}|best")).cloned().expect("details");
        assert_eq!(b.wife, want);
        assert_eq!((b.counts, b.hits.len()), ([3, 0, 0, 0, 0, 1], 2));
        assert_eq!(t.run(&format!("{k}|last")).unwrap().wife, p);
        s = t
    }
}

/// A plain second version of osu!mania's rules, written from the wiki, against the game's own count.
#[test]
fn osu_accuracy() {
    use featherkey::{
        chart::{Chart, Note, Song, Tempo},
        game::*,
    };
    let (mut seed, mut runs) = (7u64, 0);
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for od in [0., 5., 7.3, 8., 10.] {
        for rel in [false, true] {
            for rate in [1., 1.5] {
                for judge in [4, 7] {
                    let notes: Vec<Note> = (0..400)
                        .map(|i| {
                            let t = 2. + i as f64 * 3.;
                            Note {
                                time: t,
                                lane: i % 4,
                                end: if i % 3 == 0 { t + 0.5 * rate } else { 0. },
                            }
                        })
                        .collect();
                    let c = Chart {
                        keys: 4,
                        name: "x".into(),
                        notes: notes.clone(),
                        tempo: None,
                        editable: false,
                    };
                    let s = Song {
                        tempo: vec![Tempo {
                            at: 0.,
                            bpm: 60.,
                            beat: 0.,
                        }],
                        ..Default::default()
                    };
                    let mut r = Run::new(
                        &s,
                        &c,
                        false,
                        rate,
                        judge,
                        rel,
                        Mods::default(),
                        1,
                        &Extras {
                            od: Some(od),
                            ..Default::default()
                        },
                    );
                    let w = [16., 64. - 3. * od, 97. - 3. * od, 127. - 3. * od, 151. - 3. * od].map(|x: f64| x.floor());
                    let (mut pts, mut rainbow) = (0., 0);
                    for n in &notes {
                        let miss = rnd() < 0.05;
                        let h = ((rnd() - 0.5) * 320.).trunc() + 0.2;
                        let e = h.abs().round();
                        let one = if miss {
                            0.
                        } else if e <= w[1] {
                            300.
                        } else if e <= w[2] {
                            200.
                        } else if e <= w[3] {
                            100.
                        } else if h < 0. && e <= w[4] {
                            50.
                        } else {
                            0.
                        };
                        r.update(n.time - 0.4 * rate);
                        if miss {
                            r.update(n.time + n.end.max(0.) - if n.end > 0. { n.time } else { 0. } + 0.4 * rate);
                            continue;
                        }
                        r.press(n.lane, n.time + h / 1000. * rate);
                        if n.end == 0. {
                            pts += one;
                            rainbow += (e <= 16.) as u32;
                            r.update(n.time + 0.2 * rate);
                            r.release(n.lane, n.time + 0.2 * rate);
                            continue;
                        }
                        r.update(n.time + 0.2 * rate);
                        if !rel {
                            if rnd() < 0.2 {
                                r.release(n.lane, n.time + 0.2 * rate);
                                r.update(n.time + 0.47 * rate)
                            } else {
                                pts += one;
                                rainbow += (e <= 16.) as u32;
                                r.update(n.end + 0.01);
                                r.release(n.lane, n.end + 0.02)
                            }
                            continue;
                        }
                        let d = ((rnd() - 0.5) * 300.).trunc() + 0.2;
                        let t = d.abs().round();
                        r.update(n.end + d.min(0.) / 1000. * rate);
                        r.release(n.lane, n.end + d / 1000. * rate);
                        let b = e + t;
                        rainbow += (!(d < 0. && t > w[4]) && e <= 16. * 1.2 && b <= 16. * 2.4) as u32;
                        pts += if d < 0. && t > w[4] {
                            0.
                        } else if e <= 16. * 1.2 && b <= 16. * 2.4 || e <= w[1] * 1.1 && b <= w[1] * 2.2 {
                            300.
                        } else if e <= w[2] && b <= w[2] * 2. {
                            200.
                        } else if e <= w[3] && b <= w[3] * 2. {
                            100.
                        } else {
                            50.
                        };
                    }
                    r.update(1500.);
                    let want = pts / (400. * 300.) * 100.;
                    assert!(
                        (r.osu() - want).abs() < 1e-6,
                        "od {od} rel {rel} rate {rate} judge {judge}: {} should be {want}",
                        r.osu()
                    );
                    assert_eq!((r.osu_counts[0], r.osu_counts.iter().sum::<u32>()), (rainbow, 400));
                    runs += 1;
                }
            }
        }
    }
    println!("{runs} runs the same");
}

/// The graph in the menu against counting by hand.
#[test]
fn graph_counts_right() {
    let s = Store::open();
    let c = &s.songs[0].charts[0];
    let len = 79.;
    assert!(c.notes.windows(2).all(|w| w[0].time <= w[1].time));
    for rate in [0.5, 1., 1.6] {
        let l = c.busy(len, 300, rate);
        for (i, v) in l.iter().enumerate() {
            let t = (i as f64 + 0.5) / 300. * len;
            assert_eq!(
                *v as usize,
                c.notes
                    .iter()
                    .filter(|n| n.time >= t - rate / 2. && n.time < t + rate / 2.)
                    .count()
            )
        }
    }
}
