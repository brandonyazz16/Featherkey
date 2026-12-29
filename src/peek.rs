//! A small game that plays itself in a skin you point at. The last few skins stay loaded, so going back and forth is
//! instant.
use super::*;
use crate::chart::{Chart, Note, Song, Tempo};
use crate::skin::Ready;
const KEEP: usize = 8;
/// One loaded skin: its name and key count, the pictures you swapped, and how many pictures it holds.
struct Kept {
    key: String,
    look: Look,
    ready: Box<Ready>,
    n: u32,
}

#[derive(Default)]
pub struct Peek {
    want: Option<(String, f32, f32)>,
    seen: Option<(String, Instant)>,
    job: Option<String>,
    kept: Vec<Kept>,
    run: Option<(usize, Run, Instant)>,
}

/// Four beats that show every kind of note, over and over.
pub(super) fn demo(k: usize, judges: bool) -> Run {
    let t = |b: f64| b * 0.25;
    let mut notes = vec![];
    let mut add = |b: f64, lane: usize, long: f64| {
        notes.push(Note {
            time: t(b),
            lane: lane % k,
            end: if long > 0. { t(b + long) } else { 0. },
        })
    };
    for c in 0..k {
        add(2. + c as f64, c, 0.)
    }
    add(2. + k as f64, 0, 3.);
    add(3. + k as f64, k - 1, 0.);
    add(4. + k as f64, 1, 0.);
    add(6. + k as f64, k - 1, 2.);
    add(6. + k as f64, 1, 0.);
    add(9. + k as f64, 0, 0.);
    add(9. + k as f64, k - 2, 0.);
    notes.sort_by(|a, b| a.time.total_cmp(&b.time));
    let c = Chart {
        keys: k,
        name: String::new(),
        notes,
        tempo: None,
        editable: false,
    };
    let s = Song {
        tempo: vec![Tempo {
            at: 0.,
            bpm: 120.,
            beat: 0.,
        }],
        ..Default::default()
    };
    let mut run = Run::new(&s, &c, true, 1., 4, false, Mods::default(), 1, &Extras::default());
    run.show = judges.then_some(0.4);
    // every one goes on where the last one was
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    run.show_from = START.get_or_init(Instant::now).elapsed().as_secs_f64();
    run
}

