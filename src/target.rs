//! Export with a preview: Customize shows a skin the way another game does, and what you change there is only for that
//! game. It is remembered, so the next export starts where you left off.
use super::{make::ask_folder, *};
use crate::{
    forge::{self, Source, To},
    games,
};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// The game Customize is showing right now.
pub(super) struct Target {
    pub game: To,
    pub keys: usize,
    /// The skin you use yourself, to go back to.
    own: String,
    /// The exported skin opened again, and what it was made of.
    view: Option<View>,
    /// What `view` shows or will show, and since when it hasn't changed.
    wanted: Option<(Look, usize)>,
    asked: Option<(Look, usize)>,
    since: Instant,
    pub job: u64,
    busy: bool,
    replace: Option<Instant>,
    /// Whether Customize was open before, to go back to it.
    pub back: bool,
    saving: bool,
}

struct View {
    ready: Box<Ready>,
    pictures: u32,
    look: Look,
    of: (Look, usize),
}

/// How putting a skin into a game went.
pub(super) enum Put {
    Done,
    Exists,
    NoGame,
    Failed(String),
}

/// The parts a game shows that a skin can change: their names, and the sizes they can have.
pub(super) fn parts(game: To) -> Vec<(&'static str, &'static str, f32, f32)> {
    let mut l = vec![("lanes", "Lanes and notes", 20., 160.)];
    match game {
        To::Quaver => l.extend([
            ("combo", "Combo", 16., 120.),
            ("judge", "Hit name", 12., 80.),
            ("error", "Timing bar", 80., 600.),
            ("score", "Accuracy", 14., 90.),
            ("points", "Score", 8., 90.),
            ("rating", "Rating", 8., 90.),
            ("kps", "Keys per second", 8., 90.),
            ("time", "Song time", 8., 90.),
            ("health", "Health bar", 80., 600.),
            ("counts", "Hit counts", 12., 36.),
        ]),
        To::Osu => l.extend([
            ("combo", "Combo", 16., 120.),
            ("judge", "Hit name", 12., 80.),
            ("score", "Score", 14., 90.),
        ]),
        _ => l.push(("judge", "Hit name", 12., 80.)),
    }
    l
}

/// Can a game take this group of a skin's pictures?
pub(super) fn has_group(game: To, id: &str) -> bool {
    match game {
        To::Quaver => id != "bottom",
        To::Etterna => matches!(id, "notes" | "heads" | "bodies" | "tails" | "keys" | "flash"),
        _ => true,
    }
}

/// Some things always sit in the same place in a game, however you drag them.
fn pin(look: &mut Look, game: To) {
    look.judge.x = look.x;
    match game {
        To::Quaver => {}
        To::Osu => {
            look.combo.x = look.x;
            (look.score.x, look.score.y) = (0.93, 0.04)
        }
        _ => {
            (look.lane, look.x, look.line, look.upscroll) = (64., 0.5, 20., false);
            (look.judge.x, look.judge.y) = (0.5, 0.45)
        }
    }
    if let Some(time) = look.extras.get_mut("time") {
        (time.x, time.y) = (0.5, 0.97)
    }
}

/// Numbers for the work done beside the game, so a late answer is never taken for another one.
static JOBS: AtomicU64 = AtomicU64::new(1);

impl Core {
    /// Opens Customize for a skin in another game.
    pub(super) fn export_to(&mut self, id: String, game: To) {
        let own = self.cfg().skin.clone();
        let st = self.st();
        let keys = st.songs[self.song].charts[st.settings.pick].keys;
        self.save();
        self.customize();
        if self.edit.is_none() {
            return;
        }
        self.set().skin = id;
        self.last_game = game;
        self.target = Some(Target {
            game,
            keys,
            own,
            view: None,
            wanted: None,
            asked: None,
            since: Instant::now(),
            job: 0,
            busy: false,
            replace: None,
            back: false,
            saving: false,
        });
        self.skin_for = None
    }

    /// Back to your own skin and look.
    pub(super) fn leave_target(&mut self) {
        self.viewed = None;
        self.drop_view();
        if let Some(t) = self.target.take() {
            self.set().skin = t.own;
            self.skin_for = None
        }
    }

    fn drop_view(&mut self) {
        let Some(t) = &mut self.target else { return };
        if let Some(v) = t.view.take() {
            self.old_thumbs.extend(v.ready.first..v.ready.first + v.pictures)
        }
    }

