//! Your runs in the menu: the latest, the best, or a bar for every one there is. Clicking a bar shows its end screen
//! again.
use super::*;
use crate::history::Line;

/// How high a bar is, with the space under it.
const ROW: f32 = 52.;

/// What the menu shows of your runs.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Tab {
    #[default]
    Last,
    Best,
    All,
}

/// What the list shows, and the old run you are looking at.
#[derive(Default)]
pub(super) struct Scores {
    pub tab: Tab,
    sheet: Option<Sheet>,
    /// Runs of every song, not only the chart you are on.
    every: bool,
    pub open: Option<Open>,
    list: List,
    scroll: f32,
    scroll_to: f32,
}

/// The run in the menu, and what it was picked for: the chart, the mods, best and osu! accuracy, how many runs there are.
struct Sheet {
    of: (String, String, [bool; 2], usize),
    run: Option<Record>,
}

/// The runs in the order they are shown, kept until something about them changes.
#[derive(Default)]
struct List {
    chart: String,
    every: bool,
    /// How many runs there were in all.
    of: usize,
    runs: Vec<usize>,
}

/// Which chart the old run on the end screen belongs to.
#[derive(Clone)]
pub(super) struct Open {
    pub title: String,
    pub keys: usize,
    pub name: String,
    /// Whether you still have the song.
    pub playable: bool,
}

impl Scores {
    /// The list starts at its top again.
    pub fn back_up(&mut self) {
        (self.scroll, self.scroll_to) = (0., 0.)
    }
}

impl Core {
    /// Works out your rating again when there are new runs or songs, beside the game.
    pub(super) fn rate_player(&mut self) {
        let songs = self.st().songs.len();
        let now = (self.store.as_mut().unwrap().past().len(), songs);
        if self.rating || self.rated == now {
            return;
        }
        (self.rating, self.rated) = (true, now);
        let (work, tx) = (
            self.store.as_mut().unwrap().rating_work(&self.player.known),
            self.news.0.clone(),
        );
        std::thread::spawn(move || {
            let _ = tx.send(News::Rated(Box::new(work.done())));
        });
    }

    /// Your rating at the top of the menu, with as many of its skills as fit.
    pub(super) fn player_bar(&mut self, p: &mut Pen, x: f32, room: f32) {
        let skills = self.player.skills;
        if skills[0] <= 0. {
            return;
        }
        // all of it is one button, and opens what is behind the numbers
        let wide = self.bar_wide;
        if self.ui.over(x - 12., 6., wide, 44.) {
            p.round(x - 12., 6., wide, 44., 6., grey(30))
        }
        if self.ui.click(x - 12., 6., wide, 44.) {
            self.open_progress()
        }
        let mut left = x;
        for (i, (name, value)) in SKILLS.iter().zip(skills).enumerate() {
            let name = if i == 0 { "Your rating" } else { name };
            let value = format!("{value:.2}");
            let size = if i == 0 { 20. } else { 15. };
            let wide = p.text_width(name, 12., false).max(p.text_width(&value, size, i == 0));
            if left + wide > x + room {
                break;
            }
            p.text(name, left, 17., 12., false, SOFT, Align::Left);
            p.text(&value, left, 37., size, i == 0, WHITE, Align::Left);
            left += wide + if i == 0 { 26. } else { 16. };
            self.bar_wide = left - x + 8.
        }
    }

    fn list_runs(&mut self) {
        let chart = Store::key(&self.st().songs[self.song], self.pick());
        let every = self.scores.every;
        let past = self.store.as_mut().unwrap().past();
        let old = &self.scores.list;
        if old.chart == chart && old.every == every && old.of == past.len() {
            return;
        }
        let runs = (0..past.len())
            .rev()
            .filter(|&i| every || past[i].key == chart)
            .collect();
        self.scores.list = List {
            chart,
            every,
            of: past.len(),
            runs,
        };
        (self.scores.scroll, self.scores.scroll_to) = (0., 0.)
    }

