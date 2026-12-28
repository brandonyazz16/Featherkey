//! Turns every skin into one for osu!, Quaver and Etterna and opens it again. FK_SKIN_HOME needs skins in it,
//! FK_SKIN_OUT keeps the files.
use featherkey::{
    forge::{self, To},
    skin::{self, Skin},
    store::Store,
};
#[test]
fn every_skin_for_every_game() {
    let Ok(h) = std::env::var("FK_SKIN_HOME") else { return };
    let d = std::env::var("FK_SKIN_OUT")
        .map(std::path::PathBuf::from)
        .unwrap_or(std::env::temp_dir().join("fk-forge"));
    let _ = std::fs::remove_dir_all(&d);
    for (game, end) in [(To::Osu, "osk"), (To::Quaver, "qs"), (To::Etterna, "zip")] {
        std::env::set_var("FEATHERKEY_HOME", &h);
        let s = Store::open();
        let d = d.join(end);
        std::fs::create_dir_all(&d).unwrap();
        let mut l = vec![];
        for (i, k) in s.skins.iter().enumerate() {
            let at = std::time::Instant::now();
            let f = d.join(format!("{i:02}.{end}"));
            forge::export(&s, k, game, &f).unwrap_or_else(|e| panic!("{}: {e}", k.name));
            println!(
                "{game:?} {} {:.1} s, {:.1} MB",
                k.name,
                at.elapsed().as_secs_f64(),
                std::fs::metadata(&f).unwrap().len() as f64 / 1e6
            );
            if game == To::Osu {
                rules(&f, &k.name)
            }
            l.push(f)
        }
        std::env::set_var("FEATHERKEY_HOME", d.join("home"));
        let mut b = Store::open();
        println!("{}", b.take(&l, &mut |_| {}).unwrap());
        assert_eq!(
            b.skins.len(),
            s.skins.len(),
            "{:?}",
            b.skins.iter().map(|x| &x.name).collect::<Vec<_>>()
        );
        for (i, k) in s.skins.iter().enumerate() {
            let n = b
                .skins
                .iter()
                .find(|x| x.name == format!("{i:02}"))
                .or_else(|| {
                    b.skins
                        .iter()
                        .find(|x| x.name == k.name || x.name == featherkey::export::file_safe(&k.name))
                })
                .unwrap_or_else(|| {
                    panic!(
                        "{} is gone: {:?}",
                        k.name,
                        b.skins.iter().map(|x| &x.name).collect::<Vec<_>>()
                    )
                });
            for keys in if game == To::Osu { vec![4, 5, 6] } else { vec![4] } {
                let (x, y) = (
                    skin::prepare(k, keys, &s.settings.look_of(&format!("{}:{keys}", k.id), k.look(keys))),
                    skin::prepare(n, keys, &n.look(keys)),
                );
                for c in 0..keys {
                    let seen = |r: &skin::Ready, p: &skin::Part| {
                        p.has().map_or(false, |l| {
                            !l[0].blank
                                && r.images[l[0].texture as usize].levels[0]
                                    .chunks_exact(4)
                                    .any(|q| q[3] > 30)
                        })
                    };
                    for (what, a, b) in [
                        ("note", &x.note[c][0], &y.note[c][0]),
                        ("key", &x.receptors[c], &y.receptors[c]),
                        ("body", &x.body[c], &y.body[c]),
                        ("tail", &x.tail[c], &y.tail[c]),
                    ] {
                        if a.has().is_some() {
                            assert_eq!(seen(&x, a), seen(&y, b), "{game:?} {} {what} {c} of {keys}", k.name)
                        }
                    }
                }
            }
        }
    }
    let _: Vec<Skin> = vec![];
}

/// What osu! refuses: broken numbers, pictures that aren't there, and numbered pictures where it wants a single one.
fn rules(f: &std::path::Path, who: &str) {
    use std::io::Read;
    let mut z = zip::ZipArchive::new(std::fs::File::open(f).unwrap()).unwrap();
    let have: Vec<String> = z.file_names().map(|x| x.to_lowercase()).collect();
    let mut t = String::new();
    z.by_name("skin.ini").unwrap().read_to_string(&mut t).unwrap();
    let mut part = String::new();
    for l in t.lines() {
        if l.starts_with('[') {
            part = l.into()
        }
        let Some((k, v)) = l.split_once(": ") else { continue };
        if [
            "HitPosition",
            "LightPosition",
            "ScorePosition",
            "ComboPosition",
            "ComboOverlap",
            "ScoreOverlap",
            "ColumnStart",
            "KeysUnderNotes",
            "UpsideDown",
            "NoteBodyStyle",
        ]
        .contains(&k)
        {
            assert!(v.parse::<i32>().is_ok(), "{who}: {l}")
        }
        if [
            "ColumnWidth",
            "ColumnSpacing",
            "LightingNWidth",
            "LightingLWidth",
            "WidthForNoteHeightScale",
        ]
        .contains(&k)
        {
            assert!(
                v.split(',').all(|x| x.parse::<f32>().is_ok_and(|x| x >= 0.)),
                "{who}: {l}"
            )
        }
        if let Some(n) = v.strip_prefix("fk\\").filter(|_| part == "[Mania]") {
            let n = format!("fk/{}", n.to_lowercase());
            let one = have.iter().any(|x| {
                [".png", "@2x.png", ".jpg", "@2x.jpg", ".jpeg", "@2x.jpeg"]
                    .iter()
                    .any(|e| *x == format!("{n}{e}"))
            });
            let many = have.iter().any(|x| x.starts_with(&format!("{n}-0")));
            let still = k.starts_with("KeyImage") || matches!(k, "StageLeft" | "StageRight" | "StageHint");
            assert!(one || (many && !still), "{who}: osu! can't find {l}")
        }
    }
}
