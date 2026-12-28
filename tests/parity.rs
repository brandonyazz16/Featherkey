//! The site and the app must judge exactly alike. FK_PARITY points at runs recorded on the site.
use featherkey::{chart, game::*};
#[test]
fn same_as_the_site() {
    let Ok(p) = std::env::var("FK_PARITY") else { return };
    let song = chart::parse(&std::fs::read_to_string(std::env::var("FK_PARITY_SONG").unwrap()).unwrap());
    let l: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut n = 0;
    for o in l.as_array().unwrap() {
        let mut m = Mods::default();
        for k in o["mods"].as_array().unwrap() {
            m.set(k.as_str().unwrap(), true)
        }
        let mut r = Run::new(
            &song,
            &song.charts[o["chart"].as_u64().unwrap() as usize],
            false,
            o["rate"].as_f64().unwrap(),
            o["judge"].as_u64().unwrap() as usize,
            o["rel"].as_bool().unwrap(),
            m,
            1,
            &Extras::default(),
        );
        let ev = o["ev"].as_array().unwrap();
        let (mut i, mut k) = (0, 0);
        while r.failed.is_none() {
            let t = -1. + k as f64 / 60.;
            k += 1;
            if t >= r.end + 1.5 {
                break;
            }
            while i < ev.len() && ev[i][0].as_f64().unwrap() <= t {
                let (a, c) = (ev[i][0].as_f64().unwrap(), ev[i][2].as_u64().unwrap() as usize);
                if ev[i][1] == 1 {
                    r.press(c, a)
                } else {
                    r.release(c, a)
                }
                i += 1
            }
            r.update(t)
        }
        let want: Vec<u32> = o["counts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap() as u32)
            .collect();
        let who = format!(
            "run {n}: judge {} rel {} rate {} {:?}",
            o["judge"], o["rel"], o["rate"], o["mods"]
        );
        assert_eq!(r.counts.to_vec(), want, "{who}");
        assert!((r.points - o["pts"].as_f64().unwrap()).abs() < 1e-6, "{who} points");
        assert_eq!(r.drops as u64, o["drops"].as_u64().unwrap(), "{who}");
        assert_eq!(r.best_combo as u64, o["max"].as_u64().unwrap(), "{who}");
        assert_eq!(r.hits.len() as u64, o["hits"].as_u64().unwrap());
        assert_eq!(r.tails.len() as u64, o["tails"].as_u64().unwrap());
        assert_eq!(r.failed.is_some(), !o["failed"].is_null());
        n += 1;
    }
    println!("{n} runs identical");
}
