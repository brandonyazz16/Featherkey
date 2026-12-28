//! The pack, imported by us, against the same pack imported by the site (from its backup).
use featherkey::{chart, store::Store};
use std::io::Read;
#[test]
fn songs_like_the_site() {
    let (Ok(pack), Ok(b)) = (std::env::var("FK_PACK"), std::env::var("FK_BACKUP")) else {
        return;
    };
    let d = std::env::temp_dir().join("fk-import");
    let _ = std::fs::remove_dir_all(&d);
    std::env::set_var("FEATHERKEY_HOME", &d);
    let mut s = Store::open();
    let t = std::time::Instant::now();
    println!(
        "{} ({:.1} s)",
        s.take(&[pack.clone().into()], &mut |_| {}).unwrap(),
        t.elapsed().as_secs_f64()
    );
    println!("again: {}", s.take(&[pack.into()], &mut |_| {}).unwrap());
    println!("{:?}", s.all_folders());
    let mut z = zip::ZipArchive::new(std::fs::File::open(b).unwrap()).unwrap();
    let mut get = |n: &str| {
        let mut v = vec![];
        z.by_name(n).unwrap().read_to_end(&mut v).unwrap();
        v
    };
    let book: serde_json::Value = serde_json::from_slice(&get("featherkey.json")).unwrap();
    let (mut n, mut bad) = (0, 0);
    let s = Store::open();
    for r in book["songs"].as_array().unwrap() {
        if r["base"].is_string() {
            continue;
        }
        let want = String::from_utf8(get(r["text"].as_str().unwrap())).unwrap();
        let w = chart::parse(&want);
        let Some(m) = s.songs.iter().find(|x| x.title == w.title) else {
            bad += 1;
            println!("missing {}", w.title);
            continue;
        };
        let got = chart::write(m, false);
        n += w.charts.len();
        if got.trim() != want.trim() {
            bad += 1;
            let (a, b): (Vec<_>, Vec<_>) = (want.lines().collect(), got.lines().collect());
            let i = a.iter().zip(&b).position(|x| x.0 != x.1);
            println!(
                "{}: {} / {} lines, first difference {:?}",
                w.title,
                a.len(),
                b.len(),
                i.map(|i| (a[i], b[i]))
            )
        } else if m.audio.as_ref().map(|a| std::fs::metadata(a).unwrap().len())
            != Some(get(r["audio"].as_str().unwrap()).len() as u64)
        {
            bad += 1;
            println!("audio {}", w.title)
        }
    }
    println!("{n} charts compared, {bad} songs different");
    assert_eq!(bad, 0);
}

#[test]
fn readers_like_the_site() {
    let Ok(d) = std::env::var("FK_CORPUS") else { return };
    let load =
        |n: &str| -> serde_json::Value { serde_json::from_slice(&std::fs::read(format!("{d}/{n}")).unwrap()).unwrap() };
    let (a, b) = (load("in.json"), load("out.json"));
    let (mut n, mut bad) = (0, 0);
    let f = |v: &serde_json::Value| v.as_f64().unwrap_or(if v.is_null() { 0. } else { f64::NAN });
    let eq = |a: f64, b: f64| (a - b).abs() < 1e-7 || (a.is_nan() && b.is_nan());
    for (name, t) in a.as_object().unwrap() {
        let got = featherkey::import::read(name, t.as_str().unwrap().trim_start_matches('\u{feff}'));
        let w = &b[name];
        let mut why = String::new();
        let s = |k: &str| w[k].as_str().unwrap_or("").to_string();
        let c = w["charts"].as_array().unwrap();
        if c.len() != got.charts.len() {
            why = format!("{} charts, not {}", got.charts.len(), c.len())
        } else if !c.is_empty()
            && (featherkey::import::clean(&s("title")) != featherkey::import::clean(&got.title)
                || s("audio") != got.audio)
        {
            why = format!(
                "title {:?} {:?} audio {:?} {:?}",
                s("title"),
                got.title,
                s("audio"),
                got.audio
            )
        }
        for (x, y) in c.iter().zip(&got.charts) {
            n += 1;
            let l = |k: &str| x[k].as_array().cloned().unwrap_or_default();
            if x["name"] != y.name.as_str() || x["keys"] != y.keys {
                why = format!("name {} {:?}", x["name"], y.name)
            }
            let (p, q) = (l("notes"), &y.notes);
            if p.len() != q.len()
                || p.iter()
                    .zip(q)
                    .any(|(a, b)| !eq(f(&a["t"]), b.0) || f(&a["c"]) != b.1 as f64 || !eq(f(&a["e"]), b.2))
            {
                why = format!(
                    "notes {} {} {:?}",
                    p.len(),
                    q.len(),
                    p.iter()
                        .zip(q)
                        .find(|(a, b)| !eq(f(&a["t"]), b.0) || f(&a["c"]) != b.1 as f64 || !eq(f(&a["e"]), b.2))
                )
            }
            let p = l("bpm");
            if p.len() != y.bpm.len()
                || p.iter()
                    .zip(&y.bpm)
                    .any(|(a, b)| !eq(f(&a[0]), b.at) || !eq(f(&a[1]), b.bpm) || !eq(f(&a[2]), b.beat))
            {
                why = format!("tempo {p:?} {:?}", y.bpm)
            }
            let p = l("sv");
            if p.len() != y.sv.len()
                || p.iter()
                    .zip(&y.sv)
                    .any(|(a, b)| !eq(f(&a[0]), b.0) || !eq(f(&a[1]), b.1))
            {
                why = format!("sv {p:?} {:?}", y.sv)
            }
            let p = l("mines");
            if p.len() != y.mines.len()
                || p.iter()
                    .zip(&y.mines)
                    .any(|(a, b)| !eq(f(&a["t"]), b.0) || f(&a["c"]) != b.1 as f64)
            {
                why = format!("mines {} {}", p.len(), y.mines.len())
            }
        }
        if !why.is_empty() {
            bad += 1;
            if bad < 14 {
                println!("{name}: {}", why.chars().take(500).collect::<String>())
            }
        }
    }
    println!("{n} charts, {bad} files different");
    assert_eq!(bad, 0);
}
