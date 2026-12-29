//! The looks of skins: what is saved, and how lanes move together.
use featherkey::store::{Look, Settings};

#[test]
fn untouched_looks_stay_out_of_the_file() {
    let mut s = Settings::default();
    let skin = Look {
        skinned: true,
        ..Look::default()
    };
    for i in 0..300 {
        s.use_look(&format!("skin:{i}:4"), skin.clone())
    }
    s.look.lane = 90.;
    s.look.lane_solid = 0.;
    s.use_look("skin:0:4", skin.clone());
    let v = s.write();
    let l = v["looks"].as_object().unwrap();
    assert_eq!(l.len(), 2, "plain, and the one that was changed: {:?}", l.keys());
    // and the changed one comes back
    let mut t = Settings::default();
    t.read(&v);
    t.use_look("skin:299:4", skin.clone());
    assert_eq!((t.look.lane, t.look.lane_solid), (90., 0.));
    t.use_look("skin:5:4", skin.clone());
    assert_eq!(t.look, skin);
}

#[test]
fn lanes_move_without_resizing_notes() {
    for skinned in [true, false] {
        let mut l = Look {
            skinned,
            ..Look::default()
        };
        let size = |l: &Look| l.lane * if skinned { l.group("notes").size } else { l.note };
        let was = size(&l);
        for lane in [60., 45., 20., 160., 72.] {
            l.space(lane);
            assert!((size(&l) / was - 1.).abs() < 0.01, "{lane}: {} {was}", size(&l));
            assert!((20.0..=160.).contains(&l.lane));
        }
        if skinned {
            assert!((l.lane * l.group("keys").size / was - 1.).abs() < 0.02)
        }
    }
}
