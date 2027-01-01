//! What is behind your rating: how it went, what every run was worth, and the runs it is made of.
use super::*;
use crate::{
    history::Line,
    player::{self, Mark, SKILLS},
};

/// What the panel shows, kept until there are new runs or you pick another skill.
#[derive(Default)]
pub(super) struct Progress {
    skill: usize,
    /// The ratings this is of. They are replaced as a whole, so it is enough to know which ones.
    of: Option<Arc<Vec<Mark>>>,
    /// Your rating after each run that changed it, once that is worked out.
    path: Option<Vec<player::Step>>,
    list: (usize, Vec<usize>, HashMap<String, f32>),
}

impl Core {
    pub(super) fn open_progress(&mut self) {
        self.popup = Popup::Progress;
        self.scores.back_up()
    }

    pub(super) fn got_path(&mut self, of: Arc<Vec<Mark>>, path: Vec<player::Step>) {
        if self.progress.of.as_ref().map_or(false, |x| Arc::ptr_eq(x, &of)) {
            self.progress.path = Some(path)
        }
    }

    /// Everything the panel needs, beside the game where it takes a moment.
    fn follow_rating(&mut self) {
        let marks = &self.player.marks;
        let same = self.progress.of.as_ref().map_or(false, |x| Arc::ptr_eq(x, marks));
        if !same {
            self.progress.of = Some(marks.clone());
            self.progress.path = None;
            let (marks, tx) = (marks.clone(), self.news.0.clone());
            std::thread::spawn(move || {
                let path = player::path(&marks);
                let _ = tx.send(News::Path(marks, path));
            });
        }
        let skill = self.progress.skill;
        if same && self.progress.list.0 == skill {
            return;
        }
        let marks = self.player.marks.clone();
        let past = self.store.as_mut().unwrap().past();
        let at: HashMap<&str, usize> = past.iter().enumerate().map(|(i, x)| (x.file.as_str(), i)).collect();
        let list = player::best(&marks, skill)
            .into_iter()
            .filter_map(|i| at.get(marks[i].file.as_str()).copied())
            .collect();
        let worth = marks.iter().map(|x| (x.file.clone(), x.skills[skill])).collect();
        self.progress.list = (skill, list, worth)
    }

    pub(super) fn progress_box(&mut self, p: &mut Pen, dt: f32) {
        self.follow_rating();
        let (x, y, w, h) = self.popup_box(p, 1000., 900.);
        let (ix, iw) = (x + 24., w - 48.);
        let skill = self.progress.skill;
        let now = format!("{:.2}", self.player.skills[skill]);
        let name = if skill == 0 { "Your rating" } else { SKILLS[skill] };
        p.text(name, ix, y + 36., 24., true, WHITE, Align::Left);
        let left = ix + p.text_width(name, 24., true) + 14.;
        p.text(&now, left, y + 36., 24., false, SOFT, Align::Left);
        if self.ui.button(p, x + w - 114., y + 14., 90., 42., "Close", false) {
            return self.close();
        }
        // two rows when one is too narrow
        let each = if iw < 760. { 4 } else { 8 };
        let mut top = y + 68.;
        for (row, names) in SKILLS.chunks(each).enumerate() {
            let on = skill.wrapping_sub(row * each);
            if let Some(n) = self.ui.pick(p, ix, top, iw, names, on) {
                self.progress.skill = row * each + n;
                self.scores.back_up()
            }
            top += 46.
        }
        let rest = y + h - top;
        let gh = (rest * 0.46).clamp(70., 330.);
        let clicked = self.rating_graph(p, (ix, top + 8., iw, gh));
        top += gh + 50.;
        p.text("The charts it comes from", ix, top, 16., false, SOFT, Align::Left);
        top += 18.;
        let (_, list, worth) = std::mem::take(&mut self.progress.list);
        let room = (ix, top, iw, y + h - 20. - top);
        let line = self.bars(p, &list, room, dt, Some(&worth));
        // picked another skill just now? then this is made again
        self.progress.list = (skill, list, worth);
        if let Some(line) = clicked.or(line) {
            self.popup = Popup::None;
            self.open_run(&line)
        }
    }

