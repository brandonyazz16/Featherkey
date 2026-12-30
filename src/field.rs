//! The play screen: lanes, notes, combo and the rest, and the graph of your hits.
use crate::{
    forge::To,
    game::*,
    gfx::*,
    input,
    skin::{Kind, Part, Pic, Ready, Slot},
    store::{in_lane, Look, Place, Record},
    ui::SOFT,
};
pub const TONES: [Rgba; 6] = [grey(255), grey(214), grey(176), grey(140), grey(110), grey(110)];

fn rgb(c: [u8; 3]) -> Rgba {
    [c[0] as f32 / 255., c[1] as f32 / 255., c[2] as f32 / 255., 1.]
}

pub struct Frame<'a> {
    pub run: &'a Run,
    pub look: &'a Look,
    pub skin: Option<&'a Ready>,
    pub speed: f64,
    pub even: bool,
    pub line_up: bool,
    pub mine: usize,
    pub hitboxes: bool,
    pub note_shape: u32,
    pub keys: Option<&'a [String]>,
    pub mini: bool,
    pub edit: bool,
    /// Another game to look like, and the skin its numbers and words come from.
    pub game: Option<(To, Option<&'a Ready>)>,
    pub boxes: Option<&'a std::cell::RefCell<Vec<(&'static str, (f32, f32, f32, f32))>>>,
}

impl Frame<'_> {
    fn mark(&self, id: &'static str, x: f32, y: f32, w: f32, h: f32) {
        if let Some(b) = self.boxes {
            b.borrow_mut().push((id, (x, y, w, h)))
        }
    }
}

/// Where the lanes are: lane width, left edge and the height of the line.
pub struct Geo {
    pub lane_width: f32,
    pub left: f32,
    pub note_radius: f32,
    pub hit_y: f32,
}

pub fn geo(look: &Look, k: usize, skin: Option<Kind>, w: f32, h: f32) -> Geo {
    let n = k as f32;
    let lw = if skin.is_some() {
        (look.lane * h / 480.).min(w / n)
    } else {
        look.lane.min(w / (n + 0.4))
    };
    let x0 = (look.x * w - lw * n / 2.).min(w - lw * n).max(0.);
    let rad = lw / 2. * look.note / 100. - 2.;
    let hit = h * (1. - look.line / 100.);
    Geo {
        lane_width: lw,
        left: x0,
        note_radius: rad,
        hit_y: hit.min(match skin {
            Some(Kind::Sm) => h - lw / 2.,
            Some(_) => h,
            None => h - rad - 6.,
        }),
    }
}

/// Center and size of a part, fitted to the lanes and the screen.
fn spot(
    q: &Place,
    look: &Look,
    g: &Geo,
    k: usize,
    w: f32,
    h: f32,
    size: &dyn Fn(f32) -> (f32, f32),
) -> (f32, f32, f32) {
    let wide = g.lane_width * k as f32;
    let mid = g.left + wide / 2.;
    let (mut s, mut x) = (q.size, q.x * w);
    let (mut a, mut b) = size(s);
    if ((q.x - look.x) * w).abs() <= wide / 2. {
        x += mid - look.x * w;
        if a > wide * 0.96 {
            s *= wide * 0.96 / a;
            (a, b) = size(s)
        }
    } else {
        let left = x < mid;
        let room = (if left { g.left } else { w - g.left - wide }) - 16.;
        if if left {
            x + a / 2. > g.left - 8.
        } else {
            x - a / 2. < g.left + wide + 8.
        } {
            if a > room && room > 60. {
                s = (s * room / a).max(10.);
                (a, b) = size(s)
            }
            x = if left {
                g.left - 10. - a / 2.
            } else {
                g.left + wide + 10. + a / 2.
            }
        }
    }
    (
        x.min(w - a / 2. - 4.).max(a / 2. + 4.),
        (q.y * h).min(h - b / 2. - 4.).max(b / 2. + 6.),
        s,
    )
}

