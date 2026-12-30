//! The right-click menu. Everything it needs to ask, like a folder or a name, it asks right inside the menu.
use super::*;
use crate::forge::To;

#[derive(Clone, PartialEq)]
pub enum Ctx {
    Song(usize),
    /// All the selected ones.
    Songs(Vec<usize>),
    Chart(usize, usize),
    /// The same as a chart, plus what the "More" button has.
    More(usize, usize),
    Pack(String),
    Skin(String),
    NewFolder,
}

/// Which list the menu is showing.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Page {
    #[default]
    Main,
    Folders,
    Name,
    Rename,
    Export,
    Keys,
}

#[derive(Clone, PartialEq)]
enum Act {
    Go(Page),
    /// Turns the row into a text box.
    Type,
    /// The text box itself.
    Box,
    /// Done with the text box.
    Done,
    /// This folder.
    Into(String),
    Export(export::Kind),
    Do(What),
}

#[derive(Clone, Copy, PartialEq)]
enum What {
    Play(bool),
    Edit,
    Star,
    Pin,
    Open,
    Unpack,
    Delete,
    DeleteSong,
    Keys(usize),
    Use,
    Skin(To),
}

const ROW: f32 = 38.;

impl Core {
    pub(super) fn open_ctx(&mut self, what: Ctx, x: f32, y: f32) {
        self.ctx_page = if what == Ctx::NewFolder { Page::Name } else { Page::Main };
        self.ctx_typing = what == Ctx::NewFolder;
        self.ctx_scroll = 0.;
        self.box_text.clear();
        self.context_menu = Some((what, x, y));
        self.ctx_new = true;
        self.sure = None
    }

    /// Escape: one step back, or away with it.
    pub(super) fn ctx_back(&mut self) {
        let new = matches!(self.context_menu, Some((Ctx::NewFolder, ..)));
        if self.ctx_typing && self.ctx_page == Page::Folders {
            self.ctx_typing = false
        } else if self.ctx_page != Page::Main && !new {
            self.ctx_page = Page::Main;
            self.ctx_typing = false;
            self.ctx_scroll = 0.
        } else {
            self.context_menu = None;
            self.ctx_typing = false
        }
    }

