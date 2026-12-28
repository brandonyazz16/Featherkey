//! Compares what we read from skins with what the site reads from the same skins. FK_SKINS is a backup .zip,
//! FK_SKIN_REF the site's answers.
use featherkey::{
    skin::*,
    store::{Look, Store},
};
use serde_json::Value;
#[test]
fn same_as_the_site() {
    let (Ok(z), Ok(r)) = (std::env::var("FK_SKINS"), std::env::var("FK_SKIN_REF")) else {
        return;
    };
    let d = std::env::temp_dir().join("fk-skins");
    let _ = std::fs::remove_dir_all(&d);
    std::env::set_var("FEATHERKEY_HOME", &d);
    let mut st = Store::open();
    println!(
        "{}",
        st.take(&z.split(';').map(|x| x.into()).collect::<Vec<_>>(), &mut |_| {})
            .unwrap()
    );
    let want: Value = serde_json::from_slice(&std::fs::read(r).unwrap()).unwrap();
    let mut bad = 0;
    let mut n = 0;
    let mut say = |t: String| {
        bad += 1;
        if bad < 60 {
            println!("{t}")
        }
    };
    for (id, by) in want.as_object().unwrap() {
        let Some(sk) = st.skins.iter().find(|s| s.id == *id) else {
            say(format!("no skin {id}"));
            continue;
        };
        for (k, w) in by.as_object().unwrap() {
            let k: usize = k.parse().unwrap();
            let got = sk.slots(k);
            for (s, v) in w["slots"].as_object().unwrap() {
                n += 1;
                let g = got.get(s).unwrap_or(&Slot::Missing);
                let same = match (v, g) {
                    (Value::Null, Slot::Missing) | (Value::Number(_), Slot::Empty) => true,
                    (Value::Array(l), Slot::Has(q)) => {
                        l.len() == q.len()
                            && l.iter().zip(q).all(|(a, b)| {
                                let a = Spec::parse(a.as_str().unwrap());
                                a.file == b.file
                                    && a.piece == b.piece
                                    && a.rows == b.rows
                                    && a.cols == b.cols
                                    && a.turn == b.turn
                                    && (a.w - b.w).abs() < 1e-6
                                    && (a.h - b.h).abs() < 1e-6
                            })
                    }
                    _ => false,
                };
                if !same {
                    say(format!(
                        "{id} {k}K {s}\n   site {}\n   app  {:?}",
                        v.to_string().chars().take(200).collect::<String>(),
                        g
                    )
                    .chars()
                    .take(500)
                    .collect())
                }
            }
            for s in got.keys() {
                if w["slots"].get(s).is_none() {
                    say(format!("{id} {k}K extra {s}"))
                }
            }
            let a = sk.look(k).write();
            let b = &w["ui"];
            // the site measured Quaver's skins on the wrong screen
            let sizes = sk.kind != Kind::Quaver;
            for q in ["lanes", "line", "up", "bg", "combo", "judge", "error", "score"] {
                let close = |a: &Value, b: &Value| match (a.as_f64(), b.as_f64()) {
                    (Some(a), Some(b)) => (a - b).abs() < 1e-4,
                    _ => a == b,
                };
                let same = if a[q].is_object() {
                    b[q].as_object().unwrap().iter().all(|(x, y)| close(&a[q][x], y))
                } else {
                    close(&a[q], &b[q])
                };
                if !same && sizes {
                    say(format!("{id} {k}K look {q}: site {} app {}", b[q], a[q]))
                }
            }
            let (a, b) = (sk.setup(k), &w["setup"]);
            for (q, v) in [
                ("w", a.column),
                ("sp", a.spacing),
                ("ref", a.note_scale_width),
                ("hp", a.hit_line),
                ("lp", a.light_line),
                ("fw", a.flash_width),
                ("bga", a.back_alpha),
                ("body", a.body as f32),
                ("cap", a.cap),
                ("hpo", a.hit_offset),
                ("lo", a.light_offset),
                ("jh", a.judge_height),
            ] {
                if let Some(x) = b[q].as_f64() {
                    if sizes && (x - v as f64).abs() > 1e-3 {
                        say(format!("{id} {k}K {q}: site {x} app {v}"))
                    }
                }
            }
            for (q, v) in [("under", a.keys_under_notes), ("tailFlip", a.flip)] {
                if b[q].as_bool().map_or(false, |x| x != v) {
                    say(format!("{id} {k}K {q}: app {v}"))
                }
            }
            let t = std::time::Instant::now();
            let p = prepare(
                sk,
                k,
                &Look {
                    skinned: true,
                    ..Look::default()
                },
            );
            if k == 4 {
                println!(
                    "{:>6.0} ms {:>4} pictures {:>6.1} MB  {id}",
                    t.elapsed().as_secs_f64() * 1000.,
                    p.images.len(),
                    p.images
                        .iter()
                        .map(|i| i.levels.iter().map(|l| l.len()).sum::<usize>())
                        .sum::<usize>() as f64
                        / 1e6
                )
            }
            let chk = |name: String, g: &Part| -> Option<String> {
                let w = &w["p"][&name];
                match (w, g) {
                    (Value::Null, Slot::Missing) | (Value::Number(_), Slot::Empty) => None,
                    (Value::Array(l), Slot::Has(q)) => {
                        let f = |i: usize| l[i].as_f64().unwrap_or(0.);
                        let b: Vec<f64> = l[4]
                            .as_array()
                            .map_or(vec![0.; 4], |x| x.iter().map(|y| y.as_f64().unwrap_or(0.)).collect());
                        let q0 = &q[0];
                        let ok = f(0) as usize == q.len()
                            && (f(1) - q0.width as f64).abs() < 0.01
                            && (f(2) - q0.height as f64).abs() < 0.01
                            && (q0.blank || (0..4).all(|i| (b[i] - q0.bounds[i] as f64).abs() < 0.02))
                            && l[5].as_bool().unwrap_or(false) == (q0.clear && !q0.blank);
                        (!ok).then(|| format!("{id} {k}K picture {name}: site {w} app {} {:?}", q.len(), q0))
                    }
                    _ => Some(
                        format!("{id} {k}K picture {name}: site {w} app {g:?}")
                            .chars()
                            .take(300)
                            .collect(),
                    ),
                }
            };
            for c in 0..k {
                for (s, l) in [
                    ("body", &p.body),
                    ("tail", &p.tail),
                    ("key", &p.receptors),
                    ("keyd", &p.receptors_down),
                ] {
                    if let Some(t) = chk(format!("{s}{c}"), &l[c]) {
                        say(t)
                    }
                }
                for (s, l) in [("note", &p.note), ("head", &p.head)] {
                    if let Some(t) = chk(format!("{s}{c}"), &l[c][0]) {
                        say(t)
                    }
                }
            }
            for (s, g) in [
                ("left", &p.left),
                ("right", &p.right),
                ("hint", &p.hint),
                ("light", &p.light),
                ("bottom", &p.bottom),
                ("flashn", &p.flash_note),
                ("flashl", &p.flash_hold),
            ] {
                if let Some(t) = chk(s.into(), g) {
                    say(t)
                }
            }
            for i in 0..10 {
                for (s, l) in [("combo", &p.combo), ("score", &p.score)] {
                    if let Some(t) = chk(format!("{s}{i}"), &l[i]) {
                        say(t)
                    }
                }
            }
            if p.snaps != b["snaps"].as_bool().unwrap_or(false) {
                say(format!("{id} {k}K snaps {}", p.snaps))
            }
        }
    }
    println!("{n} parts compared, {bad} different");
    assert_eq!(bad, 0);
}