/// Draws into a w by h space. The preview uses the same thing, only placed smaller.
pub fn draw(p: &mut Pen, f: &Frame, w: f32, h: f32) {
    let (r, look) = (f.run, f.look);
    let k = r.lanes.len();
    let skin = f.skin.filter(|s| s.key_count == k);
    let g = geo(look, k, skin.map(|s| s.setup.kind), w, h);
    let Geo {
        lane_width: lw,
        left: x0,
        note_radius: rad,
        hit_y: hit,
    } = g;
    let fy = |y: f32| if look.upscroll { h - y } else { y };
    let now = r.now;
    let px = (hit as f64 / (11.485 / f.speed) / r.rate) as f32;
    let (np, sv) = (r.far(now), r.travel.is_some());
    let bits = r.mods.hidden as u8 | (r.mods.fadein as u8) << 1 | (r.mods.flash as u8) << 2;
    let veil = |p: &mut Pen| {
        if bits > 0 {
            p.veil_on(
                fy(0.),
                fy(hit),
                bits,
                if r.combo >= 200 {
                    0.1
                } else if r.combo >= 100 {
                    0.14
                } else {
                    0.19
                },
            )
        }
    };
    if let Some(s) = skin {
        skinned(p, f, s, &g, px, w, h, &veil)
    } else {
        p.rect(
            x0,
            0.,
            lw * k as f32,
            h,
            alpha(rgb(look.lane_color), look.lane_solid / 100.),
        );
        let (color, hold, ring) = (rgb(look.color), rgb(look.hold), rgb(look.ring));
        for c in 0..k {
            let mx = x0 + (c as f32 + 0.5) * lw;
            if r.down[c] {
                p.disc(mx, fy(hit), rad, alpha(ring, 0.55))
            }
            p.ring(mx, fy(hit), rad, 4., ring)
        }
        veil(p);
        for c in 0..k {
            let mx = x0 + (c as f32 + 0.5) * lw;
            for n in &r.lanes[c][r.head[c]..] {
                let held = n.state == State::Holding;
                let y = if held { hit } else { hit - ((n.place - np) as f32) * px };
                if y < -rad {
                    if sv {
                        continue;
                    }
                    break;
                }
                if n.state == State::Done || (held && now > n.end) {
                    continue;
                }
                let dim = if matches!(n.state, State::Missed | State::Dropped) {
                    0.35
                } else {
                    1.
                };
                if n.end > 0. {
                    let (bw, top) = (rad * 0.78, hit - ((n.place_end - np) as f32) * px);
                    if y > top {
                        let col = if held && r.down[c] { color } else { hold };
                        let (a, b) = (fy(top.max(-50.)), fy(y));
                        p.round(mx - bw, a.min(b), bw * 2., (b - a).abs(), bw, alpha(col, dim))
                    }
                }
                if y - rad < h {
                    p.disc(mx, fy(y), rad, alpha(color, dim))
                }
            }
        }
        mines(p, f, &g, None, px, hit, rad, h);
        p.veil_off();
    }
    if r.mods.cover > 0 {
        let ch = hit * r.mods.cover as f32 / 100.;
        let y = if look.upscroll { h - ch } else { 0. };
        p.rect(x0, y, lw * k as f32, ch, grey(22));
        p.rect(
            x0,
            if look.upscroll { y } else { ch - 2. },
            lw * k as f32,
            2.,
            grey(156),
        )
    }
    if let Some(l) = f.keys {
        if now < 0. {
            for c in 0..k {
                p.loud(
                    &input::label(&l[c]),
                    x0 + (c as f32 + 0.5) * lw,
                    fy(skin
                        .filter(|s| s.setup.kind != Kind::Sm)
                        .map_or(hit, |s| hit - s.note_h * lw / (s.setup.column + s.setup.spacing) / 2.)),
                    18.,
                    WHITE,
                    Align::Center,
                )
            }
        }
    }
    if f.mini {
        return;
    }
    if f.hitboxes {
        hit_boxes(p, f, &g, skin, px, h)
    }
    if let Some((game, skin)) = f.game {
        return around(p, f, game, skin, &g, w, h);
    }
    // combo, hit name, timing bar, score, counts and health
    let at = |id: &'static str, q: &Place, a: f32, b: f32, c: f32| {
        let size = |s: f32| (s * a, if c > 0. { c } else { s * b });
        let r = spot(q, look, &g, k, w, h, &size);
        let z = size(r.2);
        f.mark(id, r.0, r.1, z.0, z.1);
        r
    };
    if look.combo.on && (r.combo > 1 || f.edit) {
        let (x, y, s) = at("combo", &look.combo, 2.4, 1.1, 0.);
        p.turned(x, y, look.combo.turn);
        let t = if f.edit { r.combo.max(1) } else { r.combo }.to_string();
        if !skin.map_or(false, |q| {
            digits(p, &q.combo, q.setup.number_overlap[0], &t, x, y, s, 0.5)
        }) {
            p.loud(&t, x, y, s, WHITE, Align::Center)
        }
    }
    p.straight();
    let (names, counts, last) = r.seen();
    if let Some(j) = last.or(f.edit.then_some(0)).filter(|_| look.judge.on) {
        let mut age = (now - r.last_at) / r.rate;
        if f.edit {
            age = age.clamp(0., 0.25)
        }
        if (0. ..0.5).contains(&age) {
            let (x, y, s) = at("judge", &look.judge, 5.4, 1.2, 0.);
            p.turned(x, y, look.judge.turn);
            let a = ((0.5 - age) * 5.).min(1.) as f32;
            if !skin.map_or(false, |q| verdict(p, q, j, age, x, y, s, h, a)) {
                p.loud(names[j], x, y, s, alpha(TONES[j], a), Align::Center)
            }
        }
    }
    p.straight();
    if look.error.on {
        let (x, y, s) = at("error", &look.error, 1., 0., 22.);
        p.turned(x, y, look.error.turn);
        p.rect(x - s / 2. - 2., y - 5., s + 4., 10., alpha(BLACK, 0.7));
        p.rect(x - s / 2., y - 1., s, 2., grey(70));
        p.rect(x - 1., y - 10., 2., 20., WHITE);
        let limits = r.seen_limits();
        for (d, t) in &r.errs {
            let a = 1. - (now - t) / 3.;
            if a > 0. {
                let j = limits.iter().position(|w| d.abs() <= *w).unwrap_or(4);
                p.rect(
                    x + (*d / r.windows.limits[4]) as f32 * s / 2. - 1.5,
                    y - 9.,
                    3.,
                    18.,
                    alpha(TONES[j], a as f32),
                )
            }
        }
    }
    p.straight();
    if look.score.on {
        let (x, y, s) = at("score", &look.score, 4.7, 1.2, 0.);
        p.turned(x, y, look.score.turn);
        let t = format!("{:.2}%", r.percent());
        if !skin.map_or(false, |q| {
            digits(p, &q.score, q.setup.number_overlap[1], &t, x, y, s, 0.5)
        }) {
            p.loud(&t, x, y, s, WHITE, Align::Center)
        }
    }
    p.straight();
    if look.counts.on {
        let (x, y, s) = at("counts", &look.counts, 8.4, 8.6, 0.);
        p.turned(x, y, look.counts.turn);
        for (i, n) in names.iter().enumerate() {
            let yy = y + (i as f32 - 2.5) * s * 1.45;
            p.loud(n, x - s * 4.1, yy, s, TONES[i], Align::Left);
            p.loud(&counts[i].to_string(), x + s * 4.1, yy, s, TONES[i], Align::Right)
        }
    }
    p.straight();
    if (r.mods.health || f.edit) && look.health.on {
        let hp = if f.edit { 0.7 } else { r.health };
        let (x, y, s) = at("health", &look.health, 1., 0., 14.);
        p.turned(x, y, look.health.turn);
        p.rect(x - s / 2. - 2., y - 6., s + 4., 12., BLACK);
        p.rect(x - s / 2., y - 4., s, 8., grey(58));
        p.rect(
            x - s / 2.,
            y - 4.,
            s * hp as f32,
            8.,
            if hp < 0.3 { grey(156) } else { WHITE },
        )
    }
    p.straight();
    let mid = x0 + lw * k as f32 / 2.;
    if f.edit {
        return;
    }
    let mut tag: Vec<String> = vec![];
    if r.auto {
        tag.push("Autoplay".into())
    }
    if r.replay {
        tag.push("Replay".into())
    }
    if r.rate != 1. {
        tag.push(format!("{:.2}x", r.rate))
    }
    let m = r.mods.names();
    if !m.is_empty() {
        tag.push(m)
    }
    if !tag.is_empty() {
        p.loud(&tag.join("  "), mid, h - 20., 16., SOFT, Align::Center)
    }
    p.rect(0., 0., w * (now / r.end).clamp(0., 1.) as f32, 4., WHITE);
}

