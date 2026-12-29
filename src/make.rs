//! The skin builder, the list of your skins, the right-click menu, and bringing back what you deleted.
use super::*;
use crate::{
    forge::{self, Source, To, PARTS},
    skin::Skin,
};

#[derive(Clone, PartialEq)]
pub enum Ctx {
    Song(usize),
    Chart(usize, usize),
    Pack(String),
    Skin(String),
}

const GAMES: [(&str, To); 4] = [
    ("osu!", To::Osu),
    ("Quaver", To::Quaver),
    ("Etterna", To::Etterna),
    ("As it was", To::AsItWas),
];
/// Something you deleted: folders waiting in the trash and where they came from, or a single chart.
pub enum Gone {
    Songs(Vec<(PathBuf, PathBuf)>, String),
    Skins(Vec<(PathBuf, PathBuf)>),
    Chart(String, Chart, usize),
}
use crate::chart::Chart;
#[derive(Default)]
pub struct Make {
    pub name: String,
    pub naming: bool,
    pick: Vec<String>,
    part: usize,
    due: Option<Instant>,
    busy: bool,
    job: u64,
    shown: Option<(Box<Ready>, u32, Look)>,
    run: Option<(usize, Run, Instant)>,
    err: String,
}

impl Core {
    /// The text box that is taking letters right now.
    pub(super) fn text_box(&mut self) -> Option<&mut String> {
        match self.popup {
            Popup::Folder => Some(&mut self.box_text),
            Popup::Forge if self.make.naming => Some(&mut self.make.name),
            Popup::Forge | Popup::Skins => Some(&mut self.skin_query),
            Popup::Settings | Popup::None if self.skin_typing => Some(&mut self.skin_query),
            _ => None,
        }
    }
    pub(super) fn boxed(&self) -> bool {
        matches!(self.popup, Popup::Folder | Popup::Forge | Popup::Skins)
            || (matches!(self.popup, Popup::Settings | Popup::None) && self.skin_typing)
    }