impl Core {
    /// Asks for a preview this frame. `a` to `b` is what the card should stay clear of.
    pub(super) fn peek_at(&mut self, id: &str, a: f32, b: f32) {
        self.peek.want = Some((id.into(), a, b))
    }
    pub(super) fn peek_skip(&mut self) {
        self.peek.want = None
    }
    pub(super) fn peek_ready(&mut self, p: &mut Pen, key: String, look: Look, mut r: Box<Ready>) {
        let l = std::mem::take(&mut r.images);
        let n = l.len() as u32;
        let a = p.add_pictures(l);
        r.settle(a);
        let k = &mut self.peek;
        if k.job.as_ref() == Some(&key) {
            k.job = None
        }
        while let Some(i) = k.kept.iter().position(|x| x.key == key) {
            let o = k.kept.remove(i);
            p.drop_pictures(o.ready.first, o.n)
        }
        if k.kept.len() >= KEEP {
            let o = k.kept.remove(0);
            p.drop_pictures(o.ready.first, o.n)
        }
        k.kept.push(Kept { key, look, ready: r, n })
    }
    pub(super) fn peek_card(&mut self, p: &mut Pen) {
        for (k, l, r) in std::mem::take(&mut self.peeked) {
            self.peek_ready(p, k, l, r)
        }
        let Some((id, x0, x1)) = self.peek.want.take().filter(|_| self.focused) else {
            self.peek.seen = None;
            self.peek.run = None;
            return;
        };
        if self.peek.seen.as_ref().map_or(true, |s| s.0 != id) {
            self.peek.seen = Some((id.clone(), Instant::now()))
        }
        let since = self.peek.seen.as_ref().unwrap().1;
        let st = self.st();
        let k = st.songs[self.song].charts[st.settings.pick].keys;
        let skin = st.skins.iter().find(|s| s.id == id).cloned();
        if skin.is_none() && !id.is_empty() {
            return;
        }
        let name = skin.as_ref().map_or("Plain".to_string(), |s| s.name.clone());
        let key = if skin.is_some() {
            format!("{id}:{k}")
        } else {
            "plain".into()
        };
        let mut look = st
            .settings
            .look_of(&key, skin.as_ref().map_or(Look::default(), |s| s.look(k)));
        let mine = !self.skin_wait && self.skin_for.as_ref().map_or(false, |x| x.0 == id && x.1 == k);
        let at = self
            .peek
            .kept
            .iter()
            .position(|x| x.key == key && x.look.slots == look.slots);
        if let (Some(s), None, false, None) = (&skin, at, mine, &self.peek.job) {
            if since.elapsed() > Duration::from_millis(50) {
                self.peek.job = Some(key.clone());
                let (s, look, tx) = (s.clone(), look.clone(), self.news.0.clone());
                std::thread::spawn(move || {
                    let r = skin::prepare(&s, k, &look);
                    let _ = tx.send(News::Peek(key, look, Box::new(r)));
                });
            }
        }
        // only what belongs to the skin: lanes, combo and hit name, in the middle
        for q in [&mut look.combo, &mut look.judge] {
            if (q.x - look.x).abs() < 0.2 {
                q.x = 0.5
            } else {
                q.on = false
            }
        }
        look.x = 0.5;
        for q in [&mut look.error, &mut look.score, &mut look.counts, &mut look.health] {
            q.on = false
        }
        let (sw, sh) = (p.width(), p.height());
        let wide = if look.skinned { look.lane * sh / 480. } else { look.lane } * (k as f32 + 0.5);
        let shape = wide / sh;
        let left = matches!(self.popup, Popup::Settings | Popup::Skins | Popup::Forge) && x0 >= 214.;
        let room = if left { x0 } else { (sw - x1).max(x0) } - 24.;
        let (over, w) = if room >= 190. {
            (false, room.min(320.))
        } else {
            (true, 280f32.min(sw * 0.4))
        };
        let ih = (w - 16.).min(460. * shape) / shape;
        let ih = ih.min(sh - 80.);
        let iw = (ih * shape).round();
        let (cw, ch) = (iw.max(170.) + 16., ih + 52.);
        let x = if over {
            if self.ui.x < sw / 2. {
                sw - cw - 12.
            } else {
                12.
            }
        } else if sw - x1 >= x0 && !left {
            x1 + 12.
        } else {
            x0 - 12. - cw
        };
        let y = (self.ui.y - ch / 2.).clamp(12., (sh - ch - 12.).max(12.));
        p.blur_rect(x - 14., y - 14., cw + 28., ch + 28., 20., alpha(BLACK, 0.6));
        p.round(x, y, cw, ch, 10., PANEL);
        p.outline(x, y, cw, ch, 10., 1.5, grey(90));
        p.text_in(&name, x + 12., y + 22., cw - 24., 15., true, WHITE);
        let (ix, iy) = (x + (cw - iw) / 2., y + 44.);
        p.rect(ix, iy, iw, ih, BLACK);
        let at = self
            .peek
            .kept
            .iter()
            .position(|x| x.key == format!("{id}:{k}") && x.look.slots == look.slots);
        // its pictures may still be on their way to the graphics card
        let at = at.filter(|&i| {
            let x = &self.peek.kept[i];
            p.has_all(x.ready.first + x.n)
        });
        if skin.is_some() && !mine && at.is_none() {
            p.text("Loading", x + cw / 2., iy + ih / 2., 15., false, SOFT, Align::Center);
            self.peek.run = None;
            return;
        }
        let judges = self.cfg().show_judges;
        let pk = &mut self.peek;
        if pk
            .run
            .as_ref()
            .map_or(true, |r| r.0 != k || r.2.elapsed().as_secs_f64() - 0.4 > r.1.end + 0.7)
        {
            pk.run = Some((k, demo(k, judges), Instant::now()))
        }
        let r = pk.run.as_mut().unwrap();
        let t = r.2.elapsed().as_secs_f64() - 0.4;
        r.1.update(t);
        let set = self.cfg();
        let ready = if skin.is_none() {
            None
        } else if mine {
            self.ready.as_ref().map(|x| &*x.0)
        } else {
            at.map(|i| &*self.peek.kept[i].ready)
        };
        let z = ih / sh;
        p.clip(ix, iy, iw, ih);
        p.place(ix, iy, z);
        field::draw(
            p,
            &field::Frame {
                run: &self.peek.run.as_ref().unwrap().1,
                look: &look,
                skin: ready,
                even: set.even_holds,
                line_up: set.line_up,
                speed: set.speed,
                mine: set.mine,
                hitboxes: false,
                note_shape: self.art,
                keys: None,
                mini: false,
                edit: true,
                game: None,
                boxes: None,
            },
            iw / z,
            sh,
        );
        p.unplace();
        p.unclip()
    }
}