    fn aim(&mut self, game: To, keys: usize) {
        self.last_game = game;
        self.keep_edit();
        self.drop_view();
        let t = self.target.as_mut().unwrap();
        let new_keys = t.keys != keys;
        (t.game, t.keys) = (game, keys);
        (t.wanted, t.asked, t.replace) = (None, None, None);
        // a preview that is still being made is for the game or keys from before, so nobody waits for it now
        (t.job, t.busy) = (0, false);
        self.viewed = None;
        self.skin_for = None;
        if new_keys {
            self.edit_run(keys)
        }
    }

    /// The exported skin, once it shows what you see in the panel.
    pub(super) fn target_view(&self) -> Option<(&Ready, Look)> {
        let v = self.target.as_ref()?.view.as_ref()?;
        let now = &self.cfg().look;
        if v.of.0 != *now || v.ready.key_count != self.edit.as_ref()?.run.lanes.len() {
            return None;
        }
        let look = Look {
            lane: v.look.lane,
            line: v.look.line,
            groups: Default::default(),
            slots: Default::default(),
            ..now.clone()
        };
        Some((&v.ready, look))
    }

    /// Makes the skin again a moment after the last change, beside the game.
    pub(super) fn target_tick(&mut self, p: &mut Pen, still: bool) {
        let Some(game) = self.target.as_ref().map(|t| t.game) else {
            return;
        };
        if let Some(made) = self.viewed.take() {
            let t = self.target.as_mut().unwrap();
            t.busy = false;
            match made {
                Ok((mut ready, look)) => {
                    let images = std::mem::take(&mut ready.images);
                    let pictures = images.len() as u32;
                    ready.settle(p.add_pictures(images));
                    let of = t.asked.clone();
                    self.drop_view();
                    self.target.as_mut().unwrap().view = of.map(|of| View {
                        ready,
                        pictures,
                        look,
                        of,
                    })
                }
                Err(e) => self.toast = Some((e, Instant::now())),
            }
        }
        if self.skin_for.is_none() {
            return; // its look isn't loaded yet
        }
        let mut look = self.cfg().look.clone();
        pin(&mut look, game);
        if look != self.cfg().look {
            self.set().look = look.clone()
        }
        let id = self.cfg().skin.clone();
        let Some(skin) = self.st().skins.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        let t = self.target.as_mut().unwrap();
        let now = (look, t.keys);
        if t.wanted.as_ref() != Some(&now) {
            t.wanted = Some(now);
            t.since = Instant::now();
            return;
        }
        if t.busy || !still || t.asked == t.wanted || t.since.elapsed() < Duration::from_millis(250) {
            return;
        }
        t.busy = true;
        t.job = JOBS.fetch_add(1, Relaxed);
        t.asked = t.wanted.clone();
        let (job, keys) = (t.job, t.keys);
        let source = Source::for_game(self.st(), &skin, Some(game));
        let (dir, line_up) = (
            self.st().dir.join("making").join(format!("view{job}")),
            self.cfg().line_up,
        );
        let even = self.cfg().even_holds;
        let tx = self.news.0.clone();
        std::thread::spawn(move || {
            let made = forge::made_for(&source, game, &dir.join("parts"), line_up, even)
                .and_then(|files| forge::open_files(&dir.join("skin"), game, &files))
                .map(|skin| {
                    let look = skin.look(keys);
                    (Box::new(skin::prepare(&skin, keys, &look)), look)
                });
            let _ = std::fs::remove_dir_all(&dir);
            let _ = tx.send(News::View(job, made));
        });
    }

    /// The top of the panel: which game, which key count, and the two ways to save. Gives back where it ends.
    pub(super) fn target_panel(&mut self, p: &mut Pen, x: f32, mut y: f32, w: f32) -> f32 {
        let t = self.target.as_ref().unwrap();
        let (game, keys) = (t.game, t.keys);
        let name = self.my_skin().map_or(String::new(), |s| s.name.clone());
        p.text_in(&name, x, y + 10., w, 17., true, WHITE);
        y += 30.;
        let all = [To::Osu, To::Quaver, To::Etterna];
        let at = all.iter().position(|g| *g == game).unwrap_or(0);
        if let Some(i) = self.ui.pick(p, x, y, w, &all.map(games::name), at) {
            if all[i] != game {
                self.aim(all[i], keys)
            }
        }
        y += 48.;
        if let Some(k) = self.pick_keys(p, x, y, w, keys) {
            self.aim(game, k)
        }
        y += 54.;
        let on = self.cfg().line_up;
        let hint = "In the exported skin too";
        let mut again = false;
        if self.ui.toggle(p, x, y, w, "Line up notes and receptors", hint, on) {
            self.set().line_up = !on;
            again = true
        }
        y += 60.;
        // Quaver gets them like that either way, or its holds would vanish too early
        if game != To::Quaver {
            let on = self.cfg().even_holds;
            if self
                .ui
                .toggle(p, x, y, w, "Makes every skin's LNs the same length", hint, on)
            {
                self.set().even_holds = !on;
                again = true
            }
            y += 60.
        }
        if again {
            self.save();
            // the preview has to be made again
            let t = self.target.as_mut().unwrap();
            (t.wanted, t.asked) = (None, None)
        }
        y
    }