    fn ctx_rows(&self, what: &Ctx) -> (String, Vec<(String, Act, bool)>) {
        let st = self.st();
        let set = &st.settings;
        let has = |l: &Vec<String>, x: &str| l.iter().any(|y| y == x);
        let mut l: Vec<(String, Act, bool)> = vec![];
        let mut add = |t: &str, a: Act| l.push((t.to_string(), a, false));
        let typed = self.ctx_typing;
        let title = match self.ctx_page {
            Page::Main => match what {
                Ctx::Song(i) => {
                    let s = &st.songs[*i];
                    add("Play", Act::Do(What::Play(false)));
                    add("Watch autoplay", Act::Do(What::Play(true)));
                    add("Edit chart", Act::Do(What::Edit));
                    add("Move to folder", Act::Go(Page::Folders));
                    add("Export", Act::Go(Page::Export));
                    if s.id.starts_with("own") {
                        add("Delete song", Act::Do(What::Delete))
                    }
                    st.big_title(s).to_string()
                }
                Ctx::Songs(l) => {
                    add("Move to folder", Act::Go(Page::Folders));
                    add("Export", Act::Go(Page::Export));
                    let sure = self.sure.map_or(false, |t| t.elapsed() < Duration::from_secs(4));
                    let t = format!(
                        "{} {} songs{}",
                        if sure { "Really delete" } else { "Delete" },
                        l.len(),
                        if sure { "?" } else { "" }
                    );
                    add(&t, Act::Do(What::Delete));
                    format!("{} songs", l.len())
                }
                Ctx::Chart(i, j) | Ctx::More(i, j) => {
                    let s = &st.songs[*i];
                    let c = &s.charts[*j];
                    if matches!(what, Ctx::More(..)) {
                        add("New empty chart", Act::Go(Page::Keys));
                        add("Move to folder", Act::Go(Page::Folders));
                    } else {
                        add("Play", Act::Do(What::Play(false)));
                        add("Watch autoplay", Act::Do(What::Play(true)));
                        add(
                            if c.editable { "Edit chart" } else { "Edit a copy" },
                            Act::Do(What::Edit),
                        );
                    }
                    add("Export", Act::Go(Page::Export));
                    if c.editable {
                        add("Delete chart", Act::Do(What::Delete))
                    }
                    if matches!(what, Ctx::More(..)) && s.id.starts_with("own") {
                        add("Delete song", Act::Do(What::DeleteSong))
                    }
                    format!("{}K {}", c.keys, c.name)
                }
                Ctx::Pack(n) => {
                    add(if self.is_open(n) { "Close" } else { "Open" }, Act::Do(What::Open));
                    let on = has(&set.pinned, &format!("pack:{n}"));
                    add(if on { "Unpin" } else { "Pin to the top" }, Act::Do(What::Pin));
                    add("Rename", Act::Go(Page::Rename));
                    add("Move to folder", Act::Go(Page::Folders));
                    add("New folder", Act::Go(Page::Name));
                    add("Remove folder, keep songs", Act::Do(What::Unpack));
                    let sure = self.sure.map_or(false, |t| t.elapsed() < Duration::from_secs(4));
                    let t = if sure {
                        "Really delete all of it?"
                    } else {
                        "Delete folder and songs"
                    };
                    add(t, Act::Do(What::Delete));
                    tail(n).into()
                }
                Ctx::Skin(id) => {
                    let on = has(&set.starred, id);
                    add(if on { "Remove star" } else { "Star" }, Act::Do(What::Star));
                    add("Use this skin", Act::Do(What::Use));
                    add("Customize it", Act::Do(What::Edit));
                    add("Export for osu!", Act::Do(What::Skin(To::Osu)));
                    add("Export for Quaver", Act::Do(What::Skin(To::Quaver)));
                    add("Export for Etterna", Act::Do(What::Skin(To::Etterna)));
                    add("Export as it was", Act::Do(What::Skin(To::AsItWas)));
                    add("Delete skin", Act::Do(What::Delete));
                    let s = st.skins.iter().find(|s| s.id == *id);
                    s.map_or(String::new(), |s| s.name.clone())
                }
                Ctx::NewFolder => String::new(),
            },
            Page::Folders => {
                if typed {
                    add("", Act::Box);
                    add("Create", Act::Done)
                } else {
                    add("New folder", Act::Type)
                }
                let (now, not) = match what {
                    Ctx::Pack(n) => (up(n), Some(n)),
                    Ctx::Song(i) | Ctx::Chart(i, _) | Ctx::More(i, _) => (st.folder_of(&st.songs[*i]), None),
                    _ => (String::new(), None),
                };
                l.push(("No folder".into(), Act::Into(String::new()), now.is_empty()));
                for f in st.all_folders() {
                    if not.map_or(true, |n| !inside(&f, n)) {
                        l.push((f.replace('/', " > "), Act::Into(f.clone()), now == f))
                    }
                }
                "Move to folder".into()
            }
            Page::Name | Page::Rename => {
                add("", Act::Box);
                let new = self.ctx_page == Page::Name;
                add(if new { "Create" } else { "Rename" }, Act::Done);
                if new { "New folder" } else { "Rename" }.into()
            }
            Page::Export => {
                for (t, k) in [
                    ("osu!  .osz", export::Kind::Osu),
                    ("Quaver  .qp", export::Kind::Quaver),
                    ("Etterna  .zip", export::Kind::Etterna),
                    ("Featherkey  .txt", export::Kind::Own),
                ] {
                    add(t, Act::Export(k))
                }
                match what {
                    Ctx::Chart(i, j) => {
                        let c = &st.songs[*i].charts[*j];
                        format!("Export {}K {}", c.keys, c.name)
                    }
                    Ctx::Song(i) | Ctx::More(i, _) => {
                        let l = st.members(*i);
                        let charts = l.iter().flat_map(|&i| &st.songs[i].charts);
                        let n = charts.filter(|c| !c.notes.is_empty()).count();
                        if n == 1 {
                            "Export 1 chart".into()
                        } else {
                            format!("Export all {n} charts")
                        }
                    }
                    Ctx::Songs(l) => format!("Export {} songs", l.len()),
                    _ => String::new(),
                }
            }
            Page::Keys => {
                for k in [4, 5, 6, 7] {
                    add(&format!("{k}K"), Act::Do(What::Keys(k)))
                }
                "New empty chart".into()
            }
        };
        (title, l)
    }