    /// A searchable list of skins in its own scrolling box. Gives back the one you clicked. With `marks` it shows
    /// which ones are ticked.
    pub(super) fn skin_list(
        &mut self,
        p: &mut Pen,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        cols: usize,
        now: &str,
        marks: bool,
        clear: (f32, f32),
    ) -> Option<String> {
        let typing = match self.popup {
            Popup::Forge => !self.make.naming,
            Popup::Skins => true,
            _ => self.skin_typing,
        };
        let total = self.st().skins.len();
        if self.ui.over(x, y, w, 40.) {
            self.ui.hand = true
        }
        if self.ui.pressed {
            let on = self.ui.over(x, y, w, 40.);
            if matches!(self.popup, Popup::Settings | Popup::None) {
                self.skin_typing = on
            } else if self.popup == Popup::Forge && on {
                self.make.naming = false
            }
        }
        p.round(x, y, w, 40., 6., BLACK);
        p.outline(
            x,
            y,
            w,
            40.,
            6.,
            if typing { 2. } else { 1. },
            if typing { WHITE } else { LINE },
        );
        let q = self.skin_query.clone();
        p.clip(x + 8., y, w - 16., 40.);
        if q.is_empty() {
            p.text(
                &format!("Search {total} skin{}", if total == 1 { "" } else { "s" }),
                x + 14.,
                y + 20.,
                15.5,
                false,
                grey(120),
                Align::Left,
            )
        } else {
            p.text(&q, x + 14., y + 20., 15.5, false, WHITE, Align::Left)
        }
        if typing && self.frame / 60 % 2 == 0 {
            let tw = p.text_width(&q, 15.5, false);
            p.rect(x + 14. + tw + 1., y + 11., 2., 18., WHITE)
        }
        p.unclip();
        let q = low(q.trim());
        // the plain look comes first; it has no skin
        let l: Vec<Option<Arc<Skin>>> = (q.is_empty() && !marks)
            .then_some(None)
            .into_iter()
            .chain(
                self.st()
                    .skins
                    .iter()
                    .filter(|s| q.is_empty() || low(&s.name).contains(&q))
                    .map(|s| Some(s.clone())),
            )
            .collect();
        let (ly, lh) = (y + 48., h - 48.);
        let bw = (w - 8. * (cols - 1) as f32) / cols as f32;
        let full = l.len().div_ceil(cols) as f32 * 44. - 6.;
        let end = (full - lh).max(0.);
        let over = self.ui.over(x, ly, w, lh);
        self.list_over = over && end > 0.;
        if over && self.ui.wheel != 0. {
            self.skin_to -= self.ui.wheel;
            if end > 0. {
                self.ui.wheel = 0.
            }
        }
        self.skin_to = self.skin_to.clamp(0., end);
        self.skin_scroll += (self.skin_to - self.skin_scroll) * 0.25;
        if (self.skin_to - self.skin_scroll).abs() < 0.4 {
            self.skin_scroll = self.skin_to
        }
        let sc = (self.skin_scroll.clamp(0., end) * p.zoom).round() / p.zoom;
        if l.is_empty() {
            p.text(
                "No skins match.",
                x + w / 2.,
                ly + 30.,
                15.5,
                false,
                SOFT,
                Align::Center,
            )
        }
        p.clip(x, ly, w, lh);
        let mut hit = None;
        for (i, skin) in l.iter().enumerate() {
            let (bx, by) = (x + (i % cols) as f32 * (bw + 8.), ly + (i / cols) as f32 * 44. - sc);
            if by + 38. < ly || by > ly + lh {
                continue;
            }
            let (id, name, kind) = match skin {
                None => ("", "Plain", ""),
                Some(s) => (
                    s.id.as_str(),
                    s.name.as_str(),
                    match s.kind {
                        Kind::Osu => "osu!",
                        Kind::Quaver => "Quaver",
                        Kind::Sm => "Etterna",
                    },
                ),
            };
            let on = if marks { self.ticked.contains(id) } else { id == now };
            let hot = over && self.ui.over(bx, by, bw, 38.);
            p.round(
                bx,
                by,
                bw,
                38.,
                6.,
                if on {
                    WHITE
                } else if hot {
                    LINE
                } else {
                    MID
                },
            );
            let kw = if bw > 200. {
                p.text_width(kind, 13., false) + 10.
            } else {
                0.
            };
            p.text_in(
                name,
                bx + 12.,
                by + 19.,
                bw - 24. - kw,
                15.5,
                on,
                if on { BLACK } else { WHITE },
            );
            if kw > 0. {
                p.text(
                    kind,
                    bx + bw - 12.,
                    by + 19.,
                    13.,
                    false,
                    if on { grey(90) } else { SOFT },
                    Align::Right,
                )
            }
            if hot {
                if self.ui.drag.is_none() {
                    self.peek_at(id, clear.0, clear.1)
                }
                if self.ui.rclick && !id.is_empty() {
                    self.context_menu = Some((Ctx::Skin(id.to_string()), self.ui.x, self.ui.y))
                }
            }
            if over && self.ui.click(bx, by, bw, 38.) {
                hit = Some(id.to_string())
            }
        }
        p.unclip();
        if end > 0. {
            let bh = (lh * lh / full).max(24.);
            p.round(x + w + 3., ly + (lh - bh) * sc / end, 4., bh, 2., grey(90))
        }
        hit
    }

    // ---- your skins
    pub(super) fn open_skins(&mut self, id: Option<String>) {
        self.popup = Popup::Skins;
        self.ticked = id.into_iter().collect();
        self.sure = None;
        self.skin_query.clear();
        self.skin_to = 0.;
        self.ui.released = false;
        self.ui.pressed = false
    }
    pub(super) fn skins_box(&mut self, p: &mut Pen) {
        let (x, y, w, h) = self.popup_box(p, 640., 700.);
        let (ix, iw) = (x + 28., w - 56.);
        p.text("Your skins", ix, y + 38., 28., true, WHITE, Align::Left);
        let n = self.ticked.len();
        if self.ui.button(p, x + w - 28. - 80., y + 16., 80., 44., "Close", false) {
            return self.close();
        }
        let t = if n > 0 {
            format!("{n} picked")
        } else {
            "Click the ones you want.".into()
        };
        p.text(&t, x + w - 124., y + 38., 15., false, SOFT, Align::Right);
        if let Some(id) = self.skin_list(p, ix, y + 76., iw - 8., h - 76. - 132., 2, "", true, (x, x + w)) {
            if !self.ticked.remove(&id) {
                self.ticked.insert(id);
            }
            self.sure = None
        }
        let by = y + h - 116.;
        let half = (iw - 8.) / 2.;
        let q = low(self.skin_query.trim());
        let all: Vec<String> = self
            .st()
            .skins
            .iter()
            .filter(|s| q.is_empty() || low(&s.name).contains(&q))
            .map(|s| s.id.clone())
            .collect();
        let every = !all.is_empty() && all.iter().all(|i| self.ticked.contains(i));
        if self.ui.button(
            p,
            ix,
            by,
            half,
            44.,
            if every {
                "Pick none"
            } else if q.is_empty() {
                "Pick all"
            } else {
                "Pick all found"
            },
            false,
        ) {
            for i in all {
                if every {
                    self.ticked.remove(&i);
                } else {
                    self.ticked.insert(i);
                }
            }
        }
        if n == 0 {
            p.round(ix + half + 8., by, half, 44., 6., grey(32));
            p.text(
                "Delete",
                ix + half * 1.5 + 8.,
                by + 22.,
                16.,
                false,
                grey(90),
                Align::Center,
            )
        } else {
            let sure = self.sure.map_or(false, |t| t.elapsed() < Duration::from_secs(3));
            if self.ui.button(
                p,
                ix + half + 8.,
                by,
                half,
                44.,
                &if sure {
                    format!("Really delete {n}?")
                } else {
                    "Delete".into()
                },
                false,
            ) {
                if sure || n == 1 {
                    let l: Vec<String> = self.ticked.drain().collect();
                    self.delete_skins(l)
                } else {
                    self.sure = Some(Instant::now())
                }
            }
        }
        p.text(
            "Export for",
            ix,
            by + 74.,
            16.,
            false,
            if n == 0 { grey(90) } else { WHITE },
            Align::Left,
        );
        let ew = (iw - 92. - 24.) / 4.;
        for (i, (t, g)) in GAMES.iter().enumerate() {
            let bx = ix + 92. + i as f32 * (ew + 8.);
            if n == 0 {
                p.round(bx, by + 52., ew, 44., 6., grey(32));
                p.text(t, bx + ew / 2., by + 74., 16., false, grey(90), Align::Center)
            } else if self.ui.button(p, bx, by + 52., ew, 44., t, false) {
                let mut l: Vec<String> = self.ticked.iter().cloned().collect();
                if n == 1 && *g != To::AsItWas {
                    return self.export_to(l.remove(0), *g);
                }
                self.export_skins(l, *g, None)
            }
        }
    }