/// What another game shows around the lanes, where it shows it.
fn around(p: &mut Pen, f: &Frame, game: To, skin: Option<&Ready>, g: &Geo, w: f32, h: f32) {
    let (look, run) = (f.look, f.run);
    let line = h / crate::forge::HUD_LINES;
    let middle = g.left + g.lane_width * run.lanes.len() as f32 / 2.;
    let place = |id: &str| look.extras.get(id).filter(|x| x.on);
    let number = |p: &mut Pen, id: &'static str, font: usize, text: &str, x: f32, y: f32, size: f32| {
        let s = size * line;
        let wide = text.len() as f32 * s * 0.62;
        // osu! keeps its score against the right side
        let right = game == To::Osu && id == "score";
        f.mark(id, if right { x - wide / 2. } else { x }, y, wide, s * 1.1);
        let drawn = skin.map_or(false, |k| {
            let set = if font == 0 { &k.combo } else { &k.score };
            digits(
                p,
                set,
                k.setup.number_overlap[font],
                text,
                x,
                y,
                s,
                if right { 1. } else { 0.5 },
            )
        });
        if !drawn {
            p.loud(text, x, y, s, WHITE, if right { Align::Right } else { Align::Center })
        }
    };
    let accuracy = format!("{:.2}%", run.percent());
    let points = format!("{:07}", (run.percent() * run.judged as f64 * 100.) as u64 % 10_000_000);
    if look.combo.on {
        let x = if game == To::Quaver { look.combo.x * w } else { middle };
        if game != To::Etterna {
            let text = run.combo.max(1).to_string();
            number(p, "combo", 0, &text, x, look.combo.y * h, look.combo.size)
        }
    }
    if look.judge.on {
        let j = run.last.unwrap_or(0);
        let age = ((run.now - run.last_at) / run.rate).clamp(0., 0.25);
        let (x, y, s) = (middle, look.judge.y * h, look.judge.size * line);
        f.mark("judge", x, y, s * 5.4, s * 1.2);
        p.turned(x, y, look.judge.turn);
        if !skin.map_or(false, |k| verdict(p, k, j, age, x, y, look.judge.size, h, 1.)) {
            p.loud(NAMES[j], x, y, s, TONES[j], Align::Center)
        }
        p.straight()
    }
    match game {
        To::Quaver => {
            if look.score.on {
                number(
                    p,
                    "score",
                    1,
                    &accuracy,
                    look.score.x * w,
                    look.score.y * h,
                    look.score.size,
                )
            }
            for (id, text) in [("points", points.as_str()), ("rating", "25.42"), ("kps", "12")] {
                if let Some(q) = place(id) {
                    let id = match id {
                        "points" => "points",
                        "rating" => "rating",
                        _ => "kps",
                    };
                    number(p, id, 1, text, q.x * w, q.y * h, q.size)
                }
            }
            if let Some(q) = place("time") {
                // always in the lower corners, in Quaver's own numbers
                let s = q.size * line;
                let y = h - s * 0.5 - 13. * line * 0.65;
                let color = [22. / 255., 174. / 255., 247. / 255., 1.];
                p.loud("00:42", 10. * line + s * 1.35, y, s, color, Align::Center);
                p.loud("-01:23", w - 10. * line - s * 1.6, y, s, color, Align::Center);
                p.rect(0., h - 3. * line, w * 0.33, 3. * line, color);
                f.mark("time", 10. * line + s * 1.35, y, s * 2.7, s * 1.1)
            }
            if look.error.on {
                let (x, y, wide) = (look.error.x * w, look.error.y * h, look.error.size * line);
                f.mark("error", x, y, wide, 22. * line);
                p.rect(x - line, y - 7. * line, 2. * line, 14. * line, WHITE);
                for (d, _) in run.errs.iter().rev().take(12) {
                    p.rect(
                        x + (*d / 0.164) as f32 * wide / 2.,
                        y - 5. * line,
                        2. * line,
                        10. * line,
                        SOFT,
                    )
                }
            }
            if look.health.on {
                let (x, y, wide) = (look.health.x * w, look.health.y * h, look.health.size * line);
                f.mark("health", x, y, wide, 14. * line);
                p.rect(x - wide / 2., y - 6. * line, wide, 12. * line, BLACK);
                let inner = wide - 4. * line;
                p.rect(x - inner / 2., y - 4. * line, inner, 8. * line, grey(58));
                p.rect(x - inner / 2., y - 4. * line, inner * 0.7, 8. * line, WHITE)
            }
            if look.counts.on {
                let block = 8.6 * look.counts.size * line;
                let gap = 5. * h / 1080.;
                let side = (block - 5. * gap) / 6.;
                let (x, y) = (look.counts.x * w, look.counts.y * h);
                f.mark("counts", x, y, side, block);
                let colors = [
                    (251, 255, 182),
                    (255, 231, 107),
                    (86, 254, 110),
                    (0, 209, 255),
                    (217, 107, 206),
                    (249, 100, 93),
                ];
                for (i, (name, c)) in ["MV", "PF", "GR", "GD", "OK", "MS"].iter().zip(colors).enumerate() {
                    let top = y - block / 2. + i as f32 * (side + gap);
                    let color = [c.0 as f32 / 255., c.1 as f32 / 255., c.2 as f32 / 255., 1.];
                    p.rect(x - side / 2., top, side, side, BLACK);
                    p.outline(x - side / 2., top, side, side, 0., 2. * line, color);
                    p.text(name, x, top + side / 2., side * 0.36, false, WHITE, Align::Center)
                }
            }
        }
        To::Osu => {
            if look.score.on {
                // osu! draws the score, and the accuracy under it at 0.6 of that
                let s = look.score.size;
                let (x, y) = (w - 6. * line, (s * 0.55 + 4.) * line);
                number(p, "score", 1, &accuracy, x, y + s * line * 0.95, s * 0.6);
                number(p, "score", 1, &points, x, y, s)
            }
        }
        _ => {}
    }
}

/// The turns an arrow mine can have, in the order their pictures are made.
pub const TURNS: [f32; 8] = [0., -90., 90., 180., 45., 135., -45., -135.];

fn turn_of(k: usize, c: usize) -> usize {
    let l: &[usize] = match k {
        4 => &[0, 1, 2, 3],
        5 => &[0, 1, 0, 2, 3],
        7 => &[0, 4, 1, 0, 2, 5, 3],
        _ => &[0, 4, 1, 2, 5, 3],
    };
    l[c]
}

