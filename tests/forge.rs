//! Turns every skin into an osu! skin and opens it again. FK_HOME needs skins in it.
use featherkey::{
    forge,
    skin::{self, Skin},
    store::Store,
};
#[test]
fn every_skin_for_osu() {
    let Ok(h) = std::env::var("FK_SKIN_HOME") else { return };
    std::env::set_var("FEATHERKEY_HOME", &h);
    let s = Store::open();
    let d = std::env::temp_dir().join("fk-forge");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut l = vec![];
    for (i, k) in s.skins.iter().enumerate() {
        let at = std::time::Instant::now();
        let f = d.join(format!("{i:02}.osk"));
        forge::for_osu(&s, k, &f).unwrap_or_else(|e| panic!("{}: {e}", k.name));
        println!(
            "{} {:.1} s, {:.1} MB",
            k.name,
            at.elapsed().as_secs_f64(),
            std::fs::metadata(&f).unwrap().len() as f64 / 1e6
        );
        l.push(f)
    }
    std::env::set_var("FEATHERKEY_HOME", d.join("home"));
    let mut b = Store::open();
    println!("{}", b.take(&l, &mut |_| {}).unwrap());
    assert_eq!(b.skins.len(), s.skins.len());
    for (i, k) in s.skins.iter().enumerate() {
        let n = b.skins.iter().find(|x| x.name == format!("{i:02}")).unwrap();
        for keys in [4, 5, 6] {
            let (x, y) = (
                skin::prepare(k, keys, &s.set.look_of(&format!("{}:{keys}", k.id), k.look(keys))),
                skin::prepare(n, keys, &n.look(keys)),
            );
            for c in 0..keys {
                assert_eq!(
                    x.note[c][0].has().is_some(),
                    y.note[c][0].has().is_some(),
                    "{} note {c}",
                    k.name
                );
                assert_eq!(x.key[c].has().is_some(), y.key[c].has().is_some(), "{} key {c}", k.name);
                let seen = |r: &skin::Ready, p: &skin::Part| {
                    p.has().map_or(true, |l| {
                        l[0].blank || r.images[l[0].tex as usize].levels[0].chunks_exact(4).any(|q| q[3] > 30)
                    })
                };
                assert!(
                    seen(&x, &x.key[c]) == seen(&y, &y.key[c]),
                    "{} key {c} is empty",
                    k.name
                );
                assert!(
                    seen(&x, &x.note[c][0]) == seen(&y, &y.note[c][0]),
                    "{} note {c} is empty",
                    k.name
                );
                assert_eq!(
                    x.body[c].has().is_some(),
                    y.body[c].has().is_some(),
                    "{} body {c}",
                    k.name
                )
            }
        }
    }
    let _: Vec<Skin> = vec![];
}