    /// Your rating as a line. One step to the right is one run, so days off take no room. Hovering shows the run there.
    fn rating_graph(&mut self, p: &mut Pen, (x, y, w, h): (f32, f32, f32, f32)) -> Option<Line> {
        let (marks, skill) = (self.player.marks.clone(), self.progress.skill);
        p.round(x, y, w, h, 8., BLACK);
        let path = self.progress.path.as_deref().filter(|l| !l.is_empty())?;
        let value = |s: &player::Step| s.skills[skill];
        let (low, high) = path
            .iter()
            .fold((f32::MAX, 0f32), |a, s| (a.0.min(value(s)), a.1.max(value(s))));
        let room = ((high - low) * 0.08).max(0.5);
        let (low, high) = ((low - room).max(0.), high + room);
        let (left, wide) = (x + 46., w - 62.);
        let (top, tall) = (y + 10., h - 20.);
        let yy = |v: f32| top + tall - (v - low) / (high - low) * tall;
        let n = marks.len();
        let xx = |i: usize| left + wide * if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
        // as many numbers on the side as fit
        let step = [0.5, 1., 2., 5., 10., 20.]
            .into_iter()
            .find(|s| (high - low) / s * 24. <= tall)
            .unwrap_or(50.);
        let mut v = (low / step).ceil() * step;
        while v <= high {
            p.rect(left, yy(v), wide, 1., grey(38));
            let t = if step < 1. {
                format!("{v:.1}")
            } else {
                format!("{v:.0}")
            };
            p.text(&t, left - 10., yy(v), 12.5, false, SOFT, Align::Right);
            v += step
        }
        // it stays the same until the run that changed it
        let mut line: Vec<(f32, f32)> = vec![];
        for (i, s) in path.iter().enumerate() {
            if i > 0 && path[i - 1].run + 1 < s.run {
                line.push((xx(s.run - 1), yy(value(&path[i - 1]))))
            }
            line.push((xx(s.run), yy(value(s))))
        }
        line.push((left + wide, yy(value(&path[path.len() - 1]))));
        for l in line.windows(2) {
            let ((ax, ay), (bx, by)) = (l[0], l[1]);
            let long = (bx - ax).hypot(by - ay);
            p.turned(ax, ay, (by - ay).atan2(bx - ax).to_degrees());
            p.round(ax - 1., ay - 1., long + 2., 2., 1., WHITE)
        }
        p.turned(0., 0., 0.);
        p.text(&when(marks[0].at), left, y + h + 14., 13., false, SOFT, Align::Left);
        p.text(
            &when(marks[n - 1].at),
            left + wide,
            y + h + 14.,
            13.,
            false,
            SOFT,
            Align::Right,
        );
        if !self.ui.over(x, y, w, h) {
            return None;
        }
        let i = (((self.ui.x - left) / wide * (n - 1) as f32).round().max(0.) as usize).min(n - 1);
        let you = value(path.iter().take_while(|s| s.run <= i).last().unwrap_or(&path[0]));
        let m = &marks[i];
        let line = self
            .store
            .as_mut()
            .unwrap()
            .past()
            .iter()
            .find(|l| l.file == m.file)?
            .clone();
        let (px, py) = (xx(i), yy(you));
        p.disc(px, py, 5., WHITE);
        let (title, keys, name) = line.chart();
        let osu = self.cfg().osu_acc;
        let now = format!("{you:.2}");
        let second = format!("{keys}K {name}, {}", when(line.at));
        let about = format!(
            "Rated {:.2}, {}, {:.2}x",
            m.skills[skill],
            pct(line.shown(osu)),
            line.rate
        );
        let wide = [(title, 15., true), (&second, 13., false), (&about, 13., false)]
            .map(|(t, size, bold)| p.text_width(t, size, bold))
            .into_iter()
            .fold(0., f32::max)
            .min(w - 60.)
            + 28.;
        let bx = (px + 14.).min(x + w - wide - 6.).max(x + 6.);
        let by = if py - 116. > y { py - 116. } else { py + 14. };
        p.round(bx, by, wide, 102., 8., grey(44));
        p.outline(bx, by, wide, 102., 8., 1., grey(110));
        p.text(&now, bx + 14., by + 20., 18., true, WHITE, Align::Left);
        p.text_in(title, bx + 14., by + 44., wide - 28., 15., true, WHITE);
        p.text_in(&second, bx + 14., by + 64., wide - 28., 13., false, grey(200));
        p.text_in(&about, bx + 14., by + 83., wide - 28., 13., false, grey(200));
        self.ui.click(x, y, w, h).then_some(line)
    }
}