    /// The two ways to save, at the bottom of the panel.
    pub(super) fn target_buttons(&mut self, p: &mut Pen, x: f32, y: f32, w: f32) {
        let t = self.target.as_ref().unwrap();
        let (game, saving) = (t.game, t.saving);
        let sure = t.replace.map_or(false, |at| at.elapsed() < Duration::from_secs(8));
        let half = (w - 8.) / 2.;
        let text = if saving {
            "Saving".to_string()
        } else if sure {
            "Replace the old?".to_string()
        } else {
            format!("Put it in {}", games::name(game))
        };
        if self.ui.button(p, x, y, half, 40., &text, true) && !saving {
            self.put_in_game(sure)
        }
        if self.ui.button(p, x + half + 8., y, half, 40., "Save as a file", false) {
            self.keep_edit();
            let id = self.cfg().skin.clone();
            self.export_skins(vec![id], game, None)
        }
    }

    /// From Customize to the same skin in another game.
    pub(super) fn export_from_here(&mut self) {
        self.keep_edit();
        let keys = self.skin_keys();
        if let Some(e) = self.edit.take() {
            self.old_thumbs.extend(e.first)
        }
        let id = self.cfg().skin.clone();
        self.export_to(id, self.last_game);
        if let Some(t) = &mut self.target {
            t.back = true;
            let game = t.game;
            if t.keys != keys {
                self.aim(game, keys)
            }
        }
    }

    fn put_in_game(&mut self, replace: bool) {
        self.keep_edit();
        let Some(skin) = self.my_skin() else { return };
        let t = self.target.as_mut().unwrap();
        (t.saving, t.replace) = (true, None);
        let game = t.game;
        let source = Source::for_game(self.st(), &skin, Some(game));
        let saved = self
            .cfg()
            .rest
            .get("games")
            .and_then(|g| g[games::name(game)].as_str().map(PathBuf::from));
        let (dir, line_up) = (
            self.st()
                .dir
                .join("making")
                .join(format!("put{}", JOBS.fetch_add(1, Relaxed))),
            self.cfg().line_up,
        );
        let even = self.cfg().even_holds;
        let tx = self.news.0.clone();
        std::thread::spawn(move || {
            let home = saved
                .filter(|dir| games::is_home(game, dir))
                .or_else(|| games::find(game))
                .or_else(|| ask_folder(&format!("Where is {} installed?", games::name(game))));
            let put = match &home {
                None => Put::NoGame,
                Some(home) if !games::is_home(game, home) => {
                    Put::Failed(format!("{} is not in that folder.", games::name(game)))
                }
                Some(home) if !replace && games::place(game, home, &skin.name).exists() => Put::Exists,
                Some(home) => {
                    let done = forge::made_for(&source, game, &dir, line_up, even)
                        .and_then(|files| games::put(game, home, &skin.name, &files));
                    match done {
                        Ok(_) => Put::Done,
                        Err(e) => Put::Failed(format!("Could not save it. {e}")),
                    }
                }
            };
            let _ = std::fs::remove_dir_all(&dir);
            let _ = tx.send(News::Put(game, home, put));
        });
    }

    pub(super) fn put_done(&mut self, game: To, home: Option<PathBuf>, put: Put) {
        if let Some(home) = home.filter(|h| games::is_home(game, h)) {
            let known = std::sync::Arc::make_mut(&mut self.set().rest)
                .entry("games")
                .or_insert(serde_json::json!({}));
            known[games::name(game)] = home.to_string_lossy().into()
        }
        if let Some(t) = &mut self.target {
            t.saving = false;
            t.replace = matches!(put, Put::Exists).then(Instant::now)
        }
        let say = match put {
            Put::Done if game == To::Etterna => "It's in Etterna. Pick it as your noteskin there.".into(),
            Put::Done => format!("It's in {}. Pick it in the options there.", games::name(game)),
            Put::Exists => format!("{} already has a skin with this name.", games::name(game)),
            Put::Failed(e) => e,
            Put::NoGame => return,
        };
        self.toast = Some((say, Instant::now()));
        self.save()
    }
}