    pub(super) fn ctx_menu(&mut self, p: &mut Pen) {
        let Some((what, mx, my)) = self.context_menu.clone() else {
            return;
        };
        let st = self.st();
        let ok = match &what {
            Ctx::Song(i) => *i < st.songs.len(),
            Ctx::Songs(l) => l.iter().all(|i| *i < st.songs.len()),
            Ctx::Chart(i, j) | Ctx::More(i, j) => st.songs.get(*i).map_or(false, |s| *j < s.charts.len()),
            Ctx::Pack(_) | Ctx::NewFolder => true,
            Ctx::Skin(id) => st.skins.iter().any(|s| s.id == *id),
        };
        if !ok || self.scene != Scene::Menu {
            self.context_menu = None;
            return;
        }
        // the click that opened it isn't a click in it
        let new = std::mem::take(&mut self.ctx_new);
        let (title, rows) = self.ctx_rows(&what);
        let w = 256.;
        let fits = (((p.height() - 64.) / ROW).floor() as usize).min(12);
        let view = rows.len().min(fits) as f32 * ROW;
        let end = rows.len() as f32 * ROW - view;
        let h = 48. + view;
        let x = mx.min(p.width() - w - 8.).max(8.);
        let y = my.min(p.height() - h - 8.).max(8.);
        self.ctx_scroll = (self.ctx_scroll - if self.ui.over(x, y, w, h) { self.ui.wheel } else { 0. }).clamp(0., end);
        p.round(x, y, w, h, 8., PANEL);
        p.outline(x, y, w, h, 8., 1.5, grey(90));
        let back = self.ctx_page != Page::Main && what != Ctx::NewFolder;
        if back {
            let hot = self.ui.over(x + 6., y + 4., w - 12., 34.);
            if hot {
                p.round(x + 6., y + 4., w - 12., 34., 6., LINE);
                self.ui.hand = true
            }
            p.text("<", x + 16., y + 21., 15., true, WHITE, Align::Left);
            p.text_in(&title, x + 34., y + 21., w - 48., 13.5, false, SOFT);
            if hot && self.ui.released && !new {
                self.ctx_typing = false;
                self.ctx_back();
                return;
            }
        } else {
            p.text_in(&title, x + 14., y + 21., w - 28., 13.5, false, SOFT)
        }
        let top = y + 40.;
        let mut hit = None;
        p.clip(x, top, w, view);
        for (n, (t, act, on)) in rows.iter().enumerate() {
            let ry = top + n as f32 * ROW - self.ctx_scroll;
            if ry + ROW <= top || ry >= top + view {
                continue;
            }
            let (bx, bw) = (x + 6., w - 12.);
            if *act == Act::Box {
                p.round(bx, ry, bw, 36., 6., BLACK);
                p.outline(bx, ry, bw, 36., 6., 2., WHITE);
                let t = self.box_text.clone();
                if t.is_empty() {
                    p.text("Name", bx + 12., ry + 18., 16., false, grey(120), Align::Left)
                }
                p.clip(bx + 6., ry, bw - 12., 36.);
                let tw = p.text_width(&t, 16., false);
                let tx = bx + 10. - (tw - bw + 26.).max(0.);
                p.text(&t, tx, ry + 18., 16., false, WHITE, Align::Left);
                if self.frame / 60 % 2 == 0 {
                    p.rect(tx + tw + 1., ry + 9., 2., 18., WHITE)
                }
                p.unclip();
                continue;
            }
            let hot = self.ui.over(bx, ry, bw, 36.) && self.ui.over(x, top, w, view);
            if *on {
                p.round(bx, ry, bw, 36., 6., WHITE)
            } else if hot {
                p.round(bx, ry, bw, 36., 6., LINE)
            }
            if hot {
                self.ui.hand = true;
                if self.ui.released && !new {
                    hit = Some(act.clone())
                }
            }
            let c = if *on { BLACK } else { WHITE };
            let more = matches!(act, Act::Go(_));
            p.text_in(t, x + 16., ry + 18., w - if more { 48. } else { 32. }, 16., *on, c);
            if more {
                p.text(">", x + w - 16., ry + 18., 14., true, SOFT, Align::Right)
            }
        }
        p.unclip();
        if end > 0. {
            let bar = (view * view / (view + end)).max(24.);
            let by = top + (view - bar) * self.ctx_scroll / end;
            p.round(x + w - 5., by, 3., bar, 1.5, grey(90))
        }
        if let Some(act) = hit {
            self.ui.released = false;
            self.ui.pressed = false;
            self.ctx_do(what, act)
        } else if (self.ui.pressed || self.ui.rclick) && !self.ui.over(x, y, w, h) && !new {
            self.context_menu = None;
            self.ctx_typing = false
        }
    }

    /// Enter in the text box.
    pub(super) fn ctx_enter(&mut self) {
        if let (Some((what, ..)), true) = (self.context_menu.clone(), self.ctx_typing) {
            self.ctx_do(what, Act::Done)
        }
    }