    /// One skin asks for a file name, several ask for a folder.
    pub(super) fn export_skins(&mut self, l: Vec<String>, game: To, to: Option<PathBuf>) {
        self.save();
        let st = Store::open();
        let tx = self.news.0.clone();
        self.popup = Popup::None;
        std::thread::spawn(move || {
            let mut l: Vec<Arc<Skin>> = l
                .iter()
                .filter_map(|i| st.skins.iter().find(|s| s.id == *i).cloned())
                .collect();
            l.sort_by_key(|s| low(&s.name));
            let e = |s: &Skin| game.ext(s);
            let many = l.len() > 1;
            let Some(first) = l.first() else { return };
            let place = to.or_else(|| {
                if many {
                    ask_folder("Where should the skins go?")
                } else {
                    ask_save(&format!("{}.{}", export::file_safe(&first.name), e(first)), e(first))
                }
            });
            let Some(place) = place else { return };
            let (mut ok, mut bad) = (0, vec![]);
            for (i, s) in l.iter().enumerate() {
                let _ = tx.send(News::Toast(if many {
                    format!("Exporting {} of {}", i + 1, l.len())
                } else {
                    "Exporting".into()
                }));
                let mut f = place.clone();
                if many {
                    f = place.join(format!("{}.{}", export::file_safe(&s.name), e(s)));
                    let mut n = 2;
                    while f.exists() {
                        f = place.join(format!("{} {n}.{}", export::file_safe(&s.name), e(s)));
                        n += 1
                    }
                }
                match forge::export(&st, s, game, &f) {
                    Ok(_) => ok += 1,
                    Err(e) => bad.push(format!("{}: {e}", s.name)),
                }
            }
            let mut m = if ok == 0 {
                String::new()
            } else {
                let (n, it) = if ok == 1 {
                    ("the skin".to_string(), "it")
                } else {
                    (format!("{ok} skins"), "them")
                };
                match game {
                    To::Osu => format!("Saved {n}. Double-click to add {it} to osu!."),
                    To::Quaver => format!("Saved {n}. Drag {it} into Quaver to add {it}."),
                    To::Etterna => format!("Saved {n}. Unzip {it} into your Etterna folder."),
                    To::AsItWas => format!("Saved {n}."),
                }
            };
            if !bad.is_empty() {
                m += &format!(" Could not export {}", bad.join(", "))
            }
            let _ = tx.send(News::Toast(m));
        });
    }

    // ---- the builder
    pub(super) fn open_forge(&mut self) {
        let cur = self.cfg().skin.clone();
        let cur = if self.st().skins.iter().any(|s| s.id == cur) {
            cur
        } else {
            self.st().skins.first().map_or(String::new(), |s| s.id.clone())
        };
        if self.make.pick.is_empty() {
            self.make.pick = vec![cur; PARTS.len()]
        }
        if self.make.name.is_empty() {
            self.make.name = "My skin".into()
        }
        self.make.naming = false;
        self.make.due = Some(Instant::now());
        self.make.err.clear();
        self.skin_query.clear();
        self.popup = Popup::Forge;
        self.ui.released = false;
        self.ui.pressed = false
    }

