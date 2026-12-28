//! The beat finder against songs whose tempo is known. FK_HOME points at a folder with songs in it.
use featherkey::{app::find_beat, audio, store::Store};
#[test]
fn beats() {
    let Ok(h) = std::env::var("FK_HOME") else { return };
    std::env::set_var("FEATHERKEY_HOME", &h);
    let s = Store::open();
    let (mut ok, mut half, mut all) = (0, 0, 0);
    for q in s
        .songs
        .iter()
        .filter(|q| q.tempo.len() == 1 && q.id.starts_with("own"))
        .take(30)
    {
        let Ok(b) = std::fs::read(s.song_dir(&q.id).join("audio")) else {
            continue;
        };
        let Ok(p) = audio::decode(b) else { continue };
        let (bpm, first) = find_beat(&p);
        let t = &q.tempo[0];
        all += 1;
        let r = bpm / t.bpm;
        if (r - 1.).abs() < 0.0005 {
            ok += 1
        } else if [0.5, 2.].iter().any(|k| (r / k - 1.).abs() < 0.0005) {
            half += 1
        }
        let l = 60. / t.bpm / 4.;
        let off = ((first - t.at) / l + 0.5).rem_euclid(1.) - 0.5;
        println!("{} real {} found {} off {:.1} ms", q.title, t.bpm, bpm, off * l * 1000.)
    }
    println!("{all} songs: {ok} exact, {half} half or double, the rest wrong");
}