/// Our own mines: a circle, a diamond, a bar, and an arrow for every direction.
pub fn mine_art() -> Vec<crate::skin::Image> {
    let n = 192usize;
    let r = 88f32;
    let arrow = [
        (-0.95, 0.),
        (-0.05, -0.9),
        (0.3, -0.55),
        (0.05, -0.3),
        (0.9, -0.3),
        (0.9, 0.3),
        (0.05, 0.3),
        (0.3, 0.55),
        (-0.05, 0.9f32),
    ];
    let seg = |px: f32, py: f32, a: (f32, f32), b: (f32, f32)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((px - a.0) * dx + (py - a.1) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
        ((px - a.0 - dx * t).powi(2) + (py - a.1 - dy * t).powi(2)).sqrt()
    };
    let poly = |px: f32, py: f32, l: &[(f32, f32)]| {
        let mut d = f32::MAX;
        let mut inside = false;
        for i in 0..l.len() {
            let (a, b) = (l[i], l[(i + 1) % l.len()]);
            d = d.min(seg(px, py, a, b));
            if (a.1 > py) != (b.1 > py) && px < (b.0 - a.0) * (py - a.1) / (b.1 - a.1) + a.0 {
                inside = !inside
            }
        }
        if inside {
            -d
        } else {
            d
        }
    };
    (0..3 + TURNS.len())
        .map(|k| {
            let mut d = vec![0u8; n * n * 4];
            for y in 0..n {
                for x in 0..n {
                    let (px, py) = (
                        (x as f32 + 0.5 - n as f32 / 2.) / r,
                        (y as f32 + 0.5 - n as f32 / 2.) / r,
                    );
                    let (e, cx, cy, c) = match k {
                        0 => ((px * px + py * py).sqrt() - 0.86, 0., 0., 0.4),
                        1 => (poly(px, py, &[(0., -1.), (1., 0.), (0., 1.), (-1., 0.)]), 0., 0., 0.3),
                        2 => (
                            poly(px, py, &[(-0.94, -0.3), (0.94, -0.3), (0.94, 0.3), (-0.94, 0.3)]),
                            0.,
                            0.,
                            0.15,
                        ),
                        _ => {
                            let a = -TURNS[k - 3].to_radians();
                            let (s, co) = a.sin_cos();
                            (
                                poly(px * co - py * s, px * s + py * co, &arrow),
                                -0.16 * co,
                                0.16 * s,
                                0.2,
                            )
                        }
                    };
                    let (qx, qy) = (px - cx, py - cy);
                    let cross = seg(qx, qy, (-c, -c), (c, c)).min(seg(qx, qy, (c, -c), (-c, c)));
                    let aa = |v: f32| (0.5 - v * r).clamp(0., 1.);
                    let line = 0.05;
                    let cover = aa(e - line);
                    let white = aa(e.abs() - line);
                    let black = aa(cross - (c * 0.3).max(0.05));
                    let v = (110. + (255. - 110.) * white) * (1. - black);
                    let i = (y * n + x) * 4;
                    let a = cover.max(black * cover);
                    for z in 0..3 {
                        d[i + z] = (v * a) as u8
                    }
                    d[i + 3] = (a * 255.) as u8
                }
            }
            crate::skin::Image::with_copies(d, n, n)
        })
        .collect()
}

fn mines(p: &mut Pen, f: &Frame, g: &Geo, s: Option<&Ready>, px: f32, y0: f32, rad: f32, h: f32) {
    let r = f.run;
    if !r.mods.mines {
        return;
    }
    let np = r.far(r.now);
    let up = f.look.upscroll;
    let k = r.lanes.len();
    for c in 0..k {
        let cx = g.left + (c as f32 + 0.5) * g.lane_width;
        for m in &r.mines[c][r.next_mine[c].min(r.mines[c].len())..] {
            if m.done {
                continue;
            }
            let y = y0 - ((m.place - np) as f32) * px;
            if y < -rad {
                if r.travel.is_some() {
                    continue;
                }
                break;
            }
            if y > h + rad {
                continue;
            }
            if let Some(l) = s.filter(|_| f.mine == 0).and_then(|s| s.mine[c].has()) {
                let s = s.unwrap();
                let z = g.lane_width / (s.setup.column + s.setup.spacing);
                let i = frame_of(l, r.now / r.rate, 12.);
                let (iw, ih) = (i.width * z, i.height * z);
                let y = if up { h - y } else { y };
                if !i.blank {
                    p.picture(
                        i.texture,
                        cx - iw / 2.,
                        y - ih / 2.,
                        iw,
                        ih,
                        Put {
                            texture_area: if up { [0., 1., 1., 0.] } else { PLAIN.texture_area },
                            ..PLAIN
                        },
                    )
                }
                continue;
            }
            let kind = if f.mine > 0 {
                f.mine
            } else {
                s.map_or(1, |s| s.shape as usize)
            };
            let art = match kind {
                1 => 0,
                3 => 1,
                4 => 2,
                _ => {
                    3 + {
                        let t = turn_of(k, c);
                        if up && s.is_some() {
                            [0, 2, 1, 3, 6, 7, 4, 5][t]
                        } else {
                            t
                        }
                    }
                }
            };
            let d = rad * 192. / 88.;
            let y = if up { h - y } else { y };
            p.picture(f.note_shape + art as u32, cx - d / 2., y - d / 2., d, d, PLAIN)
        }
    }
}

/// What the game really checks: each note's timing windows, drawn at the scroll speed. A press while a box covers
/// the line counts.
fn hit_boxes(p: &mut Pen, f: &Frame, g: &Geo, s: Option<&Ready>, px: f32, h: f32) {
    const C: [[u8; 3]; 5] = [
        [61, 255, 124],
        [141, 255, 61],
        [255, 233, 61],
        [255, 156, 61],
        [255, 77, 77],
    ];
    let (r, up, now) = (f.run, f.look.upscroll, f.run.now);
    let np = r.far(now);
    let mid = s.map_or(g.hit_y, |s| {
        if s.setup.kind == Kind::Sm {
            g.hit_y
        } else {
            g.hit_y - s.note_h * g.lane_width / (s.setup.column + s.setup.spacing) / 2.
        }
    });
    let fy = |y: f32| if up { h - y } else { y };
    let band = |p: &mut Pen, x: f32, t: f64, w: f64, j: usize, full: bool| {
        let e = (w * r.rate) as f32 * px;
        let y = mid - ((r.far(t) - np) as f32) * px;
        let (a, b) = (fy(y - e), fy(y + e));
        let (t, d) = (a.min(b), (a - b).abs());
        let c = rgb(C[j]);
        if full {
            p.rect(x + 3., t, g.lane_width - 6., d, alpha(c, 0.12))
        }
        p.outline(
            x + 3.,
            t,
            g.lane_width - 6.,
            d,
            0.,
            if full { 2. } else { 1. },
            alpha(c, if full { 1. } else { 0.45 }),
        )
    };
    for c in 0..r.lanes.len() {
        let x = g.left + c as f32 * g.lane_width;
        let mut next = true;
        p.outline(
            x + 0.5,
            0.5,
            g.lane_width - 1.,
            h - 1.,
            0.,
            1.,
            alpha(if r.down[c] { WHITE } else { grey(110) }, 0.5),
        );
        for n in &r.lanes[c][r.head[c]..] {
            if mid - ((n.time - now - r.windows.limits[4] * r.rate) as f32) * px < 0. {
                break;
            }
            if n.state == State::Waiting {
                if next {
                    for j in (0..5).rev() {
                        band(p, x, n.time, r.windows.limits[j], j, true)
                    }
                } else {
                    band(p, x, n.time, r.windows.limits[4], 4, false)
                }
                next = false
            }
            if n.end > 0. && r.timed_releases {
                if n.state == State::Holding {
                    for j in (0..5).rev() {
                        band(p, x, n.end, r.windows.limits[j] * 1.5, j, true)
                    }
                } else if n.state == State::Waiting {
                    band(p, x, n.end, r.windows.limits[4] * 1.5, 4, false)
                }
            }
        }
    }
    p.rect(
        g.left,
        fy(mid) - 1.,
        g.lane_width * r.lanes.len() as f32,
        2.,
        rgb([77, 210, 255]),
    )
}