    fn ctx_do(&mut self, what: Ctx, act: Act) {
        match act {
            Act::Box => return,
            Act::Go(page) => {
                self.ctx_page = page;
                self.ctx_scroll = 0.;
                self.ctx_typing = matches!(page, Page::Name | Page::Rename);
                self.box_text = match (&what, page) {
                    (Ctx::Pack(n), Page::Rename) => tail(n).into(),
                    _ => String::new(),
                };
                return;
            }
            Act::Type => {
                self.ctx_typing = true;
                return;
            }
            Act::Do(What::Delete) if matches!(what, Ctx::Pack(_) | Ctx::Songs(_)) => {
                if !self.sure.map_or(false, |t| t.elapsed() < Duration::from_secs(4)) {
                    self.sure = Some(Instant::now());
                    return;
                }
            }
            Act::Done if self.box_text.trim().is_empty() => return,
            _ => {}
        }
        self.context_menu = None;
        self.ctx_typing = false;
        self.sure = None;
        match act {
            Act::Done => {
                let (place, old) = match &what {
                    Ctx::Pack(n) if self.ctx_page == Page::Rename => (up(n), Some(n.as_str())),
                    Ctx::Pack(n) if self.ctx_page == Page::Name => (n.clone(), None),
                    _ => (String::new(), None),
                };
                let f = self.keep_folder(&place, old);
                if self.ctx_page == Page::Folders {
                    self.put_in(&what, f)
                }
            }
            Act::Into(f) => self.put_in(&what, f),
            Act::Export(k) => {
                // a chart alone, a song with everything in it
                let songs = match what {
                    Ctx::Chart(i, j) => vec![(i, vec![j])],
                    Ctx::Song(i) | Ctx::More(i, _) => self.whole_song(i),
                    Ctx::Songs(l) => return self.export_many(l, k, None),
                    _ => return,
                };
                self.export(songs, k, None)
            }
            Act::Do(d) => self.ctx_run(what, d),
            _ => {}
        }
    }

    /// Picks the song or chart the menu is about.
    fn ctx_pick(&mut self, what: &Ctx) {
        match *what {
            Ctx::Song(i) if i != self.song => {
                let a = self.alike(i);
                self.select(i, a)
            }
            Ctx::Chart(i, j) if i != self.song || j != self.pick() => self.select(i, j),
            _ => {}
        }
    }

    /// Moves a song, or a folder with everything in it.
    fn put_in(&mut self, what: &Ctx, f: String) {
        match what {
            Ctx::Song(i) | Ctx::Chart(i, _) | Ctx::More(i, _) => {
                let id = self.st().whole(&self.st().songs[*i].id).to_string();
                self.set().folder_of.insert(id, f);
                self.open_to(*i);
                self.save();
                self.layout();
                self.centre()
            }
            Ctx::Songs(l) => {
                let st = self.st();
                let ids: Vec<String> = l.iter().map(|&i| st.whole(&st.songs[i].id).to_string()).collect();
                for id in ids {
                    self.set().folder_of.insert(id, f.clone());
                }
                self.open_to(self.song);
                self.save();
                self.layout();
                self.centre()
            }
            Ctx::Pack(n) => {
                self.box_text = tail(n).into();
                self.keep_folder(&f, Some(n));
            }
            _ => {}
        }
    }

    fn ctx_run(&mut self, what: Ctx, d: What) {
        if !matches!(d, What::Star | What::Pin | What::Delete) {
            self.ctx_pick(&what)
        }
        match (what, d) {
            (Ctx::Song(_) | Ctx::Chart(..), What::Play(auto)) => self.start(auto),
            (Ctx::Song(_) | Ctx::Chart(..), What::Edit) => self.edit_soon(),
            (Ctx::Song(i), What::Delete) | (Ctx::More(i, _), What::DeleteSong) => {
                let st = self.st();
                let (l, t) = (st.members(i), st.big_title(&st.songs[i]).to_string());
                self.delete_songs(l, t)
            }
            (Ctx::Songs(songs), What::Delete) => {
                let l: Vec<usize> = songs.iter().flat_map(|&i| self.st().members(i)).collect();
                self.picked.clear();
                self.delete_songs(l, format!("{} songs", songs.len()))
            }
            (Ctx::Chart(i, j) | Ctx::More(i, j), What::Delete) => self.delete_chart(i, j),
            (Ctx::More(..), What::Keys(k)) => self.new_chart(k),
            (Ctx::Pack(n), What::Open) => self.toggle(&n),
            (Ctx::Pack(n), What::Pin) => self.mark(false, format!("pack:{n}")),
            (Ctx::Pack(n), What::Unpack) => {
                self.move_path(&n, &up(&n));
                self.save();
                self.layout();
                self.centre()
            }
            (Ctx::Pack(n), What::Delete) => {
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
                self.set().folders.retain(|f| !inside(f, &n));
                self.save();
                self.layout();
                self.centre()
            }
            (Ctx::Skin(id), What::Use | What::Edit) => {
                self.set().skin = id;
                self.mini = None;
                self.save();
                if d == What::Edit {
                    self.popup = Popup::None;
                    self.customize()
                }
            }
            (Ctx::Skin(id), What::Star) => self.star_skin(&id),
            (Ctx::Skin(id), What::Skin(To::AsItWas)) => self.export_skins(vec![id], To::AsItWas, None),
            (Ctx::Skin(id), What::Skin(game)) => self.export_to(id, game),
            (Ctx::Skin(id), What::Delete) => {
                self.ticked.remove(&id);
                self.delete_skins(vec![id])
            }
            _ => {}
        }
    }
}