    /// The latest or the best run on this chart, laid out like the end screen, or all of them.
    pub(super) fn runs(&mut self, p: &mut Pen, x: f32, y: f32, w: f32, h: f32, dt: f32) {
        let soft = if self.back.is_some() && self.cfg().back_menu > 0 {
            grey(214)
        } else {
            SOFT
        };
        let tabs = [(Tab::Last, "Last run"), (Tab::Best, "Best run"), (Tab::All, "Scores")];
        for (i, (tab, name)) in tabs.into_iter().enumerate() {
            let on = self.scores.tab == tab;
            if self.ui.button(p, x + i as f32 * 106., y, 100., 40., name, on) {
                self.scores.tab = tab
            }
        }
        if self.scores.tab == Tab::All {
            let every = self.scores.every;
            if self.ui.button(p, x + w - 110., y, 110., 40., "Every song", every) {
                self.scores.every = !every
            }
            self.list_runs();
            let runs = std::mem::take(&mut self.scores.list.runs);
            let clicked = self.bars(p, &runs, (x, y + 50., w, h - 50.), dt, None);
            self.scores.list.runs = runs;
            if let Some(line) = clicked {
                self.open_run(&line)
            }
            return;
        }
        self.pick_sheet();
        let osu = self.cfg().osu_acc;
        let run = self.scores.sheet.as_ref().and_then(|x| x.run.clone());
        if self.scores.tab == Tab::Best {
            // some bests are older than the saved hits; then the score is all there is of it
            let mods = run.as_ref().map_or(self.cfg().mods, |r| r.mods);
            let st = self.st();
            let best = st.best(&st.songs[self.song], self.pick(), mods);
            if best > run.as_ref().map_or(0., |r| r.shown(osu)) + 0.01 {
                let grade = mark(best, osu);
                p.text(grade, x, y + 94., 80., true, WHITE, Align::Left);
                let left = x + p.text_width(grade, 80., true) + 20.;
                p.text(&pct(best), left, y + 86., 38., false, WHITE, Align::Left);
                p.text("Saved without its hits", left, y + 118., 16., false, WHITE, Align::Left);
                return;
            }
        }
        let Some(r) = run else {
            p.text_in("Your run shows up here.", x, y + 66., w, 16., false, soft);
            return;
        };
        let mods = r.mods.names();
        let head = format!(
            "{}, judge {}{}{}",
            when(r.at),
            r.judge,
            if r.timed_releases { ", timed releases" } else { "" },
            if mods.is_empty() { mods } else { format!(", {mods}") }
        );
        // no room for everything here, so the whole run is one click away
        let small = h - 50. < SHEET || w < 440.;
        let again = Replay::can(&r);
        let room = w - 330. - if small { 100. } else { 0. } - if again { 100. } else { 0. };
        if room > 70. {
            p.text_in(&head, x + 330., y + 20., room, 15.5, false, soft)
        }
        let side = x + w - if small { 190. } else { 90. };
        if again && self.ui.button(p, side, y, 90., 40., "Replay", false) {
            return self.watch(r);
        }
        let (yy, hh) = (y + 50., (h - 50.).min(560.));
        if hh < 50. {
            return;
        }
        let keys = self.st().songs[self.song].charts[self.pick()].keys;
        let worth = self.worth_of(&r, true);
        let terms = self.terms(&r, true);
        sheet(p, &r, &terms, keys, worth, &average(&r), self.glass, (x, yy, w, hh));
        if small && self.ui.button(p, x + w - 90., y, 90., 40., "Details", false) {
            let key = Store::key(&self.st().songs[self.song], self.pick());
            self.open_run(&Line::of(&key, &r))
        }
    }

    /// Loads the run for the sheet, when it isn't the one that is there already.
    fn pick_sheet(&mut self) {
        let chart = Store::key(&self.st().songs[self.song], self.pick());
        let (osu, best) = (self.cfg().osu_acc, self.scores.tab == Tab::Best);
        let mods = self.cfg().mods.tag();
        let of = self.store.as_mut().unwrap().past().len();
        let now = (chart, mods, [best, osu], of);
        if self.scores.sheet.as_ref().map_or(false, |x| x.of == now) {
            return;
        }
        let past = self.store.as_mut().unwrap().past();
        let here = past.iter().filter(|x| x.key == now.0);
        let line = if best {
            // with the mods you have on, or with any if there is none
            here.filter(|x| !x.failed)
                .max_by(|a, b| {
                    let order = |x: &Line| (x.mods.tag() == now.1, x.shown(osu));
                    let (a, b) = (order(a), order(b));
                    a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
                })
                .cloned()
        } else {
            here.last().cloned()
        };
        let run = line.and_then(|x| self.st().past_run(&x));
        self.scores.sheet = Some(Sheet { of: now, run })
    }