/// Which picture of an animation is showing.
fn frame_of(l: &[Pic], t: f64, fps: f64) -> &Pic {
    if l.len() == 1 {
        &l[0]
    } else {
        &l[(t.max(0.) * fps) as usize % l.len()]
    }
}

pub const PLAIN: Put = Put {
    texture_area: [0., 0., 1., 1.],
    color: WHITE,
    light: false,
    tile: false,
    joins: false,
};
/// Numbers from the skin. False: this skin has none, use ours.
fn digits(p: &mut Pen, set: &[Part], over: f32, t: &str, x: f32, y: f32, s: f32, side: f32) -> bool {
    let mut l: Vec<&Pic> = vec![];
    for c in t.chars() {
        let i = match c {
            '.' => 10,
            '%' => 11,
            c => c as usize - 48,
        };
        match set.get(i) {
            Some(Slot::Has(q)) => l.push(&q[0]),
            Some(Slot::Empty) => {}
            _ => return false,
        }
    }
    l.retain(|i| !i.clear && !i.blank);
    if l.is_empty() {
        return true;
    }
    // some skins have tiny numbers in tall, mostly empty pictures: then only the part with the numbers counts
    let tall = l.iter().fold(0f32, |a, i| a.max(i.height));
    let top = l
        .iter()
        .fold(tall, |a, i| a.min((tall - i.height) / 2. + i.bounds[1] * i.height));
    let bottom = l
        .iter()
        .fold(0f32, |a, i| a.max((tall - i.height) / 2. + i.bounds[3] * i.height));
    let (high, y_off) = if bottom - top < tall / 2. {
        ((bottom - top) * 1.2, (top + bottom - tall) / 2.)
    } else {
        (tall, 0.)
    };
    let z = s / high;
    let y = y - y_off * z;
    let o = over * z;
    let w = l.iter().map(|i| i.width * z).sum::<f32>() - o * (l.len() - 1) as f32;
    // some skins have wide, mostly empty pictures that overlap a lot; then what you see of them is centered
    let mut q = x - w * side;
    if let (true, Some(last)) = (over > l[0].width * 0.3, l.last()) {
        let step: f32 = l.iter().take(l.len() - 1).map(|i| i.width * z - o).sum();
        let (from, to) = (l[0].bounds[0] * l[0].width * z, step + last.bounds[2] * last.width * z);
        q = x - from - (to - from) * side
    }
    for i in l {
        p.picture(i.texture, q, y - i.height * z / 2., i.width * z, i.height * z, PLAIN);
        q += i.width * z - o
    }
    true
}

fn verdict(p: &mut Pen, s: &Ready, j: usize, age: f64, x: f32, y: f32, size: f32, h: f32, a: f32) -> bool {
    let l = match &s.hit[j] {
        Slot::Missing => return false,
        Slot::Empty => return true,
        Slot::Has(l) => l,
    };
    let i = frame_of(l, age, 60.);
    let z = if s.setup.judge_height > 0. {
        s.setup.judge_height * h / i.height
    } else {
        0.625 * h / 480.
    } * size
        / 26.;
    if !i.blank {
        p.picture(
            i.texture,
            x - i.width * z / 2.,
            y - i.height * z / 2.,
            i.width * z,
            i.height * z,
            Put {
                color: alpha(WHITE, a),
                ..PLAIN
            },
        )
    }
    true
}

/// Receptors reshaped and moved so they sit exactly around a note at the line, and notes sized to fill them. For
/// skins whose parts don't agree with each other.
pub struct Fit {
    pub note: f32,
    pub head: f32,
    pub tall: f32,
    pub mid: f32,
    pub key: f32,
}

pub fn fit(s: &Ready, w: f32, z: f32, hit: f32) -> Option<Fit> {
    let q = &s.setup;
    if q.kind == Kind::Sm {
        return None;
    }
    let osu = q.kind == Kind::Osu;
    let first = |l: &Part| {
        l.has()
            .map(|l| l[0].clone())
            .filter(|i| !i.blank && i.width > 0. && i.bounds[2] > i.bounds[0])
    };
    let (n, k) = (first(&s.note[0][0])?, first(&s.receptors[0])?);
    let tall = |i: &Pic| i.height * q.note_scale_width / i.width * z;
    let nh = tall(&n);
    let full = if osu {
        k.height * 0.625 * z
    } else {
        k.height / k.width * w
    };
    let vis = |i: &Pic, h: f32| ((i.bounds[2] - i.bounds[0]) * w, (i.bounds[3] - i.bounds[1]) * h);
    let ((nw, nv), (kw, kv)) = (vis(&n, nh), vis(&k, full));
    if nw < w * 0.5 || kw < w * 0.5 || !(0.6..1.67).contains(&(nv / nw)) || !(0.6..1.67).contains(&(kv / kw)) {
        return None;
    }
    let half = |i: &Pic| (i.bounds[1] + i.bounds[3]) / 2.;
    let mid = hit - nh + half(&n) * nh;
    let was = if osu {
        hit + (480. - q.hit_line) * z - full
    } else {
        hit - q.hit_offset * z
    } + half(&k) * full;
    if (was - mid).abs() > w * 0.35 {
        return None;
    } // that far apart is on purpose
    let grow = |v: f32| if (0.8..1.25).contains(&v) { v } else { 1. };
    let head = first(&s.head[0][0]).map_or(1., |i| grow(kw / vis(&i, 1.).0));
    Some(Fit {
        note: grow(kw / nw),
        head,
        tall: kw * nv / nw / kv,
        mid,
        key: half(&k),
    })
}

