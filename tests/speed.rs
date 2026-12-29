//! How long the processor needs to lay out one frame of a busy chart.
use featherkey::{
    field,
    game::{Extras, Mods, Run},
    gfx::Pen,
    store::Store,
};
#[test]
fn frame_time() {
    std::env::set_var("FEATHERKEY_HOME", "/tmp/fkspeed");
    let s = Store::open();
    let q = &s.songs[0];
    let c = &q.charts[0];
    let mut r = Run::new(q, c, true, 1., 4, false, Mods::default(), 7, &Extras::default());
    let mut t = r.start;
    while t < 20. {
        r.update(t);
        t += 0.001
    }
    let look = &s.settings.look;
    let f = field::Frame {
        run: &r,
        look,
        skin: None,
        even: true,
        line_up: true,
        speed: 24.,
        mine: 0,
        hitboxes: false,
        note_shape: 0,
        keys: None,
        mini: false,
        edit: false,
        boxes: None,
        game: None,
    };
    let mut p = Pen::blank(1920, 1080);
    field::draw(&mut p, &f, 1920., 1080.);
    let sum = p.list().iter().enumerate().fold(0u64, |a, (i, v)| {
        a.wrapping_mul(31).wrapping_add(v.to_bits() as u64 + i as u64)
    });
    let n = 30000;
    let at = std::time::Instant::now();
    for _ in 0..n {
        p.wipe();
        field::draw(&mut p, &f, 1920., 1080.)
    }
    println!(
        "{:.1} microseconds, {} pieces, sum {sum:x}",
        at.elapsed().as_secs_f64() / n as f64 * 1e6,
        p.list().len() / 20
    );
    if let Ok(h) = std::env::var("FK_HOME") {
        std::env::set_var("FEATHERKEY_HOME", h);
        let s = Store::open();
        let at = std::time::Instant::now();
        for _ in 0..2000 {
            std::hint::black_box(s.settings.clone());
        }
        println!(
            "copying the settings: {:.1} microseconds",
            at.elapsed().as_secs_f64() / 2000. * 1e6
        )
    }
}