    fn forge_pick(&self) -> HashMap<&'static str, Source> {
        PARTS
            .iter()
            .zip(&self.make.pick)
            .filter_map(|(p, id)| {
                self.st()
                    .skins
                    .iter()
                    .find(|s| s.id == *id)
                    .map(|s| (p.0, Source::new(self.st(), s)))
            })
            .collect()
    }
    pub(super) fn made(&mut self, p: &mut Pen) {
        if let Some((job, r)) = self.made.take() {
            self.make.busy = false;
            if job == self.make.job {
                match r {
                    Ok((mut r, look)) => {
                        let l = std::mem::take(&mut r.images);
                        let n = l.len() as u32;
                        let a = p.add_pictures(l);
                        r.settle(a);
                        if let Some((o, n, _)) = self.make.shown.replace((r, n, look)) {
                            p.drop_pictures(o.first, n)
                        }
                        self.make.err.clear()
                    }
                    Err(e) => self.make.err = e,
                }
            }
        }
    }
    pub(super) fn forge_box(&mut self, p: &mut Pen) {
        let (x, y, w, h) = self.popup_box(p, 1000., 720.);
        let (ix, iw) = (x + 24., w - 48.);
        p.text("Create your own skin", ix, y + 36., 26., true, WHITE, Align::Left);
        if self.ui.button(p, x + w - 24. - 80., y + 14., 80., 44., "Close", false) {
            return self.close();
        }
        let (top, bot) = (y + 74., y + h - 76.);
        let k = {
            let st = self.st();
            st.songs[self.song].charts[st.settings.pick].keys
        };
        let pw = 226f32.min(iw * 0.27);
        let vw = 270f32.min(iw * 0.3);
        let mw = iw - pw - vw - 40.;
        // the parts
        let rh = ((bot - top - 52.) / PARTS.len() as f32).min(62.);
        for (i, (_, label)) in PARTS.iter().enumerate() {
            let ry = top + i as f32 * rh;
            let on = self.make.part == i;
            if self.ui.click(ix, ry, pw, rh - 6.) {
                self.make.part = i
            }
            p.round(
                ix,
                ry,
                pw,
                rh - 6.,
                6.,
                if on {
                    WHITE
                } else if self.ui.over(ix, ry, pw, rh - 6.) {
                    LINE
                } else {
                    MID
                },
            );
            let id = &self.make.pick[i];
            let name = self
                .st()
                .skins
                .iter()
                .find(|s| s.id == *id)
                .map_or("Plain".to_string(), |s| s.name.clone());
            let c = if on { BLACK } else { WHITE };
            let m = ry + (rh - 6.) / 2.;
            p.text(label, ix + 12., m - 10., 16., true, c, Align::Left);
            p.text_in(
                &name,
                ix + 12.,
                m + 11.,
                pw - 24.,
                13.5,
                false,
                if on { grey(80) } else { SOFT },
            )
        }
        let cur = self.make.pick[self.make.part].clone();
        if self
            .ui
            .button(p, ix, bot - 44., pw, 44., "Use this skin for all", false)
        {
            self.make.pick.fill(cur.clone());
            self.make.due = Some(Instant::now())
        }
        // the skins
        let mx = ix + pw + 20.;
        let list_right = mx + mw;
        if let Some(id) = self.skin_list(p, mx, top, mw - 8., bot - top, 1, &cur, false, (x, x + w)) {
            let i = self.make.part;
            self.make.pick[i] = id;
            self.make.due = Some(Instant::now() + Duration::from_millis(60))
        }
        self.peek_skip();
        // what it looks like
        if self.make.due.map_or(false, |t| Instant::now() >= t) && !self.make.busy {
            self.make.due = None;
            self.make.busy = true;
            self.make.job += 1;
            let (job, pick, d, line, tx) = (
                self.make.job,
                self.forge_pick(),
                self.st().dir.join("making").join("look"),
                self.cfg().line_up,
                self.news.0.clone(),
            );
            std::thread::spawn(move || {
                let r = forge::build(&d, "skin:look", "Look", &pick, line)
                    .and_then(|_| Skin::open(d.clone()).ok_or("That did not work.".into()))
                    .map(|s| {
                        let look = s.look(k);
                        (Box::new(skin::prepare(&s, k, &look)), look)
                    });
                let _ = std::fs::remove_dir_all(&d);
                let _ = tx.send(News::Made(job, r));
            });
        }
        let vx = list_right + 20.;
        let vh = bot - top;
        p.rect(vx, top, vw, vh, BLACK);
        let sh = p.height();
        if self
            .make
            .run
            .as_ref()
            .map_or(true, |r| r.0 != k || r.2.elapsed().as_secs_f64() - 0.4 > r.1.end + 0.7)
        {
            self.make.run = Some((k, peek::demo(k, self.cfg().show_judges), Instant::now()))
        }
        {
            let r = self.make.run.as_mut().unwrap();
            let t = r.2.elapsed().as_secs_f64() - 0.4;
            r.1.update(t)
        }
        if let Some((r, _, look)) = self.make.shown.as_ref().filter(|s| s.0.key_count == k) {
            let mut look = look.clone();
            look.x = 0.5;
            for q in [&mut look.combo, &mut look.judge] {
                q.x = 0.5
            }
            for q in [&mut look.error, &mut look.score, &mut look.counts, &mut look.health] {
                q.on = false
            }
            let wide = look.lane * sh / 480. * (k as f32 + 0.3);
            let z = (vw / wide).min(vh / sh);
            let vsh = vh / z;
            let look = Look {
                line: look.line,
                ..look
            };
            let set = self.cfg();
            p.clip(vx, top, vw, vh);
            p.place(vx, top + (vh - sh * z) / 2., z);
            let _ = vsh;
            field::draw(
                p,
                &field::Frame {
                    run: &self.make.run.as_ref().unwrap().1,
                    look: &look,
                    skin: Some(r),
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
                vw / z,
                sh,
            );
            p.unplace();
            p.unclip()
        } else if self.make.err.is_empty() {
            p.text("Loading", vx + vw / 2., top + vh / 2., 15., false, SOFT, Align::Center)
        }
        if !self.make.err.is_empty() {
            for (i, l) in p.wrap(&self.make.err.clone(), vw - 24., 14., false).iter().enumerate() {
                p.text(l, vx + 12., top + 24. + i as f32 * 20., 14., false, WHITE, Align::Left)
            }
        } else if self.make.busy || self.make.due.is_some() {
            p.loud("Updating", vx + vw - 10., top + 16., 13., SOFT, Align::Right)
        }
        // the name
        let by = bot + 16.;
        let nw = iw - 150.;
        if self.ui.pressed && self.ui.over(ix, by, nw, 44.) {
            self.make.naming = true
        }
        let on = self.make.naming;
        p.round(ix, by, nw, 44., 6., BLACK);
        p.outline(
            ix,
            by,
            nw,
            44.,
            6.,
            if on { 2. } else { 1. },
            if on { WHITE } else { LINE },
        );
        let t = self.make.name.clone();
        if t.is_empty() && !on {
            p.text("Name", ix + 14., by + 22., 16., false, grey(120), Align::Left)
        }
        p.text_in(&t, ix + 14., by + 22., nw - 28., 16., false, WHITE);
        if on && self.frame / 60 % 2 == 0 {
            let tw = p.text_width(&t, 16., false).min(nw - 28.);
            p.rect(ix + 15. + tw, by + 12., 2., 20., WHITE)
        }
        if self.ui.button(p, ix + iw - 142., by, 142., 44., "Create", true) {
            self.forge_done()
        }
    }
    pub(super) fn forge_done(&mut self) {
        let name = self.make.name.trim().to_string();
        if name.is_empty() {
            self.make.err = "Give it a name first.".into();
            return;
        }
        let mut full = name.clone();
        let mut n = 2;
        while self
            .st()
            .skins
            .iter()
            .any(|s| s.id == format!("skin:{full}") || s.name == full)
        {
            full = format!("{name} {n}");
            n += 1
        }
        let id = format!("skin:{full}");
        let (d, pick, line, tx) = (
            self.st().skin_dir(&id),
            self.forge_pick(),
            self.cfg().line_up,
            self.news.0.clone(),
        );
        if pick.is_empty() {
            self.make.err = "One asset is required.".into();
            return;
        }
        self.close();
        self.toast = Some(("Making your skin".into(), Instant::now()));
        std::thread::spawn(move || {
            let r = forge::build(&d, &id, &full, &pick, line);
            if r.is_err() {
                let _ = std::fs::remove_dir_all(&d);
            }
            let _ = tx.send(News::Forged(r.map(|_| (id, full))));
        });
    }
    pub(super) fn forged(&mut self, r: Result<(String, String), String>) {
        let m = match r {
            Ok((id, name)) => {
                if let Some(st) = &mut self.store {
                    st.load_skins();
                    st.settings.skin = id
                }
                self.make.name.clear();
                self.save();
                format!("{name} is in use. You can choose single pictures in Customize.")
            }
            Err(e) => format!("Could not make the skin. {e}"),
        };
        self.toast = Some((m, Instant::now()))
    }

    // ---- deleting, and taking it back
    fn bin(&self, d: &std::path::Path) -> Option<(PathBuf, PathBuf)> {
        let t = self.st().dir.join("trash");
        let _ = std::fs::create_dir_all(&t);
        let to = t.join(format!(
            "{}-{}",
            d.file_name()?.to_string_lossy(),
            SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_nanos()
        ));
        std::fs::rename(d, &to).ok()?;
        Some((to, d.into()))
    }
    pub(super) fn delete_songs(&mut self, mut l: Vec<usize>, what: String) {
        l.retain(|&i| self.st().songs[i].id.starts_with("own"));
        l.sort();
        l.dedup();
        if l.is_empty() {
            return;
        }
        let here = self.st().songs[self.song].id.clone();
        let mut gone = vec![];
        for i in l.into_iter().rev() {
            let d = self.st().song_dir(&self.st().songs[i].id);
            if let Some(g) = self.bin(&d) {
                gone.push(g);
                self.store.as_mut().unwrap().songs.remove(i);
            }
        }
        let n = gone.len();
        if n == 0 {
            self.toast = Some((
                "Could not delete that. Check for open instances of the folder.".into(),
                Instant::now(),
            ));
            return;
        }
        self.gone.push(Gone::Songs(gone, what.clone()));
        let at = self.st().songs.iter().position(|s| s.id == here);
        self.settle(at);
        self.toast = Some((
            format!(
                "Deleted {what}. Ctrl+Z brings {} back.",
                if n == 1 { "it" } else { "them" }
            ),
            Instant::now(),
        ))
    }

    /// The song list changed: keeps the song you were on, or goes to the nearest one.
    fn settle(&mut self, at: Option<usize>) {
        let n = self.st().songs.len();
        self.mini = None;
        self.sure = None;
        self.close();
        match at {
            Some(i) => {
                self.song = i;
                self.layout();
                self.centre()
            }
            None => {
                let i = self.song.min(n - 1);
                self.song = i;
                self.set().pick = 0;
                self.select(i, 0);
                self.fetch()
            }
        }
        self.save()
    }
    pub(super) fn delete_chart(&mut self, i: usize, c: usize) {
        let s = &self.st().songs[i];
        if !s.charts[c].editable {
            return;
        }
        if s.charts.len() == 1 {
            let t = s.title.clone();
            return self.delete_songs(vec![i], t);
        }
        let (id, ch) = (s.id.clone(), s.charts[c].clone());
        let t = format!("{}K {}", ch.keys, ch.name);
        self.store.as_mut().unwrap().drop_chart(i, c);
        self.gone.push(Gone::Chart(id, ch, c));
        if i == self.song {
            let n = self.st().songs[i].charts.len();
            let q = self.set();
            if q.pick > c || q.pick >= n {
                q.pick = q.pick.saturating_sub(1)
            }
        }
        self.mini = None;
        self.sure = None;
        self.close();
        self.layout();
        self.centre();
        self.toast = Some((format!("Deleted {t}. Ctrl+Z brings it back."), Instant::now()))
    }
    pub(super) fn delete_skins(&mut self, l: Vec<String>) {
        let mut gone = vec![];
        let mut last = String::new();
        for id in l {
            let Some(s) = self.st().skins.iter().find(|s| s.id == id).cloned() else {
                continue;
            };
            if let Some(g) = self.bin(&s.dir) {
                gone.push(g);
                last = s.name.clone();
                if self.cfg().skin == id {
                    self.set().skin.clear()
                }
            }
        }
        if gone.is_empty() {
            return;
        }
        let n = gone.len();
        self.gone.push(Gone::Skins(gone));
        self.store.as_mut().unwrap().load_skins();
        self.sure = None;
        self.make.pick.clear();
        self.save();
        self.toast = Some((
            format!(
                "Deleted {}. Ctrl+Z brings {} back.",
                if n == 1 { last } else { format!("{n} skins") },
                if n == 1 { "it" } else { "them" }
            ),
            Instant::now(),
        ))
    }
    pub(super) fn undelete(&mut self) {
        let Some(g) = self.gone.pop() else { return };
        let back = |l: &[(PathBuf, PathBuf)]| {
            l.iter()
                .filter(|(a, b)| !b.exists() && std::fs::rename(a, b).is_ok())
                .count()
        };
        let m = match g {
            Gone::Songs(l, what) => {
                back(&l);
                let mut at = None;
                for (_, d) in &l {
                    if let Some(s) = Store::load_song(d) {
                        let st = self.store.as_mut().unwrap();
                        at = Some(st.songs.len());
                        st.songs.push(s)
                    }
                }
                if let Some(i) = at {
                    self.select(i, 0)
                }
                format!("{what} is back.")
            }
            Gone::Skins(l) => {
                let n = back(&l);
                self.store.as_mut().unwrap().load_skins();
                format!("{n} skin{} back.", if n == 1 { " is" } else { "s are" })
            }
            Gone::Chart(id, c, at) => {
                let Some(i) = self.st().songs.iter().position(|s| s.id == id) else {
                    return;
                };
                let t = format!("{}K {}", c.keys, c.name);
                let st = self.store.as_mut().unwrap();
                let n = at.min(st.songs[i].charts.len());
                st.songs[i].charts.insert(n, c);
                let mut s = st.songs[i].clone();
                let _ = st.keep_song(&mut s, None, &[]);
                self.select(i, n);
                format!("{t} is back.")
            }
        };
        self.save();
        self.layout();
        self.centre();
        self.toast = Some((m, Instant::now()))
    }

    // ---- the right-click menu
    pub(super) fn ctx_menu(&mut self, p: &mut Pen) {
        let Some((what, mx, my)) = self.context_menu.clone() else {
            return;
        };
        let st = self.st();
        let ok = match &what {
            Ctx::Song(i) => *i < st.songs.len(),
            Ctx::Chart(i, j) => st.songs.get(*i).map_or(false, |s| *j < s.charts.len()),
            Ctx::Pack(_) => true,
            Ctx::Skin(id) => st.skins.iter().any(|s| s.id == *id),
        };
        if !ok || self.scene != Scene::Menu {
            self.context_menu = None;
            return;
        }
        let has = |l: &Vec<String>, x: &str| l.iter().any(|y| y == x);
        let (title, items): (String, Vec<(&str, u8)>) = match &what {
            Ctx::Song(i) => {
                let s = &st.songs[*i];
                let mut l = vec![
                    ("Play", 0),
                    ("Watch autoplay", 1),
                    ("Edit chart", 2),
                    (
                        if has(&st.settings.starred, &s.id) {
                            "Remove star"
                        } else {
                            "Star"
                        },
                        3,
                    ),
                    (
                        if has(&st.settings.pinned, &s.id) {
                            "Unpin"
                        } else {
                            "Pin to the top"
                        },
                        4,
                    ),
                    ("Move to folder", 5),
                    ("Export", 6),
                ];
                if s.id.starts_with("own") {
                    l.push(("Delete song", 9))
                }
                (s.title.clone(), l)
            }
            Ctx::Chart(i, j) => {
                let s = &st.songs[*i];
                let c = &s.charts[*j];
                let mut l = vec![
                    ("Play", 0),
                    ("Watch autoplay", 1),
                    (if c.editable { "Edit chart" } else { "Edit a copy" }, 2),
                    ("Export this chart", 7),
                ];
                if c.editable {
                    l.push(("Delete chart", 9))
                }
                (format!("{}K {}", c.keys, c.name), l)
            }
            Ctx::Pack(n) => (
                tail(n).into(),
                vec![
                    (if self.is_open(n) { "Close" } else { "Open" }, 0),
                    (
                        if has(&st.settings.pinned, &format!("pack:{n}")) {
                            "Unpin"
                        } else {
                            "Pin to the top"
                        },
                        4,
                    ),
                    ("Rename or move", 5),
                    ("Remove folder, keep songs", 8),
                    ("Delete folder and songs", 9),
                ],
            ),
            Ctx::Skin(id) => (
                st.skins
                    .iter()
                    .find(|s| s.id == *id)
                    .map_or(String::new(), |s| s.name.clone()),
                vec![
                    ("Use this skin", 0),
                    ("Customize it", 2),
                    ("Export for osu!", 6),
                    ("Export for Quaver", 7),
                    ("Export for Etterna", 8),
                    ("Export as it was", 10),
                    ("Delete skin", 9),
                ],
            ),
        };
        let sure = self.sure.map_or(false, |t| t.elapsed() < Duration::from_secs(4));
        let w = 236.;
        let h = 40. + items.len() as f32 * 38. + 8.;
        let (x, y) = (
            mx.min(p.width() - w - 8.),
            if my + h > p.height() - 8. { (my - h).max(8.) } else { my },
        );
        p.round(x, y, w, h, 8., PANEL);
        p.outline(x, y, w, h, 8., 1.5, grey(90));
        p.text_in(&title, x + 14., y + 21., w - 28., 13.5, false, SOFT);
        let mut pick = None;
        for (n, (t, k)) in items.iter().enumerate() {
            let iy = y + 40. + n as f32 * 38.;
            if self.ui.over(x + 6., iy, w - 12., 36.) {
                p.round(x + 6., iy, w - 12., 36., 6., LINE);
                self.ui.hand = true;
                if self.ui.released {
                    pick = Some(*k)
                }
            }
            let t = if *k == 9 && sure && matches!(what, Ctx::Pack(_)) {
                "Really delete all of it?"
            } else {
                t
            };
            p.text(t, x + 16., iy + 18., 16., false, WHITE, Align::Left)
        }
        let Some(k) = pick else {
            if (self.ui.pressed || self.ui.rclick) && !self.ui.over(x, y, w, h) && !self.ctx_new {
                self.context_menu = None
            }
            self.ctx_new = false;
            return;
        };
        if k == 9 {
            if let Ctx::Pack(_) = &what {
                if !sure {
                    self.sure = Some(Instant::now());
                    return;
                }
            }
        }
        self.context_menu = None;
        self.sure = None;
        self.ui.released = false;
        self.ui.pressed = false;
        match what {
            Ctx::Song(i) => {
                let here = i == self.song;
                if !here && !matches!(k, 3 | 4 | 9) {
                    let a = self.alike(i);
                    self.select(i, a)
                }
                match k {
                    0 | 1 => self.start(k == 1),
                    2 => self.edit_soon(),
                    3 | 4 => {
                        let id = self.st().songs[i].id.clone();
                        self.mark(k == 3, id)
                    }
                    5 => {
                        self.box_in = {
                            let st = self.st();
                            st.folder_of(&st.songs[i])
                        };
                        self.popup = Popup::Move
                    }
                    6 => {
                        self.one = false;
                        self.popup = Popup::Export
                    }
                    _ => {
                        let t = self.st().songs[i].title.clone();
                        self.delete_songs(vec![i], t)
                    }
                }
            }
            Ctx::Chart(i, j) => {
                if k != 9 && (i != self.song || j != self.pick()) {
                    self.select(i, j)
                }
                match k {
                    0 | 1 => self.start(k == 1),
                    2 => self.edit_soon(),
                    7 => {
                        self.one = true;
                        self.popup = Popup::Export
                    }
                    _ => self.delete_chart(i, j),
                }
            }
            Ctx::Pack(n) => match k {
                0 => self.toggle(&n),
                4 => self.mark(false, format!("pack:{n}")),
                5 => {
                    self.popup = Popup::Folder;
                    self.box_text = tail(&n).into();
                    self.box_in = up(&n);
                    self.box_of = Some(n)
                }
                8 => {
                    self.move_path(&n, &up(&n));
                    self.save();
                    self.layout();
                    self.centre()
                }
                _ => {
                    let l: Vec<usize> = {
                        let st = self.st();
                        (0..st.songs.len())
                            .filter(|&i| inside(&st.folder_of(&st.songs[i]), &n))
                            .collect()
                    };
                    let c = l.len();
                    self.delete_songs(
                        l,
                        format!("{} with {c} song{}", tail(&n), if c == 1 { "" } else { "s" }),
                    );
                    let s = self.set();
                    s.folders.retain(|f| !inside(f, &n));
                    self.save();
                    self.layout();
                    self.centre()
                }
            },
            Ctx::Skin(id) => match k {
                0 | 2 => {
                    self.set().skin = id;
                    self.mini = None;
                    self.save();
                    if k == 2 {
                        self.close();
                        self.customize()
                    }
                }
                6 => self.export_to(id, To::Osu),
                7 => self.export_to(id, To::Quaver),
                8 => self.export_to(id, To::Etterna),
                10 => self.export_skins(vec![id], To::AsItWas, None),
                _ => {
                    self.ticked.remove(&id);
                    self.delete_skins(vec![id])
                }
            },
        }
    }

    /// Plays as soon as the song is loaded.
    pub(super) fn start(&mut self, auto: bool) {
        if self.pcm.is_some() {
            self.begin(auto)
        } else {
            self.start_next = Some(auto)
        }
    }

    fn edit_soon(&mut self) {
        if self.pcm.is_some() {
            let c = self.pick();
            self.compose(c)
        } else {
            self.edit_next = true
        }
    }
}
pub(super) fn ask_folder(_title: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        return rfd::FileDialog::new().set_title(_title).pick_folder();
    }

    #[allow(unreachable_code)]
    None
}