/// Lanes, receptors, notes and holds from a skin. Scrolling up is the same picture, flipped.
fn skinned(p: &mut Pen, f: &Frame, s: &Ready, g: &Geo, px: f32, _w: f32, h: f32, veil: &dyn Fn(&mut Pen)) {
    let (r, u, q) = (f.run, f.look, &s.setup);
    let k = s.key_count;
    let (lw, x0, hit, now) = (g.lane_width, g.left, g.hit_y, r.now);
    let (np, sv) = (r.far(now), r.travel.is_some());
    let big = h / 480.;
    let z = lw / (q.column + q.spacing);
    let w = q.column * z;
    let clock = now / r.rate;
    let (qv, sm) = (q.kind == Kind::Quaver, q.kind == Kind::Sm);
    let wide = lw * k as f32;
    let mid = |c: usize| x0 + (c as f32 + 0.5) * lw;
    let up = u.upscroll;
    let beat = crate::chart::beat_at(&r.tempo, now).rem_euclid(1.);

    fn pulse(l: &[Pic], sm: bool, beat: f64, clock: f64) -> &Pic {
        if sm {
            if l.len() == 2 && beat >= 0.2 {
                &l[1]
            } else {
                &l[0]
            }
        } else {
            frame_of(l, clock, 60.)
        }
    }
    let put = |p: &mut Pen, i: &Pic, x: f32, y: f32, iw: f32, ih: f32, uv: [f32; 4], o: Put| {
        let (y, uv) = if up {
            (h - y - ih, [uv[0], uv[3], uv[2], uv[1]])
        } else {
            (y, uv)
        };
        p.picture(i.texture, x, y, iw, ih, Put { texture_area: uv, ..o })
    };
    // the see-through edges of a picture are never drawn
    let img = |p: &mut Pen, i: &Pic, cx: f32, top: f32, iw: f32, ih: f32, flip: bool, o: Put| {
        let b = i.bounds;
        if iw < 1. || ih < 0.5 || i.blank || b[2] <= b[0] {
            return;
        }
        let x = cx - iw / 2.;
        let (t, e) = if flip { (1. - b[3], 1. - b[1]) } else { (b[1], b[3]) };
        let (v0, v1) = if flip { (b[3], b[1]) } else { (b[1], b[3]) };
        put(
            p,
            i,
            x + b[0] * iw,
            top + t * ih,
            (b[2] - b[0]) * iw,
            (e - t) * ih,
            [b[0], v0, b[2], v1],
            o,
        )
    };
    let grp = |id: &str| {
        let q = u.group(id);
        let i = in_lane(id);
        Grp {
            shown: !q.off,
            dx: if i > 0 { 0. } else { q.dx * big },
            dy: if i == 1 { 0. } else { q.dy * if i > 0 { z } else { big } },
            size: q.size / 100.,
            height: q.height / 100.,
        }
    };
    let mark = |id: &'static str, cx: f32, top: f32, w: f32, bh: f32| {
        f.mark(id, cx, if up { h - top - bh / 2. } else { top + bh / 2. }, w, bh)
    };
    let solid = q.back_alpha * u.lane_solid / 100.;
    if solid > 0. {
        p.rect(x0, 0., wide, h, alpha(rgb(u.lane_color), solid))
    }
    for (id, part) in [("left", &s.left), ("right", &s.right)] {
        let o = grp(id);
        let Some(l) = part.has().filter(|_| o.shown) else {
            continue;
        };
        let i = frame_of(l, clock, 60.);
        let iw = if qv {
            i.width / i.height * h
        } else if sm {
            if i.width <= 20. {
                (i.width * 0.23 * z).max(2.)
            } else {
                i.width * h / 1080.
            }
        } else {
            i.width * 0.625 * big
        } * o.size;
        let x = if id == "left" { x0 - iw } else { x0 + wide } + o.dx;
        img(p, i, x + iw / 2., o.dy, iw, h, false, PLAIN);
        mark(id, x + iw / 2., o.dy, iw, h)
    }
    {
        let o = grp("light");
        mark("light", x0 + wide / 2., hit - 60. + o.dy, wide, 60.);
        if let Some(l) = s.light.has().filter(|_| o.shown) {
            for c in 0..k {
                if r.down[c] {
                    let i = frame_of(l, clock, 60.);
                    let ih = if qv {
                        i.height / i.width * w * q.light_scale
                    } else {
                        h.min(i.height * 0.625 * big)
                    } * o.size;
                    let t = q.tint[c];
                    img(
                        p,
                        i,
                        mid(c),
                        if qv {
                            hit - (q.hit_offset + q.light_offset) * z
                        } else {
                            hit + (q.light_line - q.hit_line) * z
                        } - ih
                            + o.dy,
                        w,
                        ih,
                        false,
                        Put {
                            color: [t[0], t[1], t[2], 1.],
                            ..PLAIN
                        },
                    )
                }
            }
        }
    }
    {
        let o = grp("hint");
        if let Some(l) = s.hint.has().filter(|_| o.shown) {
            let i = frame_of(l, clock, 60.);
            let ih = if qv {
                i.height / i.width * wide
            } else {
                i.height * 0.625 * big
            } * o.size;
            img(
                p,
                i,
                x0 + wide / 2.,
                hit - if qv { ih } else { ih / 2. } + o.dy,
                wide,
                ih,
                false,
                PLAIN,
            );
            let t = ih.max(20.);
            mark("hint", x0 + wide / 2., hit - t / 2. + o.dy, wide, t)
        }
    }
    let note_h = s.note_h * z;
    let fits = if f.line_up { fit(s, w, z, hit) } else { None };
    let keys = |p: &mut Pen| {
        let o = grp("keys");
        if !o.shown {
            return;
        }
        let mut big = (0f32, 0f32);
        for c in 0..k {
            let part = if r.down[c] {
                &s.receptors_down[c]
            } else {
                &s.receptors[c]
            };
            let part = if r.down[c] && matches!(part, Slot::Missing) {
                &s.receptors[c]
            } else {
                part
            };
            let Some(l) = part.has() else {
                if q.kind != Kind::Osu && matches!(s.receptors[c], Slot::Missing) && !r.down[c] {
                    let y = if sm { hit } else { hit - w / 2. };
                    p.ring(mid(c), if up { h - y } else { y }, w / 2. - 1.5, 3., rgb(u.ring))
                }
                continue;
            };
            if r.down[c] && matches!(s.receptors_down[c], Slot::Empty) {
                continue;
            }
            let i = pulse(l, sm, beat, clock);
            let iw = if sm { i.width * z } else { w } * o.size;
            let full = if qv {
                i.height / i.width * w
            } else {
                i.height * if sm { 1. } else { 0.625 } * z
            };
            let v = o.size * o.height * fits.as_ref().map_or(1., |x| x.tall);
            let ih = full * v;
            let m0 = hit - note_h / 2.;
            let top = if let Some(x) = &fits {
                x.mid - x.key * ih
            } else if sm {
                hit - ih / 2.
            } else {
                m0 + ((if qv {
                    hit - q.hit_offset * z
                } else {
                    hit + (480. - q.hit_line) * z - full
                }) - m0)
                    * v
            } + o.dy;
            {
                let (a, b) = (top + i.bounds[1] * ih, (i.bounds[3] - i.bounds[1]) * ih);
                if b > big.0 {
                    big = (b, a)
                }
            }
            img(p, i, mid(c), top, iw, ih, false, PLAIN)
        }
        if big.0 > 0. {
            mark("keys", x0 + wide / 2., big.1, wide, big.0)
        }
    };
    if q.keys_under_notes {
        keys(p)
    }
    let (mut nn, tt, bb, mut aa) = (grp("notes"), grp("tails"), grp("bodies"), grp("heads"));
    if let Some(x) = &fits {
        nn.size *= x.note;
        aa.size *= x.head
    }
    let stands = |y: f32, h: f32, z: f32| if sm { y - h / 2. } else { y - h / z / 2. - h / 2. };
    veil(p);
    for c in 0..k {
        let cx = mid(c);
        let high = |l: &Part, v: f32| -> Option<(f32, f32)> {
            let i = frame_of(l.has()?, clock, 60.);
            (!i.blank).then(|| {
                (
                    if sm { i.width * z } else { w } * v,
                    if sm {
                        i.height
                    } else {
                        i.height * q.note_scale_width / i.width
                    } * z
                        * v,
                )
            })
        };
        let show = |l: &Part, v: f32| -> Option<(Pic, f32, f32)> {
            high(l, v).map(|(a, b)| (frame_of(l.has().unwrap(), clock, 60.).clone(), a, b))
        };
        let tl = show(&s.tail[c], tt.size);
        let bd = s.body[c].has().map(|l| frame_of(l, clock, 60.)).filter(|i| !i.blank);
        let row = |n: &Live| if s.snaps { n.snap as usize } else { 0 };
        let pick = |l: &'_ Vec<Part>, q: usize| -> usize {
            if q > 0 && !matches!(l[q], Slot::Missing | Slot::Empty) {
                q
            } else {
                0
            }
        };
        for n in &r.lanes[c][r.head[c]..] {
            let held = n.state == State::Holding;
            let y = if held { hit } else { hit - ((n.place - np) as f32) * px };
            if y < -lw * 2. {
                if sv {
                    continue;
                }
                break;
            }
            if sv && n.end == 0. && y > h + lw * 2. {
                continue;
            }
            if n.state == State::Done || (held && now > n.end) {
                continue;
            }
            let a = if matches!(n.state, State::Missed | State::Dropped) {
                0.4
            } else {
                1.
            };
            let o = Put {
                color: alpha(WHITE, a),
                ..PLAIN
            };
            if n.end > 0. {
                let hd = {
                    let l = &s.head[c];
                    let q = pick(l, row(n));
                    high(&l[q], aa.size).map(|x| (q, x.0, x.1))
                };
                let y2 = hit - ((n.place_end - np) as f32) * px;
                let half = hd.map_or(w, |x| x.2 / aa.size) / 2.;
                let mut top = if qv {
                    y2 - tl.as_ref().map_or(0., |t| t.2 / 2.)
                } else if sm {
                    y2 + q.cap * z
                } else {
                    y2 - half
                } + bb.dy;
                let mut end = tl.as_ref().map_or(
                    0.,
                    |t| if sm { y2 + q.cap * z - t.2 } else { let m = y2 - half; m + (y2 - t.2 / tt.size - m) * tt.size } + tt.dy,
                );
                if f.even {
                    // slide the end so that what you see of it always reaches the middle of the receptor at the
                    // moment to let go
                    let tip = if sm { y2 } else { y2 - half };
                    let bv = bd.filter(|_| bb.shown).map_or(f32::INFINITY, |b| {
                        if q.body == 1 {
                            top + b.rows[0] * w * bb.size / b.width * b.height
                        } else {
                            top
                        }
                    });
                    let tv = tl.as_ref().filter(|_| tt.shown).map_or(f32::INFINITY, |t| {
                        end + if q.flip { 1. - t.0.rows[1] } else { t.0.rows[0] } * t.2
                    });
                    let shift = tip - bv.min(tv);
                    if shift.is_finite() {
                        top += shift;
                        end += shift
                    }
                }
                let len = if sm { y } else { y - half } + bb.dy - top;
                if let Some(b) = bd.filter(|_| bb.shown && len > 1.) {
                    let bw = if sm { b.width * z } else { w } * bb.size;
                    let natural = bw / b.width * b.height;
                    let skip = if f.even && q.body == 1 {
                        (b.rows[0] * natural - 2.).max(0.)
                    } else {
                        0.
                    };
                    // where a see-through body and end overlap a little you would see a line
                    let over = match tl.as_ref().filter(|_| b.glass && tt.shown && !sm) {
                        Some(t) if q.flip => end + (1. - t.0.rows[0]) * t.2 - top,
                        Some(t) => end + t.0.rows[1] * t.2 - top,
                        None => 0.,
                    };
                    let skip = if over < w * 0.05 { skip.max(over) } else { skip };
                    let (x, a, e) = (cx - bw / 2., (top + skip).max(-4.), (top + len).min(h + 4.));
                    if e > a {
                        if q.body == 0 || natural < 6. {
                            put(
                                p,
                                b,
                                x,
                                a,
                                bw,
                                e - a,
                                [0., (a - top) / len, 1., (e - top) / len],
                                Put { joins: true, ..o },
                            )
                        } else {
                            let tall = (h * 3.).max(natural.min(h * 5.));
                            let last = q.body == 2;
                            let mut v = (if last { tall - (top + len - a) } else { a - top }).max(0.);
                            let e = e - a;
                            if v + e > tall {
                                let c = tall - h * 1.2;
                                v = c + (v - c).rem_euclid(natural.min(h * 0.1).max(1.));
                                v = v.min(tall - e)
                            }
                            let v = if last { v - tall } else { v } / natural;
                            put(p, b, x, a, bw, e, [0., v, 1., v + e / natural], Put { tile: true, ..o })
                        }
                    }
                }
                if let Some(t) = tl.as_ref().filter(|_| tt.shown && (!sm || f.even || len > 0.)) {
                    let mut t = t.clone();
                    if f.even {
                        let (rows, soft) = (t.0.rows, 3. / t.0.height.max(1.));
                        let part = (if sm { y } else { y - half } - end) / t.2;
                        let b = &mut t.0.bounds;
                        if q.flip {
                            b[1] = b[1].max(1. - part);
                            b[3] = b[3].min(rows[1] + soft)
                        } else {
                            b[3] = b[3].min(part);
                            b[1] = b[1].max(rows[0] - soft)
                        }
                        if b[3] <= b[1] {
                            b[2] = b[0]
                        }
                    }
                    img(p, &t.0, cx, end, t.1, t.2, q.flip, Put { joins: true, ..o })
                }
                if let Some((i, a, b)) = hd.filter(|_| aa.shown) {
                    img(
                        p,
                        frame_of(s.head[c][i].has().unwrap(), clock, 60.),
                        cx,
                        stands(y, b, aa.size) + aa.dy,
                        a,
                        b,
                        false,
                        o,
                    )
                }
            } else if nn.shown {
                let l = &s.note[c];
                let i = pick(l, row(n));
                if let Some((a, b)) = high(&l[i], nn.size) {
                    img(
                        p,
                        frame_of(l[i].has().unwrap(), clock, 60.),
                        cx,
                        stands(y, b, nn.size) + nn.dy,
                        a,
                        b,
                        false,
                        o,
                    )
                } else if matches!(l[0], Slot::Missing) {
                    let c = alpha(rgb(u.color), a);
                    let y = if up { h - y } else { y };
                    let v = if up { -1. } else { 1. };
                    if q.kind != Kind::Osu {
                        p.disc(cx, if sm { y } else { y - v * w / 2. }, w / 2. - 2., c)
                    } else {
                        p.rect(cx - w / 2., if up { y } else { y - w * 0.25 }, w, w * 0.25, c)
                    }
                }
            }
        }
    }
    mines(
        p,
        f,
        g,
        Some(s),
        px,
        if sm { hit } else { hit - note_h / 2. },
        w / 2.,
        h,
    );
    p.veil_off();
    if !q.keys_under_notes {
        keys(p)
    }
    {
        let o = grp("flash");
        if o.shown {
            mark("flash", x0 + wide / 2., hit - lw / 2. + o.dy, wide, lw);
            for c in 0..k {
                let age = (now - r.hit_at[c]) / r.rate;
                let on = r.hold_fx[c];
                let Some(l) = (if on { &s.flash_hold } else { &s.flash_note }).has() else {
                    continue;
                };
                if (!on && age > 0.2) || age < 0. {
                    continue;
                }
                let i = frame_of(l, age, if sm { 20. } else { 60. });
                let v = if sm {
                    z
                } else if qv {
                    q.flash_scale[on as usize] * h / 1080.
                } else {
                    (if q.flash_width > 0. { q.flash_width } else { q.column }) / 30. * 0.625 * z
                } * o.size;
                // Quaver puts them on the middle of the receptor
                let middle = match s.receptors[c].has() {
                    Some(key) if qv => hit - q.hit_offset * z + key[0].height / key[0].width * w / 2.,
                    _ => hit,
                };
                img(
                    p,
                    i,
                    mid(c),
                    middle - i.height * v / 2. + o.dy,
                    i.width * v,
                    i.height * v,
                    false,
                    Put {
                        color: alpha(WHITE, if on { 1. } else { 1. - (age / 0.2) as f32 }),
                        light: true,
                        ..PLAIN
                    },
                )
            }
        }
    }
    {
        let o = grp("bottom");
        if let Some(l) = s.bottom.has().filter(|_| o.shown) {
            let i = frame_of(l, clock, 60.);
            let (iw, ih) = (i.width * big * o.size, i.height * big * o.size);
            img(p, i, x0 + wide / 2. + o.dx, h - ih + o.dy, iw, ih, false, PLAIN);
            mark("bottom", x0 + wide / 2. + o.dx, h - ih + o.dy, iw, ih)
        }
    }
}