    /// A bar for each of these runs. With `worth` they are from every song, and it says what each is worth.
    pub(super) fn bars(
        &mut self,
        p: &mut Pen,
        runs: &[usize],
        (x, y, w, h): (f32, f32, f32, f32),
        dt: f32,
        worth: Option<&HashMap<String, f32>>,
    ) -> Option<Line> {
        if runs.is_empty() {
            p.text("No runs yet.", x, y + 22., 16., false, grey(214), Align::Left);
            return None;
        }
        let end = (runs.len() as f32 * ROW - 6. - h).max(0.);
        let s = &mut self.scores;
        if self.ui.over(x, y, w, h) {
            s.scroll_to -= self.ui.wheel
        }
        s.scroll_to = s.scroll_to.clamp(0., end);
        s.scroll += (s.scroll_to - s.scroll) * (1. - (-dt * 18.).exp());
        if (s.scroll_to - s.scroll).abs() < 0.4 {
            s.scroll = s.scroll_to
        }
        s.scroll = s.scroll.clamp(0., end);
        let (scroll, every) = (s.scroll, s.every || worth.is_some());
        let osu = self.cfg().osu_acc;
        let past = self.store.as_mut().unwrap().past();
        // the scroll bar sits beside the bars
        let wide = if end > 0. { w - 12. } else { w };
        let mut clicked = None;
        p.clip(x, y, w, h);
        for (i, &run) in runs.iter().enumerate().skip((scroll / ROW) as usize) {
            let top = y + i as f32 * ROW - scroll;
            if top >= y + h {
                break;
            }
            // only the part of a bar that you can see can be clicked
            let (a, b) = (top.max(y), (top + ROW - 6.).min(y + h));
            let line = &past[run];
            if b > a && self.ui.click(x, a, wide, b - a) {
                clicked = Some(line.clone())
            }
            let hot = b > a && self.ui.over(x, a, wide, b - a);
            let worth = worth.unwrap_or(&self.player.runs).get(&line.file).copied();
            run_bar(p, line, worth, (x, top, wide, ROW - 6.), hot, every, osu)
        }
        p.unclip();
        if end > 0. {
            let long = (h * h / (h + end)).max(28.).min(h);
            p.round(x + w - 4., y + (h - long) * scroll / end, 4., long, 2., grey(110))
        }
        clicked
    }

    pub(super) fn open_run(&mut self, line: &Line) {
        let Some(run) = self.st().past_run(line) else {
            self.toast = Some(("The details of that run are gone.".into(), Instant::now()));
            return;
        };
        let place = self.st().songs.iter().enumerate().find_map(|(i, s)| {
            (0..s.charts.len())
                .find(|&c| Store::key(s, c) == line.key)
                .map(|c| (i, c))
        });
        if let Some((song, chart)) = place {
            if (song, chart) != (self.song, self.pick()) {
                self.select(song, chart)
            }
        }
        let (title, keys, name) = line.chart();
        self.scores.open = Some(Open {
            title: title.into(),
            keys,
            name: name.into(),
            playable: place.is_some(),
        });
        self.message.clear();
        self.result = Some((run, false, false));
        self.done_at = Instant::now();
        self.scene = Scene::Done
    }
}

/// One run. The bar goes from 60% to 100%, where the difference is.
fn run_bar(
    p: &mut Pen,
    line: &Line,
    worth: Option<f32>,
    (x, y, w, h): (f32, f32, f32, f32),
    hot: bool,
    every: bool,
    osu: bool,
) {
    let value = line.shown(osu);
    let full = ((value - 60.) / 40.).clamp(0., 1.) as f32;
    p.round(x, y, w, h, 6., grey(32));
    if full > 0.02 {
        p.round(x, y, w * full, h, 6., if hot { grey(78) } else { LINE })
    }
    if hot {
        p.outline(x, y, w, h, 6., 1., grey(120))
    }
    let middle = y + h / 2.;
    let (up, down) = (middle - 9., middle + 10.);
    let soft = grey(200);
    let grade = if line.failed { "F" } else { mark(value, osu) };
    p.text(grade, x + 14., middle, 21., true, WHITE, Align::Left);
    p.text(&pct(value), x + 88., middle, 18., true, WHITE, Align::Left);
    let mods = line.mods.names();
    let mut about = format!("{:.2}x, judge {}", line.rate, line.judge);
    if !mods.is_empty() {
        about += &format!(", {mods}")
    }
    if let Some(worth) = worth {
        about = format!("Rated {worth:.2}, {about}")
    }
    let right = x + w - 14.;
    p.text(&when(line.at), right, up, 14., false, WHITE, Align::Right);
    let misses = if line.misses == 1 { "miss" } else { "misses" };
    let combo = format!("{}x, {} {misses}", line.combo, line.misses);
    p.text(&combo, right, down, 13., false, soft, Align::Right);
    let (left, room) = (x + 178., w - 178. - 134.);
    if every {
        let (title, keys, name) = line.chart();
        p.text_in(title, left, up, room, 14.5, true, WHITE);
        p.text_in(&format!("{keys}K {name}, {about}"), left, down, room, 13., false, soft)
    } else {
        p.text_in(&about, left, middle, room, 14.5, false, WHITE)
    }
}
