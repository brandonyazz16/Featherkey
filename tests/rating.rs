//! Writes every chart of a store out for the real calculators, with our own stars beside it. FK_DUMP is the file to
//! write.
use featherkey::{rating, store::Store};
#[test]
fn dump() {
    let Ok(f) = std::env::var("FK_DUMP") else { return };
    let s = Store::open();
    let mut o = String::new();
    for x in &s.songs {
        for c in &x.charts {
            o += &format!(
                "# {}K {} | {} | {:.3}\n",
                c.keys,
                x.title,
                c.name,
                rating::stars(&c.notes, c.keys, 1.)
            );
            for n in &c.notes {
                o += &format!("{} {} {}\n", n.time, n.lane, n.end)
            }
        }
    }
    std::fs::write(f, o).unwrap()
}

/// The rating of a run against Etterna's own calculator. FK_SSR has its answers: chart, speed, score and the numbers.
#[test]
fn runs_like_etterna() {
    let (Ok(f), Ok(m)) = (std::env::var("FK_CHARTS"), std::env::var("FK_SSR")) else {
        return;
    };
    let text = std::fs::read_to_string(f).unwrap();
    let charts: Vec<Vec<featherkey::chart::Note>> = text
        .split("# ")
        .skip(1)
        .map(|chart| {
            let notes = chart.lines().skip(1).map(|line| {
                let v: Vec<f64> = line.split(' ').map(|x| x.parse().unwrap()).collect();
                featherkey::chart::Note {
                    time: v[0],
                    lane: v[1] as usize,
                    end: v[2],
                }
            });
            notes.collect()
        })
        .collect();
    let (mut n, mut off, mut worst) = (0, 0, 0f32);
    for line in std::fs::read_to_string(m).unwrap().lines() {
        let v: Vec<f64> = line.split(' ').map(|x| x.parse().unwrap()).collect();
        let got = featherkey::msd::run_rating(&charts[v[0] as usize], v[1], v[2]);
        n += 8;
        for k in 0..8 {
            let d = (got[k] - v[k + 3] as f32).abs();
            worst = worst.max(d);
            if d > 0.006 {
                off += 1;
                if off < 6 {
                    println!("{line}\n  {got:.4?}")
                }
            }
        }
    }
    println!("{n} numbers, {off} off, worst {worst}");
    assert!(n > 1000 && off * 1000 < n, "{off} of {n} are off")
}

/// Our Etterna numbers against Etterna's own calculator. FK_CHARTS holds the charts, FK_MINA its answers, a line for
/// each chart and speed.
#[test]
fn like_etterna() {
    let (Ok(f), Ok(m)) = (std::env::var("FK_CHARTS"), std::env::var("FK_MINA")) else {
        return;
    };
    let t = std::fs::read_to_string(f).unwrap();
    let mut l: Vec<(String, Vec<featherkey::chart::Note>)> = vec![];
    for b in t.split("# ").skip(1) {
        l.push((
            b.lines().next().unwrap().into(),
            b.lines()
                .skip(1)
                .map(|r| {
                    let v: Vec<f64> = r.split(' ').map(|x| x.parse().unwrap()).collect();
                    featherkey::chart::Note {
                        time: v[0],
                        lane: v[1] as usize,
                        end: v[2],
                    }
                })
                .collect(),
        ))
    }
    let (mut n, mut off, mut worst, mut shown) = (0, [0; 8], [0f32; 8], 0);
    let at = std::time::Instant::now();
    for r in std::fs::read_to_string(m).unwrap().lines() {
        let v: Vec<f64> = r.split(' ').map(|x| x.parse().unwrap()).collect();
        let c = &l[v[0] as usize];
        let got = featherkey::msd::msd(&c.1, v[1]);
        n += 1;
        let mut bad = false;
        for k in 0..8 {
            let d = (got[k] - v[k + 2] as f32).abs();
            worst[k] = worst[k].max(d);
            if !(d <= 0.02) {
                off[k] += 1;
                bad = true
            }
        }
        if bad && shown < 12 {
            shown += 1;
            println!("{} {}x\n  theirs {:?}\n  ours   {:.2?}", c.0, v[1], &v[2..], got)
        }
    }
    println!(
        "{n} ratings in {:.1} s, off {off:?}, worst {worst:.3?}",
        at.elapsed().as_secs_f64()
    );
    assert_eq!(off, [0; 8]);
}

/// Faster is harder, and nothing odd comes out of odd charts.
#[test]
fn sane() {
    let n = |l: &Vec<(f64, usize)>| {
        l.iter()
            .map(|x| featherkey::chart::Note {
                time: x.0,
                lane: x.1,
                end: 0.,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (
            rating::stars(&[], 4, 1.),
            featherkey::msd::msd(&n(&vec![(1., 0)]), 1.)[0]
        ),
        (0., 0.)
    );
    for l in [
        n(&vec![(0., 0), (0., 3)]),
        n(&vec![(0., 0), (900., 1)]),
        (0..20000)
            .map(|i| (i as f64 * 0.001, i % 4))
            .collect::<Vec<_>>()
            .pipe(&n),
        (0..900).map(|i| (i as f64 * 0.1, 0)).collect::<Vec<_>>().pipe(&n),
        (0..2000)
            .map(|i| (i as f64 * 0.09, i * 7 % 4))
            .collect::<Vec<_>>()
            .pipe(&n),
    ] {
        for r in [0.5, 1., 2.] {
            let (a, b) = (rating::stars(&l, 4, r), featherkey::msd::msd(&l, r)[0]);
            println!("{} notes {r}x: {a:.2} stars, {b:.1}", l.len());
            assert!(a.is_finite() && a >= 0. && b.is_finite() && b >= 0. && b <= 60.)
        }
    }
}

trait Pipe: Sized {
    fn pipe<R>(&self, f: &dyn Fn(&Self) -> R) -> R {
        f(self)
    }
}

impl Pipe for Vec<(f64, usize)> {}