struct Grp {
    shown: bool,
    dx: f32,
    dy: f32,
    size: f32,
    height: f32,
}

/// A run in the terms of the accuracy you picked: what the judgments are called, how many there were of each and where
/// their windows end.
pub struct Terms {
    pub names: &'static [&'static str; 6],
    pub counts: [u32; 6],
    pub limits: [f64; 5],
    pub osu: bool,
}

/// Every box is one hit window with its ms, zoomed to where your hits are.
pub fn plot(p: &mut Pen, r: &Record, terms: &Terms, x: f32, y: f32, w: f32, h: f32) {
    if w < 120. || h < 40. {
        return;
    }
    let wn = terms.limits;
    // Etterna's release windows are half as big again, so releases are drawn that much closer. osu! has no such thing
    let far = if terms.osu { 1.5 } else { 1. };
    let hits = r.hits.iter().filter_map(|x| x.1.map(f64::abs));
    let tails = r.tails.iter().filter_map(|x| x.1.map(|d| d.abs() * far));
    let mut all: Vec<f64> = hits.chain(tails).collect();
    all.sort_by(|a, b| a.total_cmp(b));
    let most = if all.is_empty() {
        wn[1]
    } else {
        all[((all.len() - 1) as f64 * 0.995) as usize]
    };
    let top = (wn[1] * 1.3).max(wn[4].min(most * 1.12));
    let (pw, mid) = (w - 84., y + h / 2.);
    let yy = |v: f64| mid + (v / top) as f32 * h / 2.;
    let shade = [76, 54, 39, 28, 19];
    for j in (0..5).rev() {
        let v = wn[j].min(top);
        let late = !terms.osu || j < 4; // a late 50 doesn't exist in osu!
        let end = if late { yy(v) } else { mid };
        p.rect(x, yy(-v), pw, end - yy(-v), grey(shade[j]));
        if wn[j] < top {
            p.rect(x, yy(-v), pw + 5., 1., grey(138));
            if late {
                p.rect(x, yy(v) - 1., pw + 5., 1., grey(138))
            }
        }
    }
    p.rect(x, mid - 0.5, pw + 5., 1., grey(176));
    for (l, dim, far) in [(&r.tails, 0.5, far), (&r.hits, 1., 1.)] {
        for (t, d) in l {
            let d = &d.map(|d| d * far);
            let xx = x + ((t / r.end).max(0.) as f32 * (pw - 6.)).min(pw - 4.) + 1.;
            match d {
                None => p.rect(xx, y, 2., h, alpha(grey(160), 0.38 * dim)),
                Some(v) if v.abs() <= top => p.rect(xx, yy(*v) - 1.5, 3., 3., alpha(WHITE, dim)),
                Some(v) => p.rect(xx - 1., if *v < 0. { y } else { y + h - 7. }, 4., 7., alpha(WHITE, dim)),
            }
        }
    }
    let mut used: Vec<f32> = vec![];
    let mut say = |p: &mut Pen, t: &str, at: f32, bold: bool| {
        if at < y + 7. || at > y + h - 7. || used.iter().any(|u| (u - at).abs() < 13.) {
            return;
        }
        used.push(at);
        p.text(
            t,
            x + pw + 10.,
            at,
            12.,
            bold,
            if bold { WHITE } else { grey(176) },
            Align::Left,
        )
    };
    say(p, "0 ms", mid, false);
    for j in 0..4 {
        if wn[j] < top {
            for d in [-1., 1.] {
                let t = format!(
                    "{}{} ms",
                    if d < 0. { '-' } else { '+' },
                    ((wn[j] * 10000.).round() / 10.)
                );
                say(p, &t, yy(d * wn[j]), false)
            }
        }
    }
    for j in 0..5 {
        let a = if j > 0 { wn[j - 1] } else { 0. };
        if a < top {
            for d in [-1., 1.] {
                let name = terms.names[if terms.osu && j == 4 && d > 0. { 5 } else { j }];
                say(p, name, yy(d * (a + wn[j].min(top)) / 2.), true)
            }
        }
    }
}

pub fn counts(p: &mut Pen, terms: &Terms, x: f32, y: f32, w: f32, step: f32) {
    let c = &terms.counts;
    let top = c.iter().copied().max().unwrap_or(1).max(1) as f32;
    for i in 0..6 {
        let yy = y + i as f32 * step + step / 2.;
        p.text(terms.names[i], x, yy, 16., false, WHITE, Align::Left);
        p.round(
            x + 102.,
            yy - 7.,
            ((w - 160.) * c[i] as f32 / top).max(2.),
            14.,
            3.,
            TONES[i],
        );
        p.text(&c[i].to_string(), x + w, yy, 16., true, WHITE, Align::Right)
    }
}
