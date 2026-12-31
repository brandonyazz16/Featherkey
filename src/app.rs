//! The app itself: the window, the loop and every screen.
use crate::{
    art::Shown,
    audio::{self, Audio, Pcm},
    export, field,
    game::*,
    gfx::*,
    input::{self, Input},
    msd,
    perf::{self, Parts, Perf},
    player::SKILLS,
    rating,
    replay::{Act, Replay},
    skin::{self, Kind, Ready},
    store::*,
    ui::*,
};
use crossbeam_channel::{unbounded, Receiver, Sender};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[path = "context.rs"]
mod context;
#[path = "edit.rs"]
mod edit;
#[path = "make.rs"]
mod make;
#[path = "peek.rs"]
mod peek;
#[path = "scores.rs"]
mod scores;
#[path = "song.rs"]
mod song;
#[path = "target.rs"]
mod target;
pub use song::find_beat;
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::*,
    event_loop::*,
    keyboard::{Key as WKey, KeyCode, PhysicalKey},
    window::{Fullscreen, Icon as Icon_, Window, WindowId},
};

/// Which songs the list shows. `games` and `keys` hold a bit for each one that is on, none means all.
#[derive(Clone, Copy, PartialEq, Default)]
struct Filter {
    played: u8,
    games: u8,
    keys: u16,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Scene {
    Menu,
    Play,
    Pause,
    Done,
    Edit,
    Compose,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Popup {
    None,
    Filter,
    Settings,
    Skins,
    Forge,
    Update,
    Quit,
}

/// A new version, and how getting it goes.
struct NewVersion {
    found: crate::update::Found,
    state: Fetch,
}

#[derive(Clone, PartialEq)]
enum Fetch {
    Asking,
    Loading,
    Failed(String),
}

enum News {
    Audio(u64, Result<Pcm, String>),
    Backup(Box<Store>, Result<String, String>),
    Say(String),
    Picked(Vec<PathBuf>),
    Skin(u64, Box<Ready>),
    Thumb(u64, String, Option<(skin::Image, [f32; 6])>),
    Mine(PathBuf),
    View(u64, Result<(Box<Ready>, Look), String>),
    Put(crate::forge::To, Option<PathBuf>, target::Put),
    Toast(String),
    Fast(u64, f64, Pcm),
    Peek(String, Look, Box<skin::Ready>),
    Art(String, [Option<skin::Image>; 2]),
    /// Who sings in this run.
    Duo(u32, crate::cast::Stage, Vec<(usize, skin::Image)>),
    Rated(Box<crate::player::Player>),
    Update(crate::update::Found),
    Worth(f64, Option<f32>),
    Hard(String, f64),
    Skills(String, [f32; 8]),
    /// The answer to "Check for updates".
    Checked(Result<Option<crate::update::Found>, String>),
    Updated(Result<PathBuf, String>),
    /// How getting the add-on for FNF mods went.
    Addon(Result<(), String>),
    Made(u64, Result<(Box<skin::Ready>, Look), String>),
    Forged(Result<(String, String), String>),
}

#[derive(Clone)]
enum What {
    Pack(String, usize, bool),
    /// One with a single chart is its own chart.
    Song(usize),
    /// Songs that came as one, with their charts under it.
    Set(Vec<usize>),
    Chart(usize, usize),
}

#[derive(Clone)]
struct Row {
    id: String,
    what: What,
    y: f32,
    height: f32,
    deep: usize,
    from: Option<f32>,
}

#[derive(Default)]
struct Meter {
    from: Option<Instant>,
    last: Option<Instant>,
    frames: u32,
    worst: f64,
    fps: f64,
    slow: f64,
    key_sum: f64,
    key_n: u32,
    key_worst: f64,
    key: f64,
    key_top: f64,
}

impl Meter {
    fn tick(&mut self, now: Instant) {
        if let Some(l) = self.last {
            let d = now.duration_since(l).as_secs_f64();
            if d < 1. {
                self.frames += 1;
                self.worst = self.worst.max(d)
            }
        }
        self.last = Some(now);
        let f = *self.from.get_or_insert(now);
        let d = now.duration_since(f).as_secs_f64();
        if d >= 0.5 {
            self.fps = self.frames as f64 / d;
            self.slow = self.worst * 1000.;
            self.frames = 0;
            self.worst = 0.;
            self.from = Some(now);
            if self.key_n > 0 {
                self.key = self.key_sum / self.key_n as f64 * 1000.;
                self.key_top = self.key_worst * 1000.;
                self.key_sum = 0.;
                self.key_n = 0;
                self.key_worst = 0.
            }
        }
    }
}

struct Core {
    win: Arc<Window>,
    info: [String; 3],
    resync: bool,
    screen: bool,
    modes: Vec<String>,
    monitors: Vec<String>,
    audio: Audio,
    input: Input,
    store: Option<Store>,
    news: (Sender<News>, Receiver<News>),
    ui: Ui,
    scene: Scene,
    popup: Popup,
    focused: bool,
    minimized: bool,
    next: Instant,
    meter: Meter,
    perf: Perf,
    parts: Parts,
    /// Counts the songs started, so each has its own report.
    tries: u32,
    codes: Vec<u16>,
    pcm: Option<Arc<Pcm>>,
    load: u64,
    load_at: Option<Instant>,
    loading: String,
    message: String,
    busy: String,
    song: usize,
    rows: Arc<Vec<Row>>,
    facts: Facts,
    /// Who sings in this run, and their pictures: the first and how many.
    duo: Option<(crate::cast::Stage, (u32, u32))>,
    new_duo: Option<(crate::cast::Stage, Vec<(usize, skin::Image)>)>,
    /// A new run started, so the ones before can go.
    duo_old: bool,
    duo_coming: bool,
    /// The last big number, and the chart it is of.
    big: Option<((usize, usize), (&'static str, String))>,
    shown: Vec<usize>,
    pos: f32,
    goal: f32,
    at: HashMap<String, f32>,
    dirty: bool,
    query: String,
    typing: bool,
    star_only: bool,
    shut: HashSet<String>,
    grab: Option<(f32, f32, bool, f32, Instant)>,
    fling: f32,
    last: Instant,
    preview: bool,
    mini: Option<(Run, usize, usize, f64, Mods)>,
    run: Option<Run>,
    seed: u64,
    paused: f64,
    result: Option<(Record, bool, bool)>,
    scores: scores::Scores,
    /// The game a skin was last exported for.
    last_game: crate::forge::To,
    /// The mouse shows that something can be pulled wider.
    pulling: bool,
    player: crate::player::Player,
    update: Option<NewVersion>,
    /// Whether that is being worked out right now, and how many runs and songs it was for.
    rating: bool,
    rated: (usize, usize),
    started: bool,
    section: usize,
    scroll: f32,
    scroll_to: f32,
    scroll_end: f32,
    wait_key: Option<(usize, usize)>,
    skin_for: Option<(String, usize)>,
    target: Option<target::Target>,
    viewed: Option<Result<(Box<Ready>, Look), String>>,
    skin_job: u64,
    skin_wait: bool,
    fresh: Option<Box<Ready>>,
    ready: Option<(Box<Ready>, u32)>,
    /// The next skin, while its pictures go to the graphics card.
    coming: Option<(Box<Ready>, u32)>,
    play_next: Option<bool>,
    /// The run being watched, until you are back in the menu.
    replay: Option<Replay>,
    /// The Etterna skills of 4K charts, under the same names as their difficulty.
    skills: HashMap<String, Option<[f32; 8]>>,
    freeze: Option<f64>,
    edit: Option<Box<edit::Edit>>,
    thumbs: Vec<(u64, String, Option<(skin::Image, [f32; 6])>)>,
    old_thumbs: Vec<u32>,
    mods_down: (bool, bool),
    dropped: Vec<PathBuf>,
    toast: Option<(String, Instant)>,
    art: u32,
    compose: Option<Box<song::Compose>>,
    testing: bool,
    cursor: bool,
    make: make::Make,
    made: Option<(u64, Result<(Box<skin::Ready>, Look), String>)>,
    gone: Vec<make::Gone>,
    context_menu: Option<(context::Ctx, f32, f32)>,
    ctx_new: bool,
    ctx_page: context::Page,
    ctx_typing: bool,
    ctx_scroll: f32,
    /// When the panel on the right started sliding in, and the last frame it was there.
    side: (Option<Instant>, u64),
    ticked: HashSet<String>,
    skin_query: String,
    /// The difficulties being worked out.
    working: HashSet<String>,
    /// Only the skins with a star are shown.
    skin_star: bool,
    skin_typing: bool,
    skin_scroll: f32,
    skin_to: f32,
    list_over: bool,
    start_next: Option<bool>,
    speed_at: Option<Instant>,
    glass: f32,
    scrub: Option<(f64, Instant)>,
    filter: Filter,
    games: HashMap<String, u8>,
    hard: HashMap<String, f64>,
    left_at: Option<f64>,
    leave: bool,
    paused_at: Option<f64>,
    done_at: Instant,
    song_id: Option<String>,
    back: Option<Shown>,
    card: Option<Shown>,
    art_of: String,
    art_job: Option<(String, Instant)>,
    new_art: Option<(String, [Option<skin::Image>; 2])>,
    art_at: Instant,
    peek: peek::Peek,
    peeked: Vec<(String, Look, Box<skin::Ready>)>,
    ed_zoom: f64,
    ed_size: f64,
    ed_clip: Vec<crate::chart::Note>,
    field: Option<(u8, String)>,
    edit_next: bool,
    fast: Option<(u64, f64, Arc<Pcm>)>,
    fast_job: Option<(u64, f64)>,
    fast_from: Option<f64>,
    log: Option<(String, Vec<String>)>,
    want: export::Want,
    box_text: String,
    /// How "Check for updates" went.
    checked: String,
    /// The add-on for FNF mods is being downloaded.
    getting: bool,
    /// When a log was copied.
    copied: Option<Instant>,
    /// What the run on the end screen is worth, and when it was played.
    worth: (f64, Option<f32>),
    /// osu!'s judgments and overall difficulty for an old run, which doesn't have them, by its date.
    osu_terms: Option<(f64, [u32; 6], f64)>,
    /// A song whose difficulties are still being worked out, and the chart it opened with until then.
    fitting: Option<(Vec<usize>, (usize, usize))>,
    /// The songs selected with Ctrl and Shift, and where Shift starts from.
    picked: Vec<String>,
    pick_from: Option<String>,
    sure: Option<Instant>,
    shot: Option<(u32, String)>,
    script: Vec<String>,
    frame: u64,
}

fn low(s: &str) -> String {
    s.to_lowercase()
}

fn tail(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

fn up(p: &str) -> String {
    p.rsplit_once('/').map_or(String::new(), |x| x.0.into())
}

fn inside(p: &str, q: &str) -> bool {
    p == q || (p.starts_with(q) && p.as_bytes().get(q.len()) == Some(&b'/'))
}

fn join(a: &str, b: &str) -> String {
    if a.is_empty() {
        b.into()
    } else if b.is_empty() {
        a.into()
    } else {
        format!("{a}/{b}")
    }
}

fn clock(t: f64) -> String {
    let t = t.max(0.) as u64;
    format!("{}:{:02}", t / 60, t % 60)
}

fn when(ms: f64) -> String {
    let ago = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as f64
        - ms)
        / 60000.;
    if ago < 1. {
        "Just now".into()
    } else if ago < 60. {
        format!("{} min ago", ago as u64)
    } else if ago < 1440. {
        let h = (ago / 60.) as u64;
        format!("{h} hour{} ago", if h == 1 { "" } else { "s" })
    } else {
        let d = (ago / 1440.) as u64;
        format!("{d} day{} ago", if d == 1 { "" } else { "s" })
    }
}

/// The settings the right side of the menu goes by.
struct Now {
    pick: usize,
    rate: f64,
    mods: Mods,
    back_menu: u32,
    osu_acc: bool,
}

/// What has to be counted in the chart you are on. Counted once, not every frame.
#[derive(Default)]
struct Facts {
    song: Option<Arc<crate::chart::Song>>,
    pick: usize,
    holds: usize,
    chords: usize,
    graph: Option<((f64, usize, f64), Arc<Vec<u32>>)>,
}

impl Facts {
    /// A song that changed is another one here, because it can't change while this holds on to it.
    fn know(&mut self, song: &Arc<crate::chart::Song>, pick: usize) {
        if self.pick == pick && self.song.as_ref().map_or(false, |s| Arc::ptr_eq(s, song)) {
            return;
        }
        let notes = &song.charts[pick].notes;
        self.holds = notes.iter().filter(|n| n.end > 0.).count();
        self.chords = notes.chunk_by(|a, b| a.time == b.time).filter(|l| l.len() > 1).count();
        self.song = Some(song.clone());
        self.pick = pick;
        self.graph = None
    }

    /// Notes per second over the song, in `n` columns.
    fn busy(&mut self, len: f64, n: usize, rate: f64) -> Arc<Vec<u32>> {
        let to = (len, n, rate);
        match &self.graph {
            Some((of, l)) if *of == to => l.clone(),
            _ => {
                let l = self.song.as_ref().map(|s| s.charts[self.pick].busy(len, n, rate));
                let l = Arc::new(l.unwrap_or_else(|| vec![0; n]));
                self.graph = Some((to, l.clone()));
                l
            }
        }
    }
}

impl Core {
    fn new(win: Arc<Window>, store: Store, info: [String; 3]) -> Core {
        let audio = Audio::new(store.settings.volume as f32 / 100.);
        let now = Instant::now();
        let song = store
            .songs
            .iter()
            .position(|s| s.title == store.settings.song)
            .unwrap_or(0);
        let script: Vec<String> = std::env::var("FK_SCRIPT")
            .map(|s| s.split(';').map(|x| x.trim().to_string()).collect())
            .unwrap_or_default();
        crate::update::clean();
        let asked = script.is_empty() || std::env::var_os("FEATHERKEY_UPDATE").is_some();
        let look = store.settings.updates && asked;
        let _ = std::fs::remove_dir_all(store.dir.join("trash"));
        let _ = std::fs::remove_dir_all(store.dir.join("making"));
        let mut c = Core {
            win,
            info,
            resync: false,
            screen: true,
            modes: vec![],
            monitors: vec![],
            audio,
            input: Input::new(),
            store: Some(store),
            news: unbounded(),
            ui: Ui::default(),
            scene: Scene::Menu,
            popup: Popup::None,
            focused: true,
            minimized: false,
            next: now,
            meter: Meter::default(),
            perf: Perf::default(),
            parts: Parts::default(),
            tries: 0,
            codes: vec![],
            pcm: None,
            load: 0,
            load_at: None,
            loading: String::new(),
            message: String::new(),
            busy: String::new(),
            song,
            rows: Arc::default(),
            facts: Facts::default(),
            duo: None,
            new_duo: None,
            duo_old: false,
            duo_coming: false,
            big: None,
            shown: vec![],
            pos: 0.,
            goal: 0.,
            at: HashMap::new(),
            dirty: true,
            query: String::new(),
            typing: false,
            star_only: false,
            shut: HashSet::new(),
            grab: None,
            fling: 0.,
            last: now,
            preview: false,
            mini: None,
            run: None,
            seed: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(7, |d| d.as_nanos() as u64),
            paused: 0.,
            result: None,
            scores: Default::default(),
            last_game: crate::forge::To::Osu,
            pulling: false,
            player: Default::default(),
            update: None,
            rating: false,
            rated: (0, 0),
            started: false,
            section: 0,
            scroll: 0.,
            scroll_to: 0.,
            scroll_end: 0.,
            wait_key: None,
            skin_for: None,
            target: None,
            viewed: None,
            skin_job: 0,
            skin_wait: false,
            fresh: None,
            ready: None,
            coming: None,
            play_next: None,
            replay: None,
            skills: HashMap::new(),
            freeze: None,
            edit: None,
            thumbs: vec![],
            old_thumbs: vec![],
            mods_down: (false, false),
            dropped: vec![],
            toast: None,
            art: 0,
            compose: None,
            testing: false,
            cursor: true,
            make: Default::default(),
            made: None,
            gone: vec![],
            context_menu: None,
            ctx_new: false,
            ctx_page: Default::default(),
            ctx_typing: false,
            ctx_scroll: 0.,
            side: (None, 0),
            ticked: HashSet::new(),
            skin_query: String::new(),
            working: HashSet::new(),
            skin_star: false,
            skin_typing: false,
            skin_scroll: 0.,
            skin_to: 0.,
            list_over: false,
            start_next: None,
            speed_at: None,
            glass: 1.,
            scrub: None,
            filter: Filter::default(),
            games: HashMap::new(),
            hard: HashMap::new(),
            left_at: None,
            leave: false,
            paused_at: None,
            done_at: now,
            song_id: None,
            back: None,
            card: None,
            art_of: String::new(),
            art_job: None,
            new_art: None,
            art_at: now,
            peek: Default::default(),
            peeked: vec![],
            ed_zoom: 1.,
            ed_size: 1.,
            ed_clip: vec![],
            field: None,
            edit_next: false,
            fast: None,
            fast_job: None,
            fast_from: None,
            log: None,
            want: export::Want {
                songs: true,
                skins: true,
                settings: true,
                scores: true,
            },
            box_text: String::new(),
            checked: String::new(),
            getting: false,
            copied: None,
            worth: (0., None),
            osu_terms: None,
            fitting: None,
            picked: vec![],
            pick_from: None,
            sure: None,
            shot: None,
            script,
            frame: 0,
        };
        if look {
            let tx = c.news.0.clone();
            std::thread::spawn(move || {
                if let Ok(Some(found)) = crate::update::check() {
                    let _ = tx.send(News::Update(found));
                }
            });
        }
        let n = c.st().songs[song].charts.len();
        let s = c.set();
        s.pick = s.pick.min(n - 1);
        c.open_to(song);
        c.layout();
        c.centre();
        c.pos = c.goal;
        c.fetch();
        c
    }

    #[track_caller]
    fn st(&self) -> &Store {
        self.store.as_ref().unwrap()
    }

    #[track_caller]
    fn set(&mut self) -> &mut Settings {
        &mut self.store.as_mut().unwrap().settings
    }

    #[track_caller]
    fn cfg(&self) -> &Settings {
        &self.st().settings
    }

    fn save(&self) {
        if let Some(s) = &self.store {
            s.save_soon()
        }
    }

    /// For what reads the file right after, and for the end.
    fn save_now(&self) {
        if let Some(s) = &self.store {
            s.save()
        }
    }

    fn pick(&self) -> usize {
        self.cfg().pick
    }

    // ---- loading songs
    fn fetch(&mut self) {
        self.start_next = None;
        self.replay = None;
        self.audio.stop();
        if self.paused_at.is_some() {
            self.paused_at = Some(-1.)
        }
        // may be the last to hold it, see `Audio::play`
        if let Some(old) = self.pcm.take() {
            std::thread::spawn(move || drop(old));
        }
        self.load += 1;
        self.loading = "Loading".into();
        self.load_at = Some(Instant::now() + Duration::from_millis(120))
    } // waits a moment, so scrolling past songs loads nothing
    fn fetch_now(&mut self) {
        let s = self.st();
        let song = s.songs[self.song].clone();
        let path = song.audio.clone();
        let own = if path.is_none() { s.audio(&song).ok() } else { None };
        let (id, tx) = (self.load, self.news.0.clone());
        std::thread::spawn(move || {
            let r = match path {
                Some(p) => std::fs::read(p).map_err(|e| e.to_string()),
                None => own.ok_or("No audio".into()),
            }
            .and_then(audio::decode);
            let _ = tx.send(News::Audio(id, r));
        });
    }

    fn good_part(&self) -> f64 {
        let len = self.pcm.as_ref().map_or(0., |p| p.seconds());
        let p = self.st().songs[self.song].preview;
        if p > 0. && p < len - 5. {
            p
        } else {
            len * 0.4
        }
    }

    /// Plays the song from a moment. Dragging never waits: the plain copy plays until the one at normal pitch is ready.
    fn music(&mut self, at: Option<f64>) {
        if self.store.is_none()
            || !matches!(self.scene, Scene::Menu | Scene::Edit)
            || (!self.cfg().menu_song && !self.preview && at.is_none())
        {
            return;
        }
        if self.pcm.is_none() {
            return;
        }
        let (t, r) = (at.unwrap_or(self.good_part()), self.speed());
        if self.paused_at.is_some() {
            self.paused_at = Some(t);
            self.mini = None;
            return;
        }
        if !self.pitched() {
            self.fast_from = Some(t);
            if self.scrub.is_none() {
                self.audio.stop();
                return;
            }
            if let Some(p) = self.pcm.clone() {
                self.audio.play(p, t, r, 0.02, 0.);
                self.mini = None
            }
            return;
        }
        let Some((p, sp)) = self.sound_now() else { return };
        self.audio
            .play(p, t / (r / sp), sp, if self.scrub.is_some() { 0.02 } else { 0.25 }, 0.);
        self.mini = None
    }

    /// The song to play and how fast: the plain copy sped up, or the stretched copy as it is.
    /// How fast the song goes: your speed, or the one of the run you are watching.
    fn speed(&self) -> f64 {
        self.replay.as_ref().map_or(self.cfg().rate, |x| x.of.rate)
    }

    fn sound_now(&self) -> Option<(Arc<Pcm>, f64)> {
        let r = self.speed();
        if self.cfg().keep_pitch && r != 1. {
            if let Some((j, q, p)) = &self.fast {
                if *j == self.load && *q == r {
                    return Some((p.clone(), 1.));
                }
            }
        }
        self.pcm.clone().map(|p| (p, r))
    }

    /// Whether the copy at normal pitch is ready. If not, starts making it.
    fn pitched(&mut self) -> bool {
        let r = self.speed();
        if !self.cfg().keep_pitch || r == 1. || self.fast.as_ref().map_or(false, |f| f.0 == self.load && f.1 == r) {
            return true;
        }
        let Some(p) = self.pcm.clone() else { return true };
        let job = (self.load, r);
        if self.fast_job != Some(job) {
            self.fast_job = Some(job);
            let tx = self.news.0.clone();
            std::thread::spawn(move || {
                let _ = tx.send(News::Fast(job.0, job.1, audio::stretch(&p, job.1)));
            });
        }
        false
    }

    /// Whether there is a song, playing or paused with K.
    fn going(&self) -> bool {
        self.paused_at.is_some() || self.audio.playing()
    }

    /// K: stops the music everywhere outside of playing, until K again. It goes on from the same place, or from the
    /// one you dragged to.
    fn hush(&mut self) {
        let rate = self.speed();
        if let Some(t) = self.paused_at.take() {
            self.toast = None;
            let at = (t >= 0.).then_some(t);
            if self.scene != Scene::Done {
                let at = self
                    .edit
                    .as_ref()
                    .filter(|_| self.scene == Scene::Edit)
                    .map(|e| e.run.now + self.cfg().offset / 1000.)
                    .or(at);
                if self.scene == Scene::Menu || self.cfg().menu_song {
                    self.music(at)
                }
            } else if let (Some(t), Some((p, sp))) = (at, self.sound_now()) {
                self.audio.play(p, t / (rate / sp), sp, 0.25, 0.)
            }
            return;
        }
        let at = self
            .audio
            .at(Instant::now(), rate)
            .filter(|_| self.audio.playing())
            .or(self.fast_from.take());
        self.audio.stop();
        self.paused_at = Some(at.unwrap_or(-1.));
        if let Some(e) = &mut self.edit {
            if let Some(c) = Instant::now().checked_sub(Duration::from_secs_f64(((e.run.now - e.from) / rate).max(0.)))
            {
                e.clock = c
            }
        }
        self.toast = Some(("Music paused. Press K to play it again.".into(), Instant::now()))
    }

    fn music_at(&self) -> Option<f64> {
        if self.paused_at.is_some() {
            return self.paused_at.filter(|t| *t >= 0.);
        }
        if matches!(self.scene, Scene::Menu | Scene::Edit) {
            self.audio.at(Instant::now(), self.speed())
        } else {
            None
        }
    }

    // ---- the list
    fn open_to(&mut self, s: usize) {
        let st = self.st();
        if !st.settings.pinned.iter().any(|x| x == st.whole(&st.songs[s].id)) {
            let f = self.st().folder_of(&self.st().songs[s]);
            self.set().open = f
        }
    }

    fn searching(&self) -> bool {
        self.star_only || self.filter != Filter::default() || !self.query.trim().is_empty()
    }

    fn is_open(&self, p: &str) -> bool {
        if self.searching() {
            !self.shut.contains(p)
        } else {
            inside(&self.cfg().open, p)
        }
    }

    fn layout(&mut self) {
        if self.filter.games != 0 {
            let new: Vec<(String, u8)> = {
                let st = self.st();
                st.songs
                    .iter()
                    .filter(|s| !self.games.contains_key(&s.id))
                    .map(|s| (s.id.clone(), st.from(s)))
                    .collect()
            };
            self.games.extend(new)
        }
        let f = self.filter;
        let st = self.st();
        let q = low(&self.query);
        let words: Vec<&str> = q.split_whitespace().collect();
        let home: Vec<String> = st.songs.iter().map(|s| st.folder_of(s)).collect();
        let found: Vec<usize> = (0..st.songs.len())
            .filter(|&i| {
                let s = &st.songs[i];
                if self.star_only && !st.settings.starred.iter().any(|x| x == st.whole(&s.id)) {
                    return false;
                }
                if f.games != 0 && f.games >> self.games.get(&s.id).copied().unwrap_or(0) & 1 == 0 {
                    return false;
                }
                if f.keys != 0 && !s.charts.iter().any(|c| f.keys >> c.keys & 1 == 1) {
                    return false;
                }
                if f.played != 0 && st.played(s) != (f.played == 1) {
                    return false;
                }
                if words.is_empty() {
                    return true;
                }
                let t = low(&format!(
                    "{} {} {} {} {}",
                    s.title,
                    st.big_title(s),
                    s.artist,
                    home[i],
                    s.charts
                        .iter()
                        .map(|c| format!("{}k {}", c.keys, c.name))
                        .collect::<Vec<_>>()
                        .join(" ")
                ));
                words.iter().all(|w| t.contains(w))
            })
            .collect();
        let (pins, rest): (Vec<usize>, Vec<usize>) = found
            .iter()
            .partition(|&&i| st.settings.pinned.iter().any(|x| x == st.whole(&st.songs[i].id)));
        // songs that came as one stand together, as one
        let units = |l: &[usize]| -> Vec<Vec<usize>> {
            let mut at: HashMap<&str, usize> = HashMap::new();
            let mut out: Vec<Vec<usize>> = vec![];
            for &i in l {
                let whole = st.whole(&st.songs[i].id);
                match at.get(whole) {
                    Some(&n) => out[n].push(i),
                    None => {
                        at.insert(whole, out.len());
                        out.push(vec![i])
                    }
                }
            }
            out
        };
        let (pins, rest) = (units(&pins), units(&rest));
        let all = st.all_folders();
        let (mut rows, mut shown, mut y) = (vec![], vec![], 0f32);
        struct Walk<'a> {
            st: &'a Store,
            home: &'a [String],
            rest: &'a [Vec<usize>],
            all: &'a [String],
            core: &'a Core,
            busy: bool,
        }

        fn add(
            w: &Walk,
            unit: &[usize],
            deep: usize,
            seen: bool,
            from: Option<f32>,
            rows: &mut Vec<Row>,
            shown: &mut Vec<usize>,
            y: &mut f32,
        ) {
            shown.extend(unit);
            if !seen {
                return;
            }
            let first = &w.st.songs[unit[0]];
            let whole = w.st.whole(&first.id);
            let set = w.st.settings.together.contains_key(&first.id);
            let top = *y;
            rows.push(Row {
                id: format!("s{whole}"),
                what: if set {
                    What::Set(unit.to_vec())
                } else {
                    What::Song(unit[0])
                },
                y: *y,
                height: 68.,
                deep,
                from,
            });
            *y += 72.;
            // a single chart needs no row of its own
            if unit.contains(&w.core.song) && (set || first.charts.len() > 1) {
                for (i, j) in w.core.easy_first(unit) {
                    rows.push(Row {
                        id: format!("c{}-{j}", w.st.songs[i].id),
                        what: What::Chart(i, j),
                        y: *y,
                        height: 48.,
                        deep,
                        from: Some(top + 10.),
                    });
                    *y += 51.
                }
                *y += 8.
            }
        }

        fn walk(
            w: &Walk,
            p: &str,
            deep: usize,
            seen: bool,
            from: Option<f32>,
            rows: &mut Vec<Row>,
            shown: &mut Vec<usize>,
            y: &mut f32,
        ) {
            let pinned = |x: &str| w.st.settings.pinned.iter().any(|q| q.strip_prefix("pack:") == Some(x));
            let mut kids: Vec<&String> = w.all.iter().filter(|x| up(x) == p).collect();
            kids.sort_by_key(|x| !pinned(x));
            for k in kids {
                let n = w.rest.iter().filter(|u| inside(&w.home[u[0]], k)).count();
                if w.busy && n == 0 {
                    continue;
                }
                let open = w.core.is_open(k);
                let top = *y;
                if seen {
                    rows.push(Row {
                        id: format!("p{k}"),
                        what: What::Pack(k.clone(), n, open),
                        y: *y,
                        height: 56.,
                        deep,
                        from,
                    });
                    *y += 60.
                }
                walk(w, k, deep + 1, seen && open, Some(top + 10.), rows, shown, y);
                if seen && open {
                    *y += 6.
                }
            }
            let mut l: Vec<&Vec<usize>> = w.rest.iter().filter(|u| w.home[u[0]] == p).collect();
            if !p.is_empty() {
                l.sort_by_cached_key(|u| low(w.st.big_title(&w.st.songs[u[0]])))
            }
            for u in l {
                add(w, u, deep, seen, from, rows, shown, y)
            }
        }
        let w = Walk {
            st,
            home: &home,
            rest: &rest,
            all: &all,
            core: self,
            busy: self.searching(),
        };
        for u in &pins {
            add(&w, u, 0, true, None, &mut rows, &mut shown, &mut y)
        }
        walk(&w, "", 0, true, None, &mut rows, &mut shown, &mut y);
        let old: HashSet<String> = self.rows.iter().map(|r| r.id.clone()).collect();
        for r in rows.iter() {
            if !old.contains(&r.id) {
                self.at.remove(&r.id);
            }
        }
        self.rows = Arc::new(rows);
        self.shown = shown;
        self.dirty = false;
        // what you can't see anymore isn't selected
        if !self.picked.is_empty() {
            let order = self.list_order();
            self.picked.retain(|x| order.contains(x))
        }
    }

    fn centre(&mut self) {
        let pick = self.pick();
        let home = self.st().folder_of(&self.st().songs[self.song]);
        let r = self
            .rows
            .iter()
            .find(|r| matches!(r.what, What::Chart(s, c) if s == self.song && c == pick))
            .or(self
                .rows
                .iter()
                .find(|r| matches!(r.what, What::Song(s) if s == self.song)))
            .or(self
                .rows
                .iter()
                .rev()
                .find(|r| matches!(&r.what, What::Pack(p, ..) if inside(&home, p))))
            .or(self.rows.first());
        if let Some(r) = r {
            self.goal = r.y + r.height / 2.
        }
        self.fling = 0.
    }

    fn select(&mut self, s: usize, c: usize) {
        let other = s != self.song;
        self.song = s;
        let t = self.st().songs[s].title.clone();
        let set = self.set();
        set.song = t;
        set.pick = c;
        self.open_to(s);
        self.layout();
        self.centre();
        self.mini = None;
        self.message.clear();
        if other {
            self.fetch()
        }
        self.save()
    }

    /// Goes to a song, at the hardest chart you should get through.
    fn enter(&mut self, s: usize) {
        let st = self.st();
        let whole = st.whole(&st.songs[s].id);
        let mut l: Vec<usize> = self
            .shown
            .iter()
            .filter(|&&i| st.whole(&st.songs[i].id) == whole)
            .copied()
            .collect();
        if l.is_empty() {
            l.push(s)
        }
        let (i, j) = match self.fit_for_you(&l) {
            Ok(x) => x,
            Err(missing) => {
                // the one like the chart you were on, until all of them have a number
                let first = if l.len() == 1 {
                    (s, self.alike(s))
                } else {
                    self.same_keys(&l)[0]
                };
                if let Some((i, j)) = missing {
                    self.level(i, j);
                    self.fitting = Some((l, first))
                }
                first
            }
        };
        self.select(i, j)
    }

    /// The charts of some songs from easy to hard, only those with as many keys as you play now if there are any.
    fn same_keys(&self, l: &[usize]) -> Vec<(usize, usize)> {
        let st = self.st();
        let keys = st.songs[self.song].charts[self.pick()].keys;
        let all = self.easy_first(l);
        let same: Vec<(usize, usize)> = all
            .iter()
            .filter(|(i, j)| st.songs[*i].charts[*j].keys == keys)
            .copied()
            .collect();
        if same.is_empty() {
            all
        } else {
            same
        }
    }

    /// The hardest chart that isn't above what your runs say you can do, or the easiest when all of them are. The error
    /// is a chart whose difficulty isn't known yet, or nothing when there are no runs to go by.
    fn fit_for_you(&self, l: &[usize]) -> Result<(usize, usize), Option<(usize, usize)>> {
        let st = self.st();
        let order = self.same_keys(l);
        let keys = st.songs[order[0].0].charts[order[0].1].keys;
        let order: Vec<(usize, usize)> = order
            .into_iter()
            .filter(|(i, j)| st.songs[*i].charts[*j].keys == keys)
            .collect();
        if order.len() == 1 {
            return Ok(order[0]);
        }
        let you = if st.settings.etterna && keys == 4 {
            Some(self.player.skills[0] as f64).filter(|x| *x > 0.)
        } else {
            self.player.stars.get(&keys).copied()
        };
        let Some(you) = you else { return Err(None) };
        let mut best = order[0];
        for &(i, j) in &order {
            match self.hard.get(&self.hard_key(i, j)) {
                Some(hard) if *hard <= you + 0.005 => best = (i, j),
                Some(_) => {}
                None => return Err(Some((i, j))),
            }
        }
        Ok(best)
    }

    /// Moves on to the right chart once the numbers are there, unless you went somewhere else.
    fn fit_later(&mut self) {
        let Some((l, first)) = self.fitting.take() else { return };
        if self.scene != Scene::Menu || (self.song, self.pick()) != first {
            return;
        }
        match self.fit_for_you(&l) {
            Ok((i, j)) if (i, j) != first => self.select(i, j),
            Err(Some((i, j))) => {
                self.level(i, j);
                self.fitting = Some((l, first))
            }
            _ => {}
        }
    }

    fn alike(&self, s: usize) -> usize {
        let st = self.st();
        let now = &st.songs[self.song].charts[self.pick()];
        let l = &st.songs[s].charts;
        l.iter()
            .position(|c| c.keys == now.keys && c.name == now.name)
            .or(l.iter().position(|c| c.keys == now.keys))
            .unwrap_or(0)
    }

    /// The charts of these songs from easy to hard, with the same number of keys together. Until all of their numbers are
    /// known it goes by notes per second, so they don't jump around one by one.
    fn easy_first(&self, l: &[usize]) -> Vec<(usize, usize)> {
        let st = self.st();
        let mut all: Vec<((usize, usize), usize, Option<f64>, f64)> = vec![];
        for &i in l {
            for (j, c) in st.songs[i].charts.iter().enumerate() {
                let known = self.hard.get(&self.hard_key(i, j)).copied();
                let nps = if c.notes.len() < 2 { 0. } else { c.nps() };
                all.push(((i, j), c.keys, known, nps))
            }
        }
        let sure = all.iter().all(|x| x.2.is_some());
        let by = |x: &((usize, usize), usize, Option<f64>, f64)| if sure { x.2.unwrap_or(0.) } else { x.3 };
        all.sort_by(|a, b| a.1.cmp(&b.1).then(by(a).total_cmp(&by(b))));
        all.into_iter().map(|x| x.0).collect()
    }

    /// Puts the open song in order once all of its numbers are there. They are asked for even when they are out of view.
    fn sort_again(&mut self) {
        let l = self.st().members(self.song);
        let all: Vec<(usize, usize)> = self.easy_first(&l);
        let missing = all
            .iter()
            .find(|(i, j)| !self.hard.contains_key(&self.hard_key(*i, *j)))
            .copied();
        match missing {
            Some((i, j)) => {
                self.level(i, j);
            }
            None => {
                let rows: Vec<(usize, usize)> = self
                    .rows
                    .iter()
                    .filter_map(|r| match r.what {
                        What::Chart(i, j) => Some((i, j)),
                        _ => None,
                    })
                    .collect();
                let shown: Vec<(usize, usize)> = all.into_iter().filter(|x| rows.contains(x)).collect();
                if rows != shown {
                    // the one you are on stays where it is
                    let here = (self.song, self.pick());
                    let at = |c: &Core| {
                        let mine = |r: &&Row| matches!(r.what, What::Chart(i, j) if (i, j) == here);
                        c.rows.iter().find(mine).map_or(0., |r| r.y)
                    };
                    let was = at(self);
                    self.layout();
                    self.goal += at(self) - was
                }
            }
        }
    }

    /// Under what name the difficulty of a chart is kept.
    fn hard_key(&self, i: usize, c: usize) -> String {
        let st = self.st();
        let (s, set) = (&st.songs[i], &st.settings);
        let l = &s.charts[c];
        let ett = set.etterna && l.keys == 4;
        format!("{ett} {:.2} {} {}", set.rate, l.notes.len(), Store::key(s, c))
    }

    fn step(&mut self, d: i32) {
        let Some(at) = self.shown.iter().position(|&i| i == self.song) else {
            if let Some(&s) = self.shown.first() {
                let a = self.alike(s);
                self.select(s, a)
            }
            return;
        };
        if !self.rows.iter().any(|r| match &r.what {
            What::Song(i) => *i == self.song,
            What::Set(l) => l.contains(&self.song),
            _ => false,
        }) {
            let p = self.pick();
            return self.select(self.song, p);
        }
        // through the charts from easy to hard, then on to the next song
        let st = self.st();
        let unit = |i: usize| -> Vec<usize> {
            let whole = st.whole(&st.songs[i].id);
            let mine = |j: &&usize| st.whole(&st.songs[**j].id) == whole;
            self.shown.iter().filter(mine).copied().collect()
        };
        let now = unit(self.song);
        let order = self.easy_first(&now);
        let here = (self.song, self.pick());
        let c = order.iter().position(|x| *x == here).unwrap_or(0) as i32 + d;
        if c >= 0 && (c as usize) < order.len() {
            let (i, j) = order[c as usize];
            return self.select(i, j);
        }
        let next = if d > 0 {
            self.shown[at..].iter().find(|i| !now.contains(i))
        } else {
            self.shown[..at].iter().rev().find(|i| !now.contains(i))
        };
        if let Some(&s) = next {
            let l = self.easy_first(&unit(s));
            let (i, j) = if d > 0 { l[0] } else { l[l.len() - 1] };
            self.select(i, j)
        }
    }

    fn hop(&mut self, d: i32) {
        if self.shown.is_empty() {
            return;
        }
        let n = self.shown.len() as i32;
        let mut at = self
            .shown
            .iter()
            .position(|&i| i == self.song)
            .map_or(0, |a| a as i32 + d);
        let st = self.st();
        let whole = |at: i32| st.whole(&st.songs[self.shown[at.rem_euclid(n) as usize]].id);
        let here = st.whole(&st.songs[self.song].id);
        // past the ones that came with this one
        for _ in 0..n {
            if whole(at) != here {
                break;
            }
            at += d.signum()
        }
        // backwards ends up at the last of the others, so on to their first
        for _ in 0..n {
            if d > 0 || whole(at) == here || whole(at - 1) != whole(at) {
                break;
            }
            at -= 1
        }
        let s = self.shown[at.rem_euclid(n) as usize];
        if s != self.song {
            self.enter(s)
        }
    }

    fn hop_pack(&mut self, d: i32) {
        let Some(mut i) = self.shown.iter().position(|&i| i == self.song).map(|x| x as i32) else {
            return;
        };
        let st = self.st();
        let h = |i: i32| {
            self.shown.get(i as usize).map(|&s| {
                if st.settings.pinned.iter().any(|x| x == st.whole(&st.songs[s].id)) {
                    "*".to_string()
                } else {
                    st.folder_of(&st.songs[s])
                }
            })
        };
        let p = h(i);
        while i >= 0 && h(i).is_some() && h(i) == p {
            i += d
        }
        if d < 0 && i >= 0 {
            let q = h(i);
            while i > 0 && h(i - 1) == q {
                i -= 1
            }
        }
        if i >= 0 && h(i).is_some() {
            let s = self.shown[i as usize];
            self.enter(s)
        }
    }

    fn toggle(&mut self, p: &str) {
        // the folder you clicked stays under your mouse, everything else moves around it
        let id = format!("p{p}");
        let y0 = self.rows.iter().find(|r| r.id == id).map_or(0., |r| r.y);
        let open = self.is_open(p);
        if self.searching() {
            if open {
                self.shut.insert(p.into());
            } else {
                self.shut.remove(p);
            }
        } else {
            self.set().open = if open { up(p) } else { p.into() }
        }
        self.save();
        self.layout();
        let d = self.rows.iter().find(|r| r.id == id).map_or(0., |r| r.y) - y0;
        for v in self.at.values_mut() {
            *v += d
        }
        self.pos += d;
        self.goal = self.pos
    }

    /// Selects songs like files in Windows: Ctrl adds or takes away one, Shift takes all from the last one to this.
    fn pick_more(&mut self, id: String) {
        let order = self.list_order();
        let st = self.st();
        let here = st.whole(&st.songs[self.song].id).to_string();
        let from = self
            .pick_from
            .clone()
            .filter(|x| order.contains(x))
            .or(Some(here.clone()).filter(|x| order.contains(x)));
        if let (true, Some(from)) = (self.mods_down.1, from) {
            let at = |x: &str| order.iter().position(|y| y == x).unwrap_or(0);
            let (a, b) = (at(&from), at(&id));
            if !self.mods_down.0 {
                self.picked.clear()
            }
            for x in &order[a.min(b)..=a.max(b)] {
                if !self.picked.contains(x) {
                    self.picked.push(x.clone())
                }
            }
            self.pick_from = Some(from);
            return;
        }
        // the song you are on is where a selection starts
        if self.picked.is_empty() && order.contains(&here) && here != id {
            self.picked.push(here)
        }
        match self.picked.iter().position(|x| *x == id) {
            Some(i) => {
                self.picked.remove(i);
            }
            None => self.picked.push(id.clone()),
        }
        self.pick_from = Some(id)
    }

    /// The songs you can see in the list, from top to bottom.
    fn list_order(&self) -> Vec<String> {
        let st = self.st();
        let id = |i: usize| Some(st.whole(&st.songs[i].id).to_string());
        self.rows
            .iter()
            .filter_map(|r| match &r.what {
                What::Song(i) => id(*i),
                What::Set(l) => id(l[0]),
                _ => None,
            })
            .collect()
    }

    /// The selected songs, in the order of the list, each by the first of the ones that came with it.
    fn picked_songs(&self) -> Vec<usize> {
        let st = self.st();
        self.list_order()
            .iter()
            .filter(|x| self.picked.contains(x))
            .filter_map(|x| st.songs.iter().position(|s| st.whole(&s.id) == x))
            .collect()
    }

    /// What a right-click on a song is about: all of the selection when it is in there, or else only that song.
    fn ctx_for(&mut self, i: usize) -> context::Ctx {
        let st = self.st();
        let mine = self.picked.iter().any(|x| x == st.whole(&st.songs[i].id));
        if mine && self.picked.len() > 1 {
            return context::Ctx::Songs(self.picked_songs());
        }
        self.picked.clear();
        context::Ctx::Song(i)
    }

    /// F and P: stars or pins the selected songs, or the one you are on. If all of them are already, it takes it away.
    fn mark_songs(&mut self, star: bool) {
        let mut l = self.picked_songs();
        if l.is_empty() {
            l.push(self.song)
        }
        let st = self.st();
        let ids: Vec<String> = l.iter().map(|&i| st.whole(&st.songs[i].id).to_string()).collect();
        let set = self.set();
        let marked = if star { &mut set.starred } else { &mut set.pinned };
        let off = ids.iter().all(|x| marked.contains(x));
        marked.retain(|x| !ids.contains(x));
        if !off {
            marked.extend(ids)
        }
        self.save();
        self.layout();
        self.centre()
    }

    fn mark(&mut self, star: bool, id: String) {
        let s = self.set();
        let l = if star { &mut s.starred } else { &mut s.pinned };
        if let Some(i) = l.iter().position(|x| *x == id) {
            l.remove(i);
        } else {
            l.push(id)
        }
        self.save();
        self.layout();
        self.centre()
    }

    // ---- playing
    /// Puts on the skin and layout for the picked chart. The pictures load beside the game.
    /// Shows the pictures of the song you are on. They load beside the game, once you stop on a song.
    fn hang(&mut self, p: &mut Pen) {
        // nothing stays loaded in the menu
        if !matches!(self.scene, Scene::Play | Scene::Pause) || self.duo_old {
            self.duo_old = false;
            if let Some((_, (from, n))) = self.duo.take() {
                p.drop_pictures(from, n)
            }
        }
        if let Some((mut d, l)) = self.new_duo.take() {
            let at = d.put(p, l);
            self.duo = Some((d, at));
            self.duo_coming = false
        }
        if let (Some((d, _)), Some(r)) = (&mut self.duo, &self.run) {
            d.follow(r)
        }
        if let Some((id, l)) = self.new_art.take() {
            if id == self.art_of {
                for o in [self.back.take(), self.card.take()].into_iter().flatten() {
                    p.drop_pictures(o.tex, 1)
                }
                let mut put = |i: Option<skin::Image>| {
                    i.map(|i| {
                        let (w, h) = (i.width as f32, i.height as f32);
                        Shown {
                            tex: p.add_pictures(vec![i]),
                            width: w,
                            height: h,
                        }
                    })
                };
                let [a, b] = l;
                self.back = put(a);
                self.card = put(b);
                self.art_at = Instant::now()
            }
        }
        if matches!(self.scene, Scene::Play | Scene::Pause) {
            return;
        }
        let id = &self.st().songs[self.song].id;
        if *id != self.art_of {
            let id = id.clone();
            self.art_of = id.clone();
            self.art_job = Some((id, Instant::now() + Duration::from_millis(90)));
            for o in [self.back.take(), self.card.take()].into_iter().flatten() {
                p.drop_pictures(o.tex, 1)
            }
        }
        if self.art_job.as_ref().map_or(false, |j| Instant::now() >= j.1) {
            let (id, _) = self.art_job.take().unwrap();
            let (d, tx) = (self.st().song_dir(&id), self.news.0.clone());
            std::thread::spawn(move || {
                let l = crate::art::open(&d);
                if l.iter().any(|x| x.is_some()) {
                    let _ = tx.send(News::Art(id, l));
                }
            });
        }
    }

    /// The key count the skin is shown for: the one picked in the editor, or else that of the chart.
    fn skin_keys(&self) -> usize {
        match (&self.target, &self.edit) {
            (Some(t), _) => t.keys,
            (_, Some(e)) => e.run.lanes.len(),
            _ => {
                let st = self.st();
                st.songs[self.song].charts[st.settings.pick].keys
            }
        }
    }

    fn dress(&mut self, p: &mut Pen) {
        if self.art == 0 {
            self.art = p.add_pictures(field::mine_art())
        }
        for (j, k, t) in std::mem::take(&mut self.thumbs) {
            self.thumb(p, j, k, t)
        }
        for i in self.old_thumbs.drain(..) {
            p.drop_pictures(i, 1)
        }
        if let Some(mut r) = self.fresh.take() {
            let l = std::mem::take(&mut r.images);
            let n = l.len() as u32;
            let a = p.add_pictures(l);
            r.settle(a);
            if let Some((o, n)) = self.coming.replace((r, n)) {
                p.drop_pictures(o.first, n)
            }
        }
        if self.coming.as_ref().map_or(false, |(r, n)| p.has_all(r.first + n)) {
            if let Some((o, n)) = std::mem::replace(&mut self.ready, self.coming.take()) {
                p.drop_pictures(o.first, n)
            }
            self.skin_wait = false;
            if let Some(a) = self.play_next.take() {
                self.launch(a)
            }
        }
        if matches!(self.scene, Scene::Play | Scene::Pause) {
            return;
        }
        let (k, game) = (self.skin_keys(), self.target.as_ref().map(|t| t.game));
        let st = self.st();
        if self
            .skin_for
            .as_ref()
            .map_or(false, |x| x.0 == st.settings.skin && x.1 == k)
        {
            return;
        }
        let id = st.settings.skin.clone();
        let s = st.skins.iter().find(|s| s.id == id).cloned();
        // Undo can't go back to what belongs to another key count
        let other = self.skin_for.as_ref().map_or(false, |x| x.1 != k);
        self.skin_for = Some((id.clone(), k));
        self.skin_job += 1;
        for (o, n) in [self.ready.take(), self.coming.take()].into_iter().flatten() {
            p.drop_pictures(o.first, n)
        }
        match s {
            None => {
                self.set().use_look("plain", Look::default());
                self.skin_wait = false
            }
            Some(s) => {
                let base = crate::forge::first_look(self.st(), &s, k, game);
                self.set().use_look(&crate::forge::look_key(&id, k, game), base);
                let look = self.cfg().look.clone();
                let speed = self.cfg().speed;
                if let Some(e) = self.edit.as_mut().filter(|_| game.is_some() || other) {
                    e.start_over(look.clone(), speed)
                }
                self.skin_wait = true;
                let (tx, job) = (self.news.0.clone(), self.skin_job);
                std::thread::spawn(move || {
                    let _ = tx.send(News::Skin(job, Box::new(skin::prepare(&s, k, &look))));
                });
            }
        }
    }

    /// Loads the skin again with other pictures. The old ones stay up until the new ones are ready.
    fn redress(&mut self) {
        let Some((id, k)) = self.skin_for.clone() else { return };
        let Some(s) = self.st().skins.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        let look = self.cfg().look.clone();
        self.skin_job += 1;
        self.skin_wait = true;
        let (tx, job) = (self.news.0.clone(), self.skin_job);
        std::thread::spawn(move || {
            let _ = tx.send(News::Skin(job, Box::new(skin::prepare(&s, k, &look))));
        });
    }

    fn begin(&mut self, auto: bool) {
        self.replay = None;
        self.launch(auto)
    }

    /// Shows a run of the chart you are on again, the way it was played.
    fn watch(&mut self, run: Record) {
        self.replay = Some(Replay::new(run));
        self.launch(false)
    }

    /// Starts the chart, or the replay when there is one.
    /// Gets a song from a Friday Night Funkin' mod ready to look like it does there, beside the game.
    fn call_singers(&mut self, pick: usize) {
        self.duo_old = true;
        self.new_duo = None;
        self.duo_coming = false;
        let st = self.st();
        let s = &st.songs[self.song];
        // these change how notes are drawn, which only our own lanes can do
        let m = self.run.as_ref().map_or(Mods::default(), |r| r.mods);
        let odd = m.hidden || m.fadein || m.flash || m.mines || m.cover > 0;
        if !st.settings.singers || odd || !crate::cast::is_theirs(&st.song_dir(&s.id)) {
            return;
        }
        let l = crate::cast::find(&st.dir, &st.song_dir(&s.id));
        let (you, other) = crate::cast::other_of(s, pick);
        // the other side plays itself
        let other = other.map(|i| {
            let set = &st.settings;
            let rate = self.run.as_ref().map_or(1., |r| r.rate);
            let none = Extras::default();
            Run::new(s, &s.charts[i], true, rate, set.judge, false, Mods::default(), 0, &none)
        });
        self.duo_coming = true;
        let (run, tx) = (self.tries, self.news.0.clone());
        std::thread::spawn(move || {
            let mut images = vec![];
            let mut singers = [None, None];
            for (i, p) in l[..2].iter().enumerate() {
                if let Some((s, image)) = p.as_ref().and_then(|p| crate::cast::load(p)) {
                    singers[i] = Some(s);
                    images.push((i, image))
                }
            }
            if let Some(i) = l[2].as_ref().and_then(|p| crate::cast::load_arrows(p)) {
                images.push((2, i))
            }
            let _ = tx.send(News::Duo(run, crate::cast::Stage::new(singers, you, other), images));
        });
    }

    fn launch(&mut self, auto: bool) {
        if self.pcm.is_none() {
            // the song still loads
            self.start_next = Some(auto);
            return;
        }
        if self.skin_wait || !self.pitched() {
            self.play_next = Some(auto);
            return;
        }
        let p0 = self.sound_now();
        let Some(p) = self.pcm.clone() else { return };
        let pick = self.pick();
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let st = self.st();
        let s = &st.songs[self.song];
        let c = &s.charts[pick];
        if c.notes.is_empty() {
            self.message = "This chart is empty.".into();
            return;
        }
        let set = &st.settings;
        let (rate, judge, releases, mods, seed) = match &self.replay {
            Some(Replay { of, .. }) => (of.rate, of.judge, of.timed_releases, of.mods, of.seed),
            None => (set.rate, set.judge, set.timed_releases, set.mods, self.seed),
        };
        let extra = if mods.sv || mods.mines {
            st.extras(s, c)
        } else {
            Extras {
                od: Some(st.od(s, c)),
                ..Default::default()
            }
        };
        let mut run = Run::new(s, c, auto, rate, judge, releases, mods, seed, &extra);
        run.osu_on = st.settings.osu_acc;
        run.replay = self.replay.is_some();
        self.codes = st.settings.keys[&c.keys].iter().map(|k| input::code_of(k)).collect();
        if let Some(x) = &mut self.replay {
            x.rewind(&run)
        }
        self.run = Some(run);
        let (p, sp) = p0.unwrap_or((p, rate));
        self.audio.play(p, -2. * rate / (rate / sp), sp, 0., 0.);
        while self.input.keys.try_recv().is_ok() {}
        self.scene = Scene::Play;
        self.tries += 1;
        self.call_singers(pick);
        self.popup = Popup::None;
        self.preview = false;
        self.meter = Meter::default();
        self.typing = false;
    }

    fn song_time(&self, t: Instant) -> Option<f64> {
        let r = self.run.as_ref()?;
        Some(self.audio.at(t, r.rate)? - self.cfg().offset / 1000.)
    }

    fn scroll_by(&mut self, d: f64) {
        let s = self.set();
        s.speed = (s.speed + d).clamp(10., 45.);
        self.speed_at = Some(Instant::now());
        self.save()
    }

    fn pause(&mut self) {
        if self.scene != Scene::Play {
            return;
        }
        if self.testing {
            return self.test_end();
        }
        if let Some(r) = &mut self.run {
            self.paused = r.now;
            if !r.replay && !r.auto {
                r.play(Act::Pause, self.paused)
            }
            if !r.replay {
                r.down.fill(false)
            }
        }
        self.audio.stop();
        self.scene = Scene::Pause
    }

    /// More than 4 seconds until the first note.
    fn empty_intro(&self) -> bool {
        self.scene == Scene::Play
            && self.freeze.is_none()
            && self.run.as_ref().map_or(false, |r| r.start - r.now > 4. * r.rate)
    }

    /// Goes to 2.5 seconds before the first note.
    fn skip_intro(&mut self) {
        let Some(p) = self.pcm.clone() else { return };
        let off = self.cfg().offset / 1000.;
        let Some(r) = &mut self.run else { return };
        let rate = r.rate;
        r.now = r.start - 2.5 * rate;
        r.down.fill(false);
        let at = r.now + off;
        let (p, sp) = self.sound_now().unwrap_or((p, rate));
        self.audio.play(p, at / (rate / sp), sp, 0.15, 0.);
        while self.input.keys.try_recv().is_ok() {}
    }

    fn resume(&mut self) {
        let Some(p) = self.pcm.clone() else { return };
        let off = self.cfg().offset / 1000.;
        let at = self.paused + off;
        let Some(r) = &mut self.run else { return };
        for l in &mut r.lanes {
            for n in l {
                if n.state == State::Holding && !r.replay {
                    n.life = 6.8
                }
            }
        }
        let rate = r.rate;
        r.now = self.paused;
        let (p, sp) = self.sound_now().unwrap_or((p, rate));
        let z = rate / sp;
        self.audio.play(p, (at - 1.2 * rate) / z, sp, 0., at / z);
        while self.input.keys.try_recv().is_ok() {}
        self.scene = Scene::Play
    }

    /// Back to the menu. The song goes on from where it is, and only starts over when it had already ended.
    fn menu(&mut self) {
        let (from, len) = (self.scene, self.pcm.as_ref().map_or(0., |p| p.seconds()));
        let now = if self.paused_at.is_some() {
            self.music_at()
        } else {
            self.audio
                .at(Instant::now(), self.speed())
                .filter(|_| self.audio.playing())
        };
        let at = match from {
            Scene::Compose => self.left_at.take(),
            Scene::Pause => Some(self.paused.max(0.)),
            _ => now,
        }
        .filter(|t| *t < len - 1.);
        let on =
            self.cfg().menu_song && at.is_some() && now.is_some() && !matches!(from, Scene::Compose | Scene::Pause);
        if !on {
            self.audio.stop()
        }
        // a replay can have another speed than the menu
        let on = on && self.speed() == self.cfg().rate;
        self.replay = None;
        self.start_next = None;
        self.run = None;
        self.result = None;
        self.scores.open = None;
        self.scene = Scene::Menu;
        self.layout();
        self.centre();
        if !on && self.cfg().menu_song {
            self.music(at)
        }
    }

    fn finish(&mut self) {
        if self.paused_at.is_some() {
            self.paused_at = Some(self.audio.at(Instant::now(), self.speed()).unwrap_or(-1.));
            self.audio.stop()
        }
        if self.testing {
            return self.test_end();
        }
        if self.run.as_ref().map_or(true, |r| r.failed.is_some() && !r.replay) {
            self.audio.stop()
        }
        let Some(r) = self.run.take() else { return };
        if let Some(x) = &self.replay {
            // back to how the run really went
            self.result = Some((x.of.clone(), false, false));
            self.scene = Scene::Done;
            return;
        }
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as f64;
        let rec = Record::of(&r, at);
        let (s, c) = (self.song, self.pick());
        let new = if r.auto {
            false
        } else {
            self.store.as_mut().unwrap().finish(s, c, &rec)
        };
        self.result = Some((rec, new, r.auto));
        self.scores.open = None;
        self.scores.tab = scores::Tab::Last;
        self.done_at = Instant::now();
        self.scene = Scene::Done
    }

    fn tick_play(&mut self, now: Instant) {
        if let Some(t) = self.freeze {
            let r = self.run.as_mut().unwrap();
            while r.now < t {
                let to = (r.now + 1. / 120.).min(t);
                match &mut self.replay {
                    Some(x) => x.go(r, to),
                    None => r.update(to),
                }
            }
            return;
        }
        while let Ok(k) = self.input.keys.try_recv() {
            let Some(t) = self.song_time(k.at) else { continue };
            if !self.focused {
                continue;
            }
            if let Some(c) = self.codes.iter().position(|x| *x == k.code) {
                let w = now.saturating_duration_since(k.at).as_secs_f64();
                let r = self.run.as_mut().unwrap();
                if r.auto || r.replay {
                    continue;
                }
                if k.down {
                    if !r.down[c] {
                        self.perf.key(w);
                        self.meter.key_sum += w;
                        self.meter.key_n += 1;
                        self.meter.key_worst = self.meter.key_worst.max(w)
                    }
                    r.play(Act::Press(c as u8), t)
                } else {
                    r.play(Act::Release(c as u8), t)
                }
            }
        }
        if let Some(t) = self.song_time(now) {
            let r = self.run.as_mut().unwrap();
            match &mut self.replay {
                Some(x) => x.go(r, t),
                None => r.update(t),
            }
            let noise = std::mem::take(&mut r.noise);
            if noise > 0 {
                if let Some((s, _)) = &self.ready {
                    for i in 0..2 {
                        if noise & (1 << i) > 0 {
                            if let Some(s) = &s.sounds[i] {
                                self.audio.blip(s)
                            }
                        }
                    }
                }
            }
            let r = self.run.as_mut().unwrap();
            let over = match &self.replay {
                Some(x) => x.over(r, t),
                None => r.failed.is_some() || t > r.end + 1.2 * r.rate,
            };
            if over {
                self.finish()
            }
        }
    }

    // ---- keys and mouse for the menus
    fn takes_text(&self) -> bool {
        self.typing && self.scene == Scene::Menu || self.boxed() || self.field.is_some()
    }

    fn text(&mut self, s: &str) {
        if self.store.is_none() {
            return;
        }
        if let Some((id, f)) = &mut self.field {
            let num = *id > 2;
            if f.chars().count() < 80 {
                f.extend(
                    s.chars()
                        .filter(|c| !c.is_control() && (!num || c.is_ascii_digit() || matches!(c, '.' | '-'))),
                )
            }
            return;
        }
        let t: String = s.chars().filter(|c| !c.is_control()).collect();
        if t.is_empty() {
            return;
        }
        if let Some(b) = self.text_box() {
            if b.chars().count() < 80 {
                b.push_str(&t)
            }
            self.skin_to = 0.
        } else if self.typing {
            self.query.push_str(&t);
            self.shut.clear();
            self.layout();
            self.centre()
        }
    }

    /// Copy, cut and paste. The boxes have no selection, so copying takes all of it.
    fn clip_key(&mut self, name: &str) {
        let search = self.field.is_none() && !self.boxed();
        if name == "KeyV" {
            if let Some(t) = crate::clip::get() {
                let line = t.split_whitespace().collect::<Vec<_>>().join(" ");
                let line: String = line.chars().take(80).collect();
                self.text(&line)
            }
            return;
        }
        let all = if let Some((_, f)) = &mut self.field {
            f
        } else if search {
            &mut self.query
        } else if let Some(b) = self.text_box() {
            b
        } else {
            return;
        };
        if all.is_empty() || !crate::clip::set(all) || name == "KeyC" {
            return;
        }
        all.clear();
        if search {
            self.layout();
            self.centre()
        }
    }

    fn perf_file(&self) -> PathBuf {
        self.st().dir.join("performance.txt")
    }

    /// Finishes the performance report and waits until it is written.
    fn end_log(&mut self) {
        if self.store.is_some() {
            if let Some(writing) = self.perf.close(self.perf_file()) {
                let _ = writing.join();
            }
        }
    }

    /// Tells the performance log about the frame before this one.
    fn log_frame(&mut self, g: &mut Gfx, now: Instant, limit: f64) {
        let on = self.store.as_ref().map_or(false, |s| s.settings.perf);
        g.time(on);
        if !on {
            return;
        }
        let key = match self.scene {
            Scene::Play | Scene::Pause => (1, self.tries),
            Scene::Menu | Scene::Done => (0, 0),
            Scene::Edit | Scene::Compose => (2, 0),
        };
        if self.perf.is_new(key) {
            self.perf.close(self.perf_file());
            let section = self.section(g, key.0);
            self.perf.open(key, section)
        }
        if self.scene == Scene::Pause || !self.focused {
            return self.perf.skip();
        }
        let at = self.run.as_ref().filter(|_| key.0 == 1).map(|r| r.now);
        let parts = Parts { limit, ..self.parts };
        self.perf.frame(now, parts, at, g.card.take())
    }

    fn section(&self, g: &Gfx, kind: u8) -> perf::Section {
        let (st, v) = (self.st(), &self.cfg().video);
        let name = match kind {
            1 => {
                let s = &st.songs[self.song];
                let speed = self.run.as_ref().map_or(1., |r| r.rate);
                format!("{}, {}, {speed:.2}x", s.title, s.charts[self.pick()].name)
            }
            2 => "Editor".into(),
            _ => "Menu".into(),
        };
        let size = self.win.inner_size();
        let hz = self.win.current_monitor().and_then(|m| m.refresh_rate_millihertz());
        let cap = if kind == 1 { v.cap } else { v.menu_cap.max(v.cap) };
        perf::Section {
            name,
            about: vec![
                format!("{} Featherkey {}", perf::date(), env!("CARGO_PKG_VERSION"))
                    .trim()
                    .into(),
                format!("{}, {}, {}", perf::processor(), g.name, g.api),
                format!(
                    "{}x{}, {}{}",
                    size.width,
                    size.height,
                    hz.map_or(String::new(), |hz| format!("{:.0} Hz, ", hz as f64 / 1000.)),
                    match (v.sync, cap) {
                        (Sync::VSync, _) => "VSync".into(),
                        (_, 0) => "unlimited".into(),
                        _ => format!("limit {cap}"),
                    }
                ),
            ],
            vsync: v.sync == Sync::VSync,
            threads: perf::threads(),
            ..Default::default()
        }
    }

    fn copy_log(&mut self) {
        if let Some((_, l)) = &self.log {
            if crate::clip::set(&l.join("\n")) {
                self.copied = Some(Instant::now())
            }
        }
    }

    fn key(&mut self, name: &str, again: bool) {
        if self.store.is_none() {
            return;
        }
        if self.mods_down.0 && self.wait_key.is_none() && matches!(name, "KeyC" | "KeyX" | "KeyV") {
            if self.takes_text() {
                return self.clip_key(name);
            }
            if self.scene == Scene::Menu {
                if name == "KeyC" {
                    self.copy_log()
                }
                return;
            }
        }
        if let Some((k, i)) = self.wait_key {
            if name != "Escape" && input::code_of(name) != 0 {
                let l = self.set().keys.get_mut(&k).unwrap();
                let old = l[i].clone();
                if let Some(j) = l.iter().position(|x| x == name) {
                    l[j] = old
                }
                l[i] = name.into();
                self.save()
            }
            self.wait_key = None;
            return;
        }
        match self.scene {
            Scene::Edit => {
                if name == "KeyK" && !self.skin_typing {
                    if !again {
                        self.hush()
                    }
                } else {
                    self.edit_key(name, again)
                }
            }
            Scene::Compose => self.compose_key(name, again),
            Scene::Play => {
                if name == "Space" && !again && self.empty_intro() {
                    return self.skip_intro();
                }
                if self.codes.contains(&input::code_of(name)) {
                    return;
                }
                match name {
                    "F3" => self.scroll_by(-1.),
                    "F4" => self.scroll_by(1.),
                    "Escape" => self.pause(),
                    _ => {}
                }
            }
            Scene::Pause => match name {
                "Escape" | "Enter" if !again => self.resume(),
                "Backquote" => {
                    let a = self.run.as_ref().map_or(false, |r| r.auto);
                    self.launch(a)
                }
                _ => {}
            },
            Scene::Done => match name {
                "KeyK" if !again && self.done_at.elapsed() > Duration::from_millis(1500) => self.hush(),
                "Escape" if !again => self.menu(),
                "Backquote" | "Enter" if !again && self.scores.open.as_ref().map_or(true, |x| x.playable) => {
                    let a = self.result.as_ref().map_or(false, |r| r.2);
                    self.begin(a)
                }
                _ => {}
            },
            Scene::Menu => {
                if self.context_menu.is_some() {
                    match name {
                        "Escape" => self.ctx_back(),
                        "Enter" | "NumpadEnter" if !again => self.ctx_enter(),
                        "Backspace" => {
                            if let Some(b) = self.text_box() {
                                b.pop();
                            }
                        }
                        _ => {}
                    }
                    return;
                }
                if name == "KeyZ" && self.mods_down.0 && !again && !self.typing {
                    return self.undelete();
                }
                if self.popup != Popup::None {
                    match name {
                        "Enter" | "NumpadEnter" if self.popup == Popup::Quit && !again => self.leave = true,
                        "Escape" if self.skin_typing => self.skin_typing = false,
                        "Escape" => self.close(),
                        "Enter" if self.popup == Popup::Forge => {
                            if self.make.naming {
                                self.forge_done()
                            }
                        }
                        "Backspace" if self.boxed() => {
                            if let Some(b) = self.text_box() {
                                b.pop();
                            }
                        }
                        _ if self.boxed() => {}
                        "KeyS" if self.popup == Popup::Settings && !again => {
                            self.log = None;
                            self.close()
                        }
                        "KeyM" if self.popup == Popup::Settings && self.log.is_none() && !again => {
                            if self.section == MODS_TAB {
                                self.close()
                            } else {
                                self.open_mods()
                            }
                        }
                        "KeyK" if !again => self.hush(),
                        _ => {}
                    }
                    return;
                }
                if self.typing {
                    match name {
                        "Escape" => {
                            if self.query.is_empty() {
                                self.typing = false
                            } else {
                                self.query.clear();
                                self.layout();
                                self.centre()
                            }
                        }
                        "Enter" => {
                            if !self.shown.contains(&self.song) {
                                if let Some(&s) = self.shown.first() {
                                    self.enter(s)
                                }
                            }
                            self.typing = false
                        }
                        "Backspace" => {
                            self.query.pop();
                            self.layout();
                            self.centre()
                        }
                        "ArrowDown" => self.step(1),
                        "ArrowUp" => self.step(-1),
                        _ => {}
                    }
                    return;
                }
                match name {
                    "ArrowDown" => self.step(1),
                    "ArrowUp" => self.step(-1),
                    "ArrowRight" => self.hop(1),
                    "ArrowLeft" => self.hop(-1),
                    "PageDown" => self.hop_pack(1),
                    "PageUp" => self.hop_pack(-1),
                    _ if again => {}
                    "Enter" | "NumpadEnter" => self.begin(false),
                    "Space" => {
                        self.preview = !self.preview;
                        self.mini = None;
                        if self.preview && !self.going() {
                            self.music(None)
                        } else if !self.preview && !self.cfg().menu_song {
                            self.audio.stop()
                        }
                    }
                    "KeyS" | "KeyO" => {
                        self.popup = Popup::Settings;
                        self.scroll = 0.
                    }
                    "KeyM" => self.open_mods(),
                    "KeyK" => self.hush(),
                    "KeyC" => self.customize(),
                    "KeyE" => {
                        let c = self.pick();
                        self.compose(c)
                    }
                    "Slash" => self.typing = true,
                    "KeyF" | "KeyP" => self.mark_songs(name == "KeyF"),
                    "Escape" if !self.picked.is_empty() => self.picked.clear(),
                    "Minus" | "NumpadSubtract" => self.rate(-0.05),
                    "Equal" | "NumpadAdd" => self.rate(0.05),
                    "Escape" if self.searching() => {
                        self.query.clear();
                        self.star_only = false;
                        self.filter = Filter::default();
                        self.layout();
                        self.centre()
                    }
                    "Escape" => self.popup = Popup::Quit,
                    _ => {}
                }
            }
        }
    }

    fn close(&mut self) {
        if self.log.take().is_some() && self.popup == Popup::Settings {
            return;
        }
        self.popup = match self.popup {
            Popup::Skins | Popup::Forge => Popup::Settings,
            _ => Popup::None,
        };
        self.wait_key = None;
        self.skin_typing = false;
        self.save()
    }

    fn open_mods(&mut self) {
        self.popup = Popup::Settings;
        self.section = MODS_TAB;
        self.scroll = 0.;
        self.scroll_to = 0.
    }

    fn rate(&mut self, d: f64) {
        let at = self.music_at();
        let s = self.set();
        s.rate = (((s.rate + d) * 20.).round() / 20.).clamp(0.5, 2.);
        self.save();
        if let Some(t) = at {
            self.music(Some(t))
        }
    }

    /// Makes a folder with the typed name, or gives `old` that name and place. Gives back where it is.
    fn keep_folder(&mut self, place: &str, old: Option<&str>) -> String {
        let name = self.box_text.trim().replace(['/', '\\'], "-");
        let p = join(place, &name);
        if let Some(old) = old {
            if p != old && !inside(place, old) {
                self.move_path(old, &p)
            }
        }
        let s = self.set();
        if !s.folders.contains(&p) {
            s.folders.push(p.clone())
        }
        s.open = p.clone();
        self.save();
        self.layout();
        if let Some(r) = self.rows.iter().find(|r| r.id == format!("p{p}")) {
            self.goal = r.y + 28.
        }
        p
    }

    fn move_path(&mut self, a: &str, b: &str) {
        let to = |p: &str| {
            if inside(p, a) {
                join(b, p[a.len()..].trim_start_matches('/'))
            } else {
                p.to_string()
            }
        };
        let l: Vec<(String, String)> = {
            let st = self.st();
            st.songs
                .iter()
                .map(|s| (st.whole(&s.id).to_string(), st.folder_of(s)))
                .filter(|x| inside(&x.1, a))
                .collect()
        };
        let s = self.set();
        for (id, p) in l {
            s.folder_of.insert(id, to(&p));
        }
        s.folders = s.folders.iter().map(|x| to(x)).filter(|x| !x.is_empty()).collect();
        s.pinned = s
            .pinned
            .iter()
            .map(|x| x.strip_prefix("pack:").map_or(x.clone(), |p| format!("pack:{}", to(p))))
            .filter(|x| x != "pack:")
            .collect();
        s.open = to(&s.open.clone())
    }

    /// Adds songs, skins or a backup. The songs wait in another thread meanwhile, so the window stays alive.
    fn take_files(&mut self, p: Vec<PathBuf>) {
        if self.scene == Scene::Edit {
            self.customize_done()
        }
        if self.scene == Scene::Compose {
            self.compose_done()
        }
        if self.scene != Scene::Menu || p.is_empty() {
            return;
        }
        self.preview = false;
        self.typing = false;
        let Some(mut st) = self.store.take() else { return };
        self.song_id = Some(st.songs[self.song].id.clone());
        if self.pcm.is_none() {
            self.audio.stop();
            self.load += 1
        }
        self.load_at = None;
        self.fast_job = None;
        self.fast_from = None;
        self.play_next = None;
        self.replay = None;
        self.scrub = None;
        self.popup = Popup::None;
        self.busy = "Reading your files".into();
        let tx = self.news.0.clone();
        std::thread::spawn(move || {
            let t = tx.clone();
            let r = st.take(&p, &mut |m| {
                let _ = t.send(News::Say(m));
            });
            let _ = tx.send(News::Backup(Box::new(st), r));
        });
    }

    fn browse(&self) {
        #[cfg(windows)]
        {
            let tx = self.news.0.clone();
            std::thread::spawn(move || {
                if let Some(p) = rfd::FileDialog::new()
                    .add_filter(
                        "Songs, skins and backups",
                        &[
                            "osz", "qp", "osk", "qs", "zip", "smzip", "fnfc", "7z", "osu", "qua", "sm", "ssc",
                        ],
                    )
                    .pick_files()
                {
                    let _ = tx.send(News::Picked(p));
                }
            });
        }
    }

    /// Asks where to save, then writes the file beside the game.
    /// A song with all of its charts, and all the ones that came with it.
    fn whole_song(&self, i: usize) -> Vec<(usize, Vec<usize>)> {
        let st = self.st();
        let charts = |i: usize| (0..st.songs[i].charts.len()).collect();
        st.members(i).into_iter().map(|i| (i, charts(i))).collect()
    }

    fn export(&mut self, songs: Vec<(usize, Vec<usize>)>, k: export::Kind, to: Option<PathBuf>) {
        let st = Store::open();
        let here = self.st();
        let title = if songs.len() > 1 {
            here.big_title(&here.songs[songs[0].0]).to_string()
        } else {
            here.songs[songs[0].0].title.clone()
        };
        let songs: Vec<(String, Vec<usize>)> = songs.into_iter().map(|(i, c)| (here.songs[i].id.clone(), c)).collect();
        let end = if k == export::Kind::Own && songs.len() > 1 {
            "zip"
        } else {
            k.ext()
        };
        let tx = self.news.0.clone();
        self.popup = Popup::None;
        std::thread::spawn(move || {
            let name = format!("{}.{end}", export::file_safe(&title));
            let Some(p) = to.or_else(|| ask_save(&name, end)) else {
                return;
            };
            let _ = tx.send(News::Toast("Exporting".into()));
            let l: Vec<(&crate::chart::Song, Vec<usize>)> = songs
                .iter()
                .filter_map(|(id, c)| Some((&**st.songs.iter().find(|s| s.id == *id)?, c.clone())))
                .collect();
            let r = if l.len() == songs.len() {
                export::export_all(&st, &l, k, &p)
            } else {
                Err("That song is gone.".into())
            };
            let _ = tx.send(News::Toast(r.unwrap_or_else(|e| format!("Could not export. {e}"))));
        });
    }

    /// Every song in a file of its own, in a folder you pick.
    fn export_many(&mut self, songs: Vec<usize>, k: export::Kind, to: Option<PathBuf>) {
        let st = self.st();
        let all: Vec<(String, Vec<String>)> = songs
            .iter()
            .map(|&i| {
                let l = st.members(i).iter().map(|&j| st.songs[j].id.clone()).collect();
                (st.big_title(&st.songs[i]).to_string(), l)
            })
            .collect();
        let st = Store::open();
        let tx = self.news.0.clone();
        std::thread::spawn(move || {
            let Some(folder) = to.or_else(|| make::ask_folder("Where should the songs go?")) else {
                return;
            };
            let (mut done, mut bad) = (0, vec![]);
            for (n, (title, ids)) in all.iter().enumerate() {
                let _ = tx.send(News::Toast(format!("Exporting {} of {}", n + 1, all.len())));
                let l: Vec<(&crate::chart::Song, Vec<usize>)> = ids
                    .iter()
                    .filter_map(|id| st.songs.iter().find(|s| s.id == *id))
                    .map(|s| (&**s, (0..s.charts.len()).collect()))
                    .collect();
                let end = if k == export::Kind::Own && l.len() > 1 {
                    "zip"
                } else {
                    k.ext()
                };
                let name = export::file_safe(title);
                // nothing that is there already is replaced
                let to = (1..)
                    .map(|i| match i {
                        1 => folder.join(format!("{name}.{end}")),
                        _ => folder.join(format!("{name} {i}.{end}")),
                    })
                    .find(|p| !p.exists())
                    .unwrap();
                match export::export_all(&st, &l, k, &to) {
                    Ok(_) => done += 1,
                    Err(e) => bad.push(format!("{title}: {e}")),
                }
            }
            let mut said = format!("Exported {done} song{}.", if done == 1 { "" } else { "s" });
            if let Some(e) = bad.first() {
                said += &format!(" {} could not be exported. {e}", bad.len())
            }
            let _ = tx.send(News::Toast(said));
        });
    }

    fn save_backup(&mut self, to: Option<PathBuf>) {
        self.save_now();
        let st = Store::open();
        let w = self.want;
        let tx = self.news.0.clone();
        self.popup = Popup::None;
        std::thread::spawn(move || {
            let Some(p) = to.or_else(|| ask_save("Featherkey backup.zip", "zip")) else {
                return;
            };
            let t = tx.clone();
            let r = export::backup(&st, w, &p, &mut |m| {
                let _ = t.send(News::Toast(m));
            });
            let _ = tx.send(News::Toast(
                r.unwrap_or_else(|e| format!("Could not save the backup. {e}")),
            ));
        });
    }

    /// A picture dropped on the menu becomes the background of the song you are on.
    fn new_back(&mut self, f: &std::path::Path) {
        let s = &self.st().songs[self.song];
        let (id, t) = (s.id.clone(), s.title.clone());
        let r = std::fs::read(f)
            .map_err(|e| e.to_string())
            .and_then(|b| self.st().set_back(&id, &b));
        self.art_of.clear();
        self.toast = Some((
            match r {
                Ok(_) => format!("That is the picture of {t} now."),
                Err(e) => e,
            },
            Instant::now(),
        ))
    }

    /// What else you can do with a song.
    /// Asks whether you want the new version. Only a security fix has no way around it, unless it can't be had.
    fn update_box(&mut self, p: &mut Pen) {
        let Some(new) = &self.update else {
            return self.close();
        };
        let (found, state) = (new.found.clone(), new.state.clone());
        let (x, y, w, _) = self.popup_box(p, 440., 194.);
        let half = (w - 64.) / 2.;
        let title = format!("Featherkey {} is out", found.version);
        p.text(&title, x + 28., y + 42., 26., true, WHITE, Align::Left);
        let text = match &state {
            Fetch::Asking if found.must => "This one fixes a security problem.",
            Fetch::Asking => "Your songs, skins and scores stay.",
            Fetch::Loading => "Downloading. Featherkey restarts by itself.",
            Fetch::Failed(e) => e,
        };
        p.text_in(text, x + 28., y + 78., w - 56., 15.5, false, SOFT);
        if state == Fetch::Loading {
            self.popup = Popup::Update; // a click beside it doesn't stop it
            return;
        }
        let no = !found.must || state != Fetch::Asking;
        let wide = if no { half } else { w - 56. };
        if self.ui.button(p, x + 28., y + 118., wide, 48., "Update", true) {
            if let Some(new) = &mut self.update {
                new.state = Fetch::Loading
            }
            let tx = self.news.0.clone();
            std::thread::spawn(move || {
                let _ = tx.send(News::Updated(crate::update::install(&found)));
            });
            return;
        }
        let beside = self.popup != Popup::Update;
        if no && (beside || self.ui.button(p, x + 36. + half, y + 118., half, 48., "Not now", false)) {
            self.set().not_now = found.version;
            self.update = None;
            self.close()
        }
    }

    fn quit_box(&mut self, p: &mut Pen) {
        let (x, y, w, _) = self.popup_box(p, 400., 164.);
        let half = (w - 64.) / 2.;
        p.text("Exit Featherkey?", x + 28., y + 42., 26., true, WHITE, Align::Left);
        if self.ui.button(p, x + 28., y + 88., half, 48., "Exit", true) {
            self.leave = true
        }
        if self.ui.button(p, x + 36. + half, y + 88., half, 48., "Stay", false) {
            self.close()
        }
    }

    fn browse_folder(&self) {
        #[cfg(windows)]
        {
            let tx = self.news.0.clone();
            std::thread::spawn(move || {
                if let Some(p) = rfd::FileDialog::new().pick_folders() {
                    let _ = tx.send(News::Picked(p));
                }
            });
        }
    }

    // ---- one frame
    fn news(&mut self) {
        while let Ok(n) = self.news.1.try_recv() {
            match n {
                News::Audio(id, r) if id == self.load => match r {
                    Ok(p) => {
                        self.pcm = Some(Arc::new(p));
                        self.loading.clear();
                        if std::mem::take(&mut self.edit_next) && self.scene == Scene::Menu {
                            let c = self.pick();
                            self.compose(c);
                            continue;
                        }
                        if let Some(a) = self.start_next.take() {
                            if matches!(self.scene, Scene::Menu | Scene::Done) {
                                self.launch(a);
                                continue;
                            }
                        }
                        if self.scene == Scene::Menu {
                            self.music(None)
                        }
                    }
                    Err(e) => self.loading = format!("Song did not load. {e}"),
                },
                News::Audio(..) => {}
                News::Skin(id, r) => {
                    if id == self.skin_job {
                        self.fresh = Some(r)
                    }
                }
                News::Thumb(j, k, t) => self.thumbs.push((j, k, t)),
                News::Made(j, r) => self.made = Some((j, r)),
                News::Forged(r) => self.forged(r),
                News::Art(id, l) => self.new_art = Some((id, l)),
                News::Duo(run, d, l) if run == self.tries => self.new_duo = Some((d, l)),
                News::Duo(..) => {}
                News::Peek(k, l, r) => self.peeked.push((k, l, r)),
                News::Fast(j, r, p) => {
                    if self.fast_job == Some((j, r)) {
                        self.fast_job = None;
                        self.fast = Some((j, r, Arc::new(p)));
                        if let Some(a) = self.play_next.take() {
                            self.launch(a)
                        } else if let Some(t) = self.fast_from.take() {
                            let t = self.music_at().filter(|_| self.audio.playing()).unwrap_or(t);
                            self.music(Some(t))
                        }
                    }
                }
                News::Toast(m) => self.toast = Some((m, Instant::now())),
                News::View(job, made) => {
                    // one for a game or skin you already left is too late
                    if self.target.as_ref().map_or(false, |t| t.job == job) {
                        self.viewed = Some(made)
                    }
                }
                News::Put(game, home, put) => self.put_done(game, home, put),
                News::Mine(p) => {
                    if self.store.is_some() {
                        self.my_picture(&p)
                    }
                }
                News::Rated(player) => {
                    self.player = *player;
                    self.rating = false
                }
                News::Update(found) => {
                    if found.must || self.cfg().not_now != found.version {
                        self.update = Some(NewVersion {
                            found,
                            state: Fetch::Asking,
                        })
                    }
                }
                // you asked, so "Not now" from before doesn't count
                News::Checked(Ok(Some(found))) => {
                    self.checked = format!("Featherkey {} is out", found.version);
                    self.update = Some(NewVersion {
                        found,
                        state: Fetch::Asking,
                    });
                    if self.scene == Scene::Menu {
                        self.popup = Popup::Update
                    }
                }
                News::Skills(k, v) => {
                    self.skills.insert(k, Some(v));
                }
                News::Hard(k, v) => {
                    self.working.remove(&k);
                    self.hard.insert(k, v);
                    self.sort_again();
                    self.fit_later()
                }
                News::Worth(at, v) => {
                    if self.worth.0 == at {
                        self.worth.1 = v
                    }
                }
                News::Checked(Ok(None)) => self.checked = "You have the newest version".into(),
                News::Checked(Err(e)) => self.checked = e,
                News::Updated(Ok(exe)) => {
                    self.save_now();
                    if std::process::Command::new(exe).spawn().is_ok() {
                        self.leave = true
                    }
                }
                News::Updated(Err(e)) => {
                    if let Some(new) = &mut self.update {
                        new.state = Fetch::Failed(e)
                    }
                }
                News::Addon(r) => {
                    self.getting = false;
                    let said = match r {
                        Ok(_) => "Got it. Drop an FNF mod in here.".into(),
                        Err(e) => e,
                    };
                    self.toast = Some((said, Instant::now()))
                }
                News::Say(m) => self.busy = m,
                News::Picked(p) => self.take_files(p),
                News::Backup(s, r) => {
                    self.games.clear();
                    self.hard.clear();
                    self.skills.clear();
                    let was = self.song_id.take();
                    self.store = Some(*s);
                    self.busy.clear();
                    let m = match r {
                        Ok(m) | Err(m) => m,
                    };
                    let (at, n) = {
                        let st = self.st();
                        let a = st.songs.iter().position(|x| x.title == st.settings.song).unwrap_or(0);
                        (a, st.songs[a].charts.len())
                    };
                    self.song = at;
                    let v = self.cfg().volume;
                    let s = self.set();
                    s.pick = s.pick.min(n - 1);
                    self.audio.volume(v as f32 / 100.);
                    self.at.clear();
                    self.skin_for = None;
                    self.open_to(self.song);
                    self.layout();
                    self.centre();
                    if self.pcm.is_none() || self.st().opened || was != Some(self.st().songs[at].id.clone()) {
                        self.fetch()
                    } else if !self.going() {
                        self.music(None)
                    }
                    self.save();
                    self.toast = Some((m, Instant::now()));
                    self.gone.clear();
                    self.edit_next = std::mem::take(&mut self.store.as_mut().unwrap().opened)
                }
            }
        }
        if let Some(t) = self.load_at {
            if Instant::now() >= t && self.store.is_some() {
                self.load_at = None;
                self.fetch_now()
            }
        }
    }

    /// Draws everything and answers clicks.
    fn draw(&mut self, p: &mut Pen) {
        self.frame += 1;
        input::block_win(
            self.scene == Scene::Play && self.focused && self.store.as_ref().map_or(false, |s| s.settings.no_win),
        );
        self.news();
        self.audio.sync();
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32().min(0.05);
        self.last = now;
        if self.store.is_none() {
            let (w, h) = (p.width(), p.height());
            let b = self.busy.clone();
            p.text("Featherkey", w / 2., h / 2. - 26., 34., true, WHITE, Align::Center);
            p.text(&b, w / 2., h / 2. + 20., 17., false, SOFT, Align::Center);
            return;
        }
        self.script();
        if self.store.is_none() {
            return;
        }
        if !self.dropped.is_empty() {
            let l = std::mem::take(&mut self.dropped);
            self.take_files(l);
            if self.store.is_none() {
                return;
            }
        }
        self.dress(p);
        self.hang(p);
        self.made(p);
        let away = self.context_menu.is_some().then(|| {
            let u = &mut self.ui;
            let o = (u.x, u.y, u.pressed, u.released, u.rclick);
            u.x = -9999.;
            u.y = -9999.;
            u.pressed = false;
            u.released = false;
            u.rclick = false;
            u.wheel = 0.;
            o
        });
        let had = self.context_menu.is_some();
        if self.scene == Scene::Play {
            self.tick_play(Instant::now())
        }
        if self.dirty {
            self.layout()
        }
        match self.scene {
            Scene::Menu => self.menu_screen(p, dt),
            Scene::Play | Scene::Pause => self.play_screen(p),
            Scene::Done => self.done_screen(p),
            Scene::Edit => self.edit_screen(p, dt),
            Scene::Compose => self.compose_screen(p, dt),
        }
        if matches!(self.scene, Scene::Menu | Scene::Edit | Scene::Done) {
            self.notes_on_top(p)
        }
        self.peek_card(p);
        if let Some((x, y, a, b, c)) = away {
            let u = &mut self.ui;
            u.x = x;
            u.y = y;
            u.pressed = a;
            u.released = b;
            u.rclick = c
        }
        if self.context_menu.is_some() {
            if !had {
                self.ctx_new = true
            }
            self.ctx_menu(p)
        }
        if self.cfg().video.fps {
            let (d, _) = self.audio.delay();
            let m = &self.meter;
            let mut t = format!("{:.0} fps, slowest {:.1} ms, sound {:.0} ms", m.fps, m.slow, d * 1000.);
            if self.scene == Scene::Play && m.key_top > 0. {
                t += &format!(", keys read within {:.2} ms", m.key_top)
            }
            let h = p.height();
            // over everything, in the same corner on every screen
            let (wide, right) = (p.text_width(&t, 13., false), p.width() - 6.);
            p.round(right - wide - 14., h - 25., wide + 14., 20., 5., alpha(BLACK, 0.75));
            p.text(&t, right - 7., h - 15., 13., false, grey(214), Align::Right)
        }
        self.meter.tick(now);
        self.ui.next();
    }

    fn play_screen(&mut self, p: &mut Pen) {
        let (w, h) = (p.width(), p.height());
        let set = self.cfg();
        let Some(r) = &self.run else { return };
        if set.back_play > 0 {
            if let Some(b) = self.back {
                b.cover(p, 0., 0., w, h, set.back_play as f32 / 100.)
            }
        }
        let plain = self.duo.is_none() && !self.duo_coming;
        if let Some((d, _)) = &self.duo {
            let bare = self.back.is_none() || set.back_play == 0;
            d.draw_back(p, r, bare, w, h);
            // your own skin for both, if there are none of their arrows
            let k = r.lanes.len();
            let skin = self.ready.as_ref().map(|x| &*x.0);
            let kind = skin.filter(|s| s.key_count == k).map(|s| s.setup.kind);
            let mut look = set.look.clone();
            look.lane_solid = 0.;
            let wide = field::geo(&look, k, kind, w, h).lane_width * k as f32;
            look.lane *= (w * 0.46 / wide).min(1.);
            let own = |p: &mut Pen, run: &Run, mid: f32| {
                let look = Look { x: mid, ..look.clone() };
                let f = field::Frame {
                    run,
                    look: &look,
                    skin,
                    even: set.even_holds,
                    line_up: set.line_up,
                    speed: set.speed,
                    mine: set.mine,
                    hitboxes: false,
                    note_shape: self.art,
                    keys: None,
                    mini: true,
                    edit: false,
                    game: None,
                    boxes: None,
                };
                field::draw(p, &f, w, h)
            };
            d.draw_notes(p, r, look.upscroll, set.speed, (w, h), own);
            d.draw_board(p, r, look.upscroll, w, h)
        }
        if plain {
            field::draw(
                p,
                &field::Frame {
                    run: r,
                    look: &set.look,
                    skin: self.ready.as_ref().map(|x| &*x.0),
                    even: set.even_holds,
                    line_up: set.line_up,
                    speed: set.speed,
                    mine: set.mine,
                    hitboxes: set.boxes,
                    note_shape: self.art,
                    keys: set.keys.get(&r.lanes.len()).map(|x| x.as_slice()),
                    mini: false,
                    edit: false,
                    game: None,
                    boxes: None,
                },
                w,
                h,
            );
        }
        if let Some(t) = self.speed_at {
            let a = (1.2 - t.elapsed().as_secs_f32()) * 4.;
            if a > 0. {
                p.loud(
                    &format!("Scroll speed {:.0}", set.speed),
                    w / 2.,
                    40.,
                    22.,
                    alpha(WHITE, a.min(1.)),
                    Align::Center,
                )
            }
        }
        if self.empty_intro() {
            p.loud(
                "Press Space to skip",
                w * set.look.x,
                h * 0.62,
                18.,
                WHITE,
                Align::Center,
            )
        }
        if self.scene == Scene::Pause {
            p.rect(0., 0., w, h, alpha(BLACK, 0.91));
            let (x, y) = (w / 2. - 160., h / 2. - 130.);
            p.text("Paused", w / 2., y, 44., true, WHITE, Align::Center);
            let auto = r.auto;
            if self.ui.button(p, x, y + 50., 320., 52., "Keep playing", true) {
                self.resume()
            } else if self.ui.button(p, x, y + 112., 320., 48., "Restart", false) {
                self.launch(auto)
            } else if self.ui.button(p, x, y + 170., 320., 48., "Back to menu", false) {
                self.menu()
            }
        }
    }

    /// A short message, or the sign that K has the music paused.
    fn notes_on_top(&mut self, p: &mut Pen) {
        let (w, h) = (p.width(), p.height());
        if let Some((t, at)) = self.toast.clone() {
            // what the last import did
            let tw = 620f32.min(w - 60.);
            let l = p.wrap(&t, tw - 40., 16., false);
            let th = l.len() as f32 * 23. + 30.;
            let (x, y) = ((w - tw) / 2., h - th - 24.);
            let left = 5. + t.len() as f32 / 18. - at.elapsed().as_secs_f32();
            if left <= 0. || self.ui.click(x, y, tw, th) {
                self.toast = None
            } else {
                p.fade = (left * 3.).min(1.);
                p.round(x, y, tw, th, 10., MID);
                p.outline(x, y, tw, th, 10., 1., grey(120));
                for (i, s) in l.iter().enumerate() {
                    p.text(s, x + 20., y + 26. + i as f32 * 23., 16., false, WHITE, Align::Left)
                }
                p.fade = 1.
            }
        } else if self.paused_at.is_some()
            && (self.popup == Popup::None && self.scene == Scene::Menu
                || matches!(self.scene, Scene::Edit | Scene::Done))
        {
            // so silence always has a reason you can see
            let (tw, th) = (166., 34.);
            let (x, y) = if self.scene == Scene::Menu {
                (w - 336. - tw - 14., 11.)
            } else if self.scene == Scene::Edit {
                (14., h - th - 32.)
            } else {
                ((w - tw) / 2., h - th - 10.)
            };
            if self.ui.click(x, y, tw, th) {
                self.hush()
            }
            p.round(x, y, tw, th, 8., MID);
            p.outline(x, y, tw, th, 8., 1., grey(120));
            p.text(
                "Music paused (K)",
                x + tw / 2.,
                y + th / 2.,
                15.,
                false,
                WHITE,
                Align::Center,
            )
        }
    }

    /// What a run on this chart is worth. It takes a moment, so it is worked out beside the game.
    fn worth_of(&mut self, r: &Record, counts: bool) -> Option<f32> {
        if self.worth.0 != r.at {
            self.worth = (r.at, None);
            if counts {
                let (run, tx) = (r.clone(), self.news.0.clone());
                let c = &self.st().songs[self.song].charts[self.pick()];
                let (keys, notes) = (c.keys, c.notes.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(News::Worth(run.at, crate::player::worth(&run, keys, &notes)));
                });
            }
        }
        self.worth.1
    }

    /// A run in the terms of the accuracy you picked. `here` means that it is one of the chart you are on.
    fn terms(&mut self, r: &Record, here: bool) -> field::Terms {
        if !self.cfg().osu_acc {
            return field::Terms {
                names: &NAMES,
                counts: r.counts,
                limits: r.windows,
                osu: false,
            };
        }
        let (counts, od) = match (r.od, self.osu_terms) {
            (Some(od), _) => (r.osu_counts, od),
            (_, Some((at, counts, od))) if at == r.at => (counts, od),
            _ => {
                let (counts, od) = self.old_terms(r, here);
                self.osu_terms = Some((r.at, counts, od));
                (counts, od)
            }
        };
        field::Terms {
            names: &OSU_NAMES,
            counts,
            limits: osu_limits(od),
            osu: true,
        }
    }

    /// Runs from before 1.0.31 are played through again to see what osu! would have given.
    fn old_terms(&self, r: &Record, here: bool) -> ([u32; 6], f64) {
        let st = self.st();
        let song = &st.songs[self.song];
        let chart = &song.charts[st.settings.pick];
        if here && Replay::can(r) {
            let extra = if r.mods.sv || r.mods.mines {
                st.extras(song, chart)
            } else {
                Extras {
                    od: Some(st.od(song, chart)),
                    ..Default::default()
                }
            };
            let mut run = Run::new(
                song,
                chart,
                false,
                r.rate,
                r.judge,
                r.timed_releases,
                r.mods,
                r.seed,
                &extra,
            );
            Replay::finish(r.clone(), &mut run);
            return (run.osu_counts, run.od);
        }
        let mut counts = [0; 6];
        for (_, offset) in &r.hits {
            counts[offset.map_or(5, |d| osu_note(d, 8.))] += 1
        }
        (counts, 8.)
    }

    fn done_screen(&mut self, p: &mut Pen) {
        let (w, h) = (p.width(), p.height());
        p.rect(0., 0., w, h, BLACK);
        let Some((r, new, auto)) = self.result.clone() else {
            return;
        };
        let st = self.st();
        // an old run, or the one you just finished
        let old = self.scores.open.clone();
        let now = old.clone().unwrap_or_else(|| {
            let s = &st.songs[self.song];
            let c = &s.charts[st.settings.pick];
            scores::Open {
                title: s.title.clone(),
                keys: c.keys,
                name: c.name.clone(),
                playable: true,
            }
        });
        let worth = self.worth_of(&r, now.playable && !auto);
        let terms = self.terms(&r, now.playable);
        let bw = (w - 48.).min(1280.);
        let x = (w - bw) / 2.;
        // title, the run, buttons
        let tall = (h - 84. - 74. - 40.).clamp(340., 600.);
        let mut y = ((h - 84. - tall - 74.) / 2.).max(12.);
        p.text_in(&now.title, x, y + 26., bw, 44., true, WHITE);
        let mut what = format!("{}K {}, judge {}", now.keys, now.name, r.judge);
        if r.timed_releases {
            what += ", timed releases"
        }
        let m = r.mods.names();
        if !m.is_empty() {
            what += &format!(", {m}")
        }
        what += &format!(", best combo {}", r.best_combo);
        if r.drops > 0 {
            what += &format!(", {} dropped", r.drops)
        }
        if let Some(f) = r.failed {
            what += &format!(", failed at {}", clock(f / r.rate))
        }
        if auto {
            what += ", played by the computer"
        } else if new {
            what += ", new best"
        }
        if old.is_some() {
            what = format!("{}. {what}", when(r.at))
        }
        p.text_in(&what, x, y + 62., bw, 15., false, SOFT);
        y += 84.;
        let note = if self.message.is_empty() {
            average(&r)
        } else {
            self.message.clone()
        };
        sheet(p, &r, &terms, now.keys, worth, &note, 1., (x, y, bw, tall));
        y += tall + 16.;
        // an old run was played with the offset from back then
        let fix = old.is_none() && !auto && r.hits.len() >= 20 && r.mean.abs() >= 0.003;
        let menu_w = 90.;
        let fix_w = if fix { 150. } else { 0. };
        let again = now.playable && !auto && Replay::can(&r);
        let mut right = menu_w + 10.;
        if fix {
            right += fix_w + 10.
        }
        if again {
            right += 110.;
            if self.ui.button(p, x + bw - right + 10., y, 100., 50., "Replay", false) {
                self.scores.open = old;
                return self.watch(r);
            }
        }
        if !now.playable {
            p.text("This song is gone.", x, y + 25., 16., false, SOFT, Align::Left)
        } else if self.ui.button(p, x, y, bw - right, 50., "Play again", true) {
            return self.begin(auto);
        }
        if fix
            && self
                .ui
                .button(p, x + bw - menu_w - 10. - fix_w, y, fix_w, 50., "Fix my offset", false)
        {
            let s = self.set();
            s.offset = (s.offset + r.mean * 1000.).round().clamp(-200., 200.);
            let o = s.offset;
            self.save();
            if let Some(x) = &mut self.result {
                x.0.mean = 0.
            }
            self.message = format!("Offset is now {o} ms.")
        }
        if self.ui.button(p, x + bw - menu_w, y, menu_w, 50., "Menu", false) {
            self.menu()
        }
    }

    fn menu_screen(&mut self, p: &mut Pen, dt: f32) {
        let (w, h) = (p.width(), p.height());
        self.rate_player();
        if self.update.is_some() && self.popup == Popup::None {
            self.popup = Popup::Update
        }
        self.ui.off = self.popup != Popup::None;
        if self.ui.pressed && !self.ui.off {
            self.typing = false
        }
        let was = self.popup;
        let lw = (w * 0.524).round();
        let seen = (self.art_at.elapsed().as_secs_f32() * 6.).min(1.);
        let back = self.back.filter(|_| self.cfg().back_menu > 0 && self.cfg().back_wide);
        p.rect(0., 0., w, h, BLACK);
        if let Some(b) = back {
            let v = self.cfg().back_menu as f32 / 100.;
            b.cover(p, 0., 0., w, h, v);
            if seen < 1. {
                p.rect(0., 0., lw, h, alpha(BLACK, 1. - seen));
                p.rect(lw, 0., w - lw, h, alpha(BLACK, 1. - seen))
            }
        }
        self.glass = if back.is_some() { 1. - 0.3 * seen } else { 1. };
        self.wheel(p, 0., 112., lw, h - 112., dt);
        self.bar(p, lw);
        self.info(p, (lw, 56., w - lw, h - 56.), dt);
        p.rect(0., 0., w, 56., BLACK);
        p.rect(0., 55., w, 1., grey(38));
        p.text("Featherkey", 20., 28., 18., true, WHITE, Align::Left);
        let tw = p.text_width("Featherkey", 18., true);
        p.text(env!("CARGO_PKG_VERSION"), 26. + tw, 29., 15., false, SOFT, Align::Left);
        let left = 26. + tw + p.text_width(env!("CARGO_PKG_VERSION"), 15., false) + 28.;
        self.player_bar(p, left, w - 146. - left);
        if self.ui.button(p, w - 126., 6., 114., 44., "Settings", false) {
            self.popup = Popup::Settings;
            self.scroll = 0.
        }
        self.ui.off = false;
        if self.popup != was {
            self.ui.pressed = false;
            self.ui.released = false;
            self.ui.wheel = 0.;
            self.scroll = 0.;
            self.scroll_to = 0.
        }
        match self.popup {
            Popup::None => {}
            Popup::Settings => self.settings(p, dt),
            Popup::Filter => self.filters(p),
            Popup::Skins => self.skins_box(p),
            Popup::Forge => self.forge_box(p),
            Popup::Update => self.update_box(p),
            Popup::Quit => self.quit_box(p),
        }
    }

    fn bar(&mut self, p: &mut Pen, w: f32) {
        if self.glass == 1. {
            p.rect(0., 56., w, 56., BLACK)
        }
        let fw = w - 24. - 222. - 6.;
        if self.ui.click(12., 62., fw, 44.) {
            self.typing = true
        }
        p.round(12., 62., fw, 44., 6., PANEL);
        p.outline(
            12.,
            62.,
            fw,
            44.,
            6.,
            if self.typing { 2. } else { 1. },
            if self.typing { WHITE } else { LINE },
        );
        if self.query.is_empty() && !self.typing {
            // songs that came as one count as one
            let st = self.st();
            let part = |x: &&Arc<crate::chart::Song>| st.whole(&x.id) != x.id;
            let n = (st.songs.len() - st.songs.iter().filter(part).count()).max(1);
            p.text(
                &format!("Search {n} song{}", if n == 1 { "" } else { "s" }),
                27.,
                84.,
                16.,
                false,
                grey(120),
                Align::Left,
            )
        } else {
            let q = self.query.clone();
            p.clip(20., 62., fw - 16., 44.);
            let tw = p.text_width(&q, 16., false);
            let x = 27. - (tw - fw + 40.).max(0.);
            p.text(&q, x, 84., 16., false, WHITE, Align::Left);
            if self.typing && self.frame / 60 % 2 == 0 {
                p.rect(x + tw + 1., 74., 2., 20., WHITE)
            }
            p.unclip()
        }
        let x = 12. + fw + 6.;
        if self.icon(
            p,
            x,
            62.,
            51.,
            44.,
            Icon::Filter,
            self.filter != Filter::default(),
            true,
        ) {
            self.popup = Popup::Filter
        }
        let x = x + 57.;
        if self.icon(p, x, 62., 51., 44., Icon::Star, self.star_only, true) {
            self.star_only = !self.star_only;
            self.shut.clear();
            self.layout();
            self.centre()
        }
        if self.icon(p, x + 57., 62., 51., 44., Icon::Folder, false, true) {
            self.open_ctx(context::Ctx::NewFolder, x + 57., 110.)
        }
        if self.icon(p, x + 114., 62., 51., 44., Icon::Plus, false, true) {
            self.browse()
        }
    }

    fn icon(&mut self, p: &mut Pen, x: f32, y: f32, w: f32, h: f32, i: Icon, on: bool, box_: bool) -> bool {
        let o = self.ui.over(x, y, w, h);
        if box_ {
            p.round(
                x,
                y,
                w,
                h,
                6.,
                if on {
                    WHITE
                } else if o {
                    LINE
                } else {
                    MID
                },
            )
        }
        let c = if box_ {
            if on {
                BLACK
            } else {
                WHITE
            }
        } else if on || o {
            WHITE
        } else {
            grey(138)
        };
        draw_icon(p, i, x + w / 2., y + h / 2., c, on);
        self.ui.click(x, y, w, h)
    }

    fn wheel(&mut self, p: &mut Pen, x: f32, y: f32, w: f32, h: f32, dt: f32) {
        // moving: rows glide to where they belong
        let over = self.ui.over(x, y, w, h);
        if over && self.ui.wheel != 0. {
            self.goal -= self.ui.wheel;
            self.fling = 0.
        }
        if over && self.ui.pressed {
            self.grab = Some((self.ui.y, self.pos, false, self.ui.y, Instant::now()));
            self.fling = 0.
        }
        if let Some((y0, p0, moved, ly, lt)) = self.grab {
            let d = self.ui.y - y0;
            let m = moved || d.abs() > 6.;
            if m && self.ui.held {
                let t = lt.elapsed().as_secs_f32().max(0.001);
                if self.ui.y != ly {
                    self.fling = self.fling * 0.6 + (self.ui.y - ly) / t * 0.4
                }
                self.pos = p0 - d;
                self.goal = self.pos
            }
            self.grab = if self.ui.held || self.ui.released {
                Some((y0, p0, m, self.ui.y, Instant::now()))
            } else {
                if m {
                    self.goal = self.pos - self.fling * 0.25
                }
                None
            }
        }
        let dragging = self.grab.map_or(false, |g| g.2);
        let ease = 1. - (-dt * 13.).exp();
        let end = self.rows.last().map_or(0., |r| r.y + r.height);
        if !dragging {
            self.goal = self.goal.clamp(0., end.max(0.));
            self.pos += (self.goal - self.pos) * ease
        }
        let glass = self.glass;
        let soft = if glass < 1. { grey(200) } else { SOFT };
        let calm = !dragging && (self.goal - self.pos).abs() < 3.;
        let zoom = p.zoom;
        let snap = |v: f32| (v * zoom).round() / zoom;
        let pos = self.pos;
        p.clip(x, y, w, h);
        let rows = self.rows.clone();
        let mut act: Option<(What, u8)> = None;
        let pick = self.pick();
        if rows.is_empty() {
            p.text(
                if self.star_only {
                    "No starred songs yet."
                } else if self.filter != Filter::default() {
                    "No songs match these filters."
                } else {
                    "No songs match."
                },
                x + w / 2.,
                y + h / 2.,
                17.,
                false,
                SOFT,
                Align::Center,
            )
        }
        for r in rows.iter() {
            let at = self.at.entry(r.id.clone()).or_insert(r.from.unwrap_or(r.y));
            *at += (r.y - *at) * ease;
            if (r.y - *at).abs() < 0.3 {
                *at = r.y
            }
            let ry = snap(y + *at - pos + h / 2.);
            if ry < y - 90. || ry > y + h + 20. {
                continue;
            }
            let far = ((ry + r.height / 2. - y - h / 2.).abs() / (h / 2.)).min(1.);
            let deep = r.deep.min(3) as f32 * 14.;
            let on = self.ui.over(x, ry.max(y), w, r.height.min(y + h - ry)) && !dragging && self.ui.y >= y;
            let hot = on && calm;
            let click = on && self.ui.click(x, ry, w, r.height);
            if on && self.ui.rclick {
                let what = match &r.what {
                    What::Pack(n, ..) => context::Ctx::Pack(n.clone()),
                    What::Song(i) => self.ctx_for(*i),
                    What::Set(l) => self.ctx_for(*l.iter().find(|i| **i == self.song).unwrap_or(&l[0])),
                    What::Chart(i, j) => {
                        self.picked.clear();
                        context::Ctx::Chart(*i, *j)
                    }
                };
                self.open_ctx(what, self.ui.x, self.ui.y)
            }
            let level = match r.what {
                What::Song(i) if self.st().songs[i].charts.len() == 1 => self.level(i, 0),
                What::Chart(i, j) => self.level(i, j),
                _ => String::new(),
            };
            let st = self.st();
            match &r.what {
                What::Pack(name, n, open) => {
                    let rx = snap(x + deep - 82. - far * far * 14.);
                    let rr = rx + w;
                    p.round(
                        rx - 10.,
                        ry,
                        w + 10.,
                        r.height,
                        6.,
                        if hot {
                            grey(31)
                        } else if *open {
                            grey(16)
                        } else {
                            BLACK
                        },
                    );
                    p.outline(rx - 10., ry, w + 10., r.height, 6., 1., grey(74));
                    let cx = rx + 114.;
                    draw_icon(
                        p,
                        if *open { Icon::Down } else { Icon::Right },
                        cx,
                        ry + 28.,
                        soft,
                        false,
                    );
                    p.text_in(tail(name), cx + 18., ry + 28., rr - cx - 160., 18., true, WHITE);
                    p.text(&n.to_string(), rr - 14., ry + 28., 16., false, soft, Align::Right);
                    let pin = st.settings.pinned.contains(&format!("pack:{name}"));
                    let mut k = 0;
                    if hot || *open || pin {
                        if self.icon(p, rr - 92., ry + 6., 40., 44., Icon::Pin, pin, false) && click {
                            k = 2
                        }
                        if (hot || *open)
                            && self.icon(p, rr - 130., ry + 6., 40., 44., Icon::Pencil, false, false)
                            && click
                        {
                            k = 3
                        }
                    }
                    if click {
                        act = Some((r.what.clone(), k))
                    }
                }
                What::Song(_) | What::Set(_) => {
                    let l = match &r.what {
                        What::Set(l) => l.clone(),
                        What::Song(i) => vec![*i],
                        _ => vec![],
                    };
                    let s = &st.songs[l[0]];
                    let me = l.contains(&self.song);
                    let whole = st.whole(&s.id);
                    let picked = self.picked.iter().any(|x| x == whole);
                    // with one chart this is the chart too
                    let only = matches!(r.what, What::Song(_)) && s.charts.len() == 1;
                    let lit = me && only;
                    let left = if lit {
                        -16.
                    } else if me {
                        -36.
                    } else {
                        -52.
                    };
                    let rx = snap(x + left + deep - 14. - far * far * 34.);
                    let rr = rx + w;
                    let back = if lit {
                        WHITE
                    } else if picked {
                        grey(if hot { 96 } else { 84 })
                    } else if hot {
                        grey(50)
                    } else {
                        grey(38)
                    };
                    // a starred song has a second bar under it, which sticks out at the end
                    if !st.settings.starred.is_empty() && st.settings.starred.iter().any(|x| x == whole) {
                        p.round(rx - 10., ry, w + 18., r.height, 6., grey(168))
                    }
                    p.round(rx - 10., ry, w + 10., r.height, 6., back);
                    let (col, dim) = if lit { (BLACK, grey(80)) } else { (WHITE, soft) };
                    if picked {
                        // also on the one you are on, which is white already
                        p.round(
                            rr - 5.,
                            ry + 10.,
                            3.,
                            r.height - 20.,
                            1.5,
                            if lit { BLACK } else { WHITE },
                        )
                    }
                    let best = if only { st.best(s, 0, st.settings.mods) } else { 0. };
                    let room = if only { 142. } else { 56. };
                    let tw = w - 108. - room - 24.;
                    p.text_in(st.big_title(s), rx + 108., ry + 25., tw, 21., true, col);
                    let artist = if l.iter().any(|&i| st.songs[i].artist != s.artist) {
                        "Various artists"
                    } else if s.artist.is_empty() {
                        "Your song"
                    } else {
                        &s.artist
                    };
                    let under = if only {
                        format!("{}K {}, {artist}", s.charts[0].keys, s.charts[0].name)
                    } else {
                        artist.to_string()
                    };
                    p.text_in(&under, rx + 108., ry + 48., tw, 14., false, dim);
                    let len = clock(s.length / st.settings.rate);
                    if only {
                        p.text(&level, rr - 24., ry + 25., 17., true, col, Align::Right);
                        p.text(&len, rr - 24., ry + 48., 14., false, dim, Align::Right);
                        if best > 0. {
                            p.text(
                                &format!("{best:.2}%"),
                                rr - 78.,
                                ry + 25.,
                                16.,
                                false,
                                col,
                                Align::Right,
                            )
                        }
                    } else {
                        let n = if matches!(r.what, What::Set(_)) {
                            let n: usize = l.iter().map(|&i| st.songs[i].charts.len()).sum();
                            format!("{n} chart{}", if n == 1 { "" } else { "s" })
                        } else {
                            len
                        };
                        p.text(&n, rr - 14., ry + 34., 15., false, dim, Align::Right)
                    }
                    if click {
                        act = Some((r.what.clone(), 0))
                    }
                }
                What::Chart(i, j) => {
                    let s = &st.songs[*i];
                    let c = &s.charts[*j];
                    let on = *i == self.song && *j == pick;
                    let rx = snap(x + if on { -16. } else { -68. } - far * far * 34.);
                    let rr = rx + w;
                    let col = if on { BLACK } else { WHITE };
                    p.round(
                        rx - 10.,
                        ry,
                        w + 10.,
                        r.height,
                        6.,
                        if on {
                            WHITE
                        } else {
                            if hot {
                                grey(42)
                            } else {
                                grey(26)
                            }
                        },
                    );
                    p.text(
                        &format!("{}K", c.keys),
                        rx + 108.,
                        ry + 24.,
                        16.,
                        true,
                        col,
                        Align::Left,
                    );
                    // a song with a title of its own says so
                    let own = st.settings.together.contains_key(&s.id)
                        && s.original_title.is_empty()
                        && s.title != st.big_title(s);
                    let name = if own {
                        format!("{}: {}", s.title, c.name)
                    } else {
                        c.name.clone()
                    };
                    p.text_in(&name, rx + 150., ry + 24., w - 330., 16., false, col);
                    p.text(&level, rr - 24., ry + 24., 16., false, col, Align::Right);
                    let b = st.best(s, *j, st.settings.mods);
                    if b > 0. {
                        p.text(&format!("{b:.2}%"), rr - 78., ry + 24., 16., false, col, Align::Right)
                    }
                    if click {
                        act = Some((r.what.clone(), 0))
                    }
                }
            }
        }
        p.unclip();
        if dragging {
            return;
        }
        if let Some((what, 0)) = &act {
            let id = match what {
                What::Song(i) | What::Chart(i, _) => Some(*i),
                What::Set(l) => Some(l[0]),
                What::Pack(..) => None,
            }
            .map(|i| self.st().whole(&self.st().songs[i].id).to_string());
            if let Some(id) = id {
                if self.mods_down.0 || self.mods_down.1 {
                    return self.pick_more(id);
                }
                self.picked.clear();
                self.pick_from = Some(id)
            }
        }
        match act {
            Some((What::Pack(n, ..), 0)) => self.toggle(&n),
            Some((What::Pack(n, ..), 2)) => self.mark(false, format!("pack:{n}")),
            Some((What::Pack(n, ..), _)) => self.open_ctx(context::Ctx::Pack(n), self.ui.x, self.ui.y),
            Some((What::Song(i), _)) => {
                if i != self.song {
                    self.enter(i)
                } else if self.st().songs[i].charts.len() == 1 {
                    self.begin(false)
                } else {
                    self.centre()
                }
            }
            Some((What::Set(l), _)) => {
                if l.contains(&self.song) {
                    self.centre()
                } else {
                    self.enter(l[0])
                }
            }
            Some((What::Chart(i, j), _)) => {
                if i == self.song && j == pick {
                    self.begin(false)
                } else {
                    self.select(i, j)
                }
            }
            None => {}
        }
    }

    fn info(&mut self, p: &mut Pen, (x0, y0, w0, h0): (f32, f32, f32, f32), dt: f32) {
        let soft = if self.back.is_some() && self.cfg().back_menu > 0 {
            grey(214)
        } else {
            SOFT
        };
        let (x, w) = (x0 + 32., w0 - 56.);
        let set = {
            let s = self.cfg();
            Now {
                pick: s.pick,
                rate: s.rate,
                mods: s.mods,
                back_menu: s.back_menu,
                osu_acc: s.osu_acc,
            }
        };
        let s = self.st().songs[self.song].clone();
        let c = &s.charts[set.pick];
        self.facts.know(&s, set.pick);
        let keys = c.keys;
        let bottom = y0 + h0 - 24.;
        let mut y = y0 + 28.;
        p.clip(x0, y0, w0, h0);
        if self.glass < 1. {
            p.rect(x0, y0, w0, h0, alpha(BLACK, (1. - self.glass) / 0.3 * 0.55))
        } else if let Some(b) = self.back.filter(|_| set.back_menu > 0) {
            // the picture fills the box behind the title, dark on the left where the text is, and melts into the
            // black below
            let seen = (self.art_at.elapsed().as_secs_f32() * 6.).min(1.);
            let ts = (w0 * 0.055).clamp(28., 52.);
            let bh = 28. + ts + 46. + if h0 < 640. { 70. } else { 130. } + 54.;
            b.cover_at(p, x0, y0, w0, bh, set.back_menu as f32 / 100. * seen, 0.4);
            let (n, under) = (((w0 * p.zoom / 2.).round() as i32).clamp(64, 700), BLACK);
            for i in 0..n {
                let t = i as f32 / n as f32;
                let a = 0.82 * (1. - t / 0.75).max(0.).powf(1.2);
                if a > 0. {
                    p.rect(x0 + w0 * t, y0, w0 / n as f32, bh, alpha(under, a))
                }
            }
            let fh = 40.;
            for i in 0..40 {
                p.rect(x0, y0 + bh - fh + i as f32, w0, 1., alpha(under, (i + 1) as f32 / 40.))
            }
            p.rect(x0, y0 + bh - 1., w0, 3., under);
        }
        let seen = (self.art_at.elapsed().as_secs_f32() * 6.).min(1.);
        let ts = (w0 * 0.055).clamp(28., 52.);
        p.text_in(self.st().big_title(&s), x, y + ts * 0.5, w, ts, true, WHITE);
        y += ts + 8.;
        let len = self.pcm.as_ref().map_or(s.length, |a| a.seconds());
        p.text_in(
            &format!(
                "{}{}{} BPM, {}",
                // which of the songs that came as one
                if self.st().settings.together.contains_key(&s.id) {
                    format!("{}, ", s.title)
                } else {
                    String::new()
                },
                if s.artist.is_empty() {
                    String::new()
                } else {
                    format!("{}, ", s.artist)
                },
                (s.main_bpm(c) * set.rate * 10.).round() / 10.,
                clock(len / set.rate)
            ),
            x,
            y + 8.,
            w,
            16.,
            false,
            soft,
        );
        y += 38.;
        let (kind, n) = self.big_level(self.song, set.pick);
        p.text(&n, x, y + 28., 58., true, WHITE, Align::Left);
        let nw = p.text_width(&n, 58., true);
        if let Some(c) = self.card.filter(|_| set.back_menu > 0) {
            let room = w - (nw + 150.) - 12.;
            let cw = room.min(300.).min(104. * c.width / c.height);
            let ch = cw * c.height / c.width;
            if cw > 90. {
                let (cx, cy) = (x + w - cw, y);
                p.fade = seen;
                p.rect(cx - 1., cy - 1., cw + 2., ch + 2., grey(90));
                p.rect(cx, cy, cw, ch, BLACK);
                c.cover(p, cx, cy, cw, ch, 1.);
                p.fade = 1.
            }
        }
        p.text(kind, x + nw + 10., y + 42., 16., false, WHITE, Align::Left);
        let tight = h0 < 640.;
        let (sx, sy) = if tight {
            (x + nw + 160., y + 12.)
        } else {
            y += 72.;
            (x, y + 8.)
        };
        let mut q = sx;
        for (t, v) in [
            ("Notes", c.notes.len().to_string()),
            ("Holds", self.facts.holds.to_string()),
            ("Chords", self.facts.chords.to_string()),
            ("NPS", format!("{:.1}", c.nps() * set.rate)),
        ] {
            p.text(t, q, sy, 14., false, soft, Align::Left);
            p.text(&v, q, sy + 24., 21., false, WHITE, Align::Left);
            q += p.text_width(&v, 21., false).max(p.text_width(t, 14., false)) + 20.
        }
        y += if tight { 70. } else { 58. };
        if self.ui.button(p, x, y, 48., 44., "-", false) {
            self.rate(-0.05)
        }
        p.text(
            &format!("{:.2}x", set.rate),
            x + 92.,
            y + 22.,
            22.,
            true,
            WHITE,
            Align::Center,
        );
        if self.ui.button(p, x + 136., y, 48., 44., "+", false) {
            self.rate(0.05)
        }
        let mut q = x + 194.;
        if set.rate != 1. {
            let (hit, bw) = self.ui.chip(p, q, y, 44., "Normal speed", false);
            if hit {
                self.rate(1. - set.rate)
            }
            q += bw + 10.
        }
        let m = set.mods.names();
        if !m.is_empty() {
            let bw = p.text_width(&m, 16., true) + 32.;
            if q + bw < x + w && self.ui.button(p, q, y, bw, 44., &m, true) {
                self.open_mods()
            }
        }
        y += 64.;
        let ready = self.pcm.is_some();
        let name = if self.play_next.is_some() {
            "Getting ready".to_string()
        } else if ready {
            "Play".to_string()
        } else {
            self.loading.clone()
        };
        if self.ui.button(p, x, y, w - 114., 54., &name, ready) && ready {
            self.begin(false)
        }
        if self.ui.button(p, x + w - 104., y, 104., 54., "Autoplay", false) && ready {
            self.begin(true)
        }
        y += 64.;
        let (hit, bw) = self.ui.chip(p, x, y, 44., "Edit chart", false);
        if hit && ready {
            let c = set.pick;
            self.compose(c);
            p.unclip();
            return;
        }
        let (hit, ew) = self.ui.chip(p, x + bw + 8., y, 44., "More", false);
        if hit {
            self.open_ctx(context::Ctx::More(self.song, set.pick), x + bw + 8., y + 48.)
        }
        let bw = bw + ew + 8.;
        let b = self.st().best(&s, set.pick, set.mods);
        let line = if !self.message.is_empty() {
            self.message.clone()
        } else if b > 0. {
            format!("Best {b:.2}% {}", mark(b, set.osu_acc))
        } else if set.mods != Mods::default() {
            "Have not played with these mods yet".into()
        } else {
            "Not played yet".into()
        };
        p.text_in(&line, x + bw + 16., y + 22., w - bw - 16., 16., false, soft);
        y += 62.;
        // the timeline: how busy the chart is, with the minutes on top. Click to jump there.
        let th = if h0 < 560. { 52. } else { 92. };
        let ty = bottom - th;
        let bars = (w / 2.).floor().max(1.) as usize;
        let a = self.facts.busy(len, bars, set.rate);
        p.rect(x, ty, w, th, BLACK);
        let bw = w / bars as f32;
        let top = a.iter().copied().max().unwrap_or(0);
        let full = (top as f32 * 1.15).max(16.);
        let on = (!c.notes.is_empty() && (self.scrub.is_some() || self.ui.over(x, ty - 28., w, th + 28.)))
            .then(|| (((self.ui.x - x) / bw).max(0.) as usize).min(bars - 1));
        let mut i = 0;
        while i < bars {
            let mut e = i + 1;
            while e < bars && a[e] == a[i] {
                e += 1
            }
            if a[i] > 0 {
                let bh = a[i] as f32 / full * th;
                p.rect(
                    x + i as f32 * bw,
                    bottom - bh,
                    (e - i) as f32 * bw + if e < bars { 0.5 } else { 0. },
                    bh,
                    SOFT,
                )
            }
            i = e
        }
        if let Some(i) = on {
            let bh = a[i] as f32 / full * th;
            p.rect(x + i as f32 * bw, ty, 2., th, grey(80));
            p.rect(x + i as f32 * bw, bottom - bh, 2., bh, WHITE)
        }
        let total = len / set.rate;
        let step = [30., 60., 120., 300., 600.]
            .into_iter()
            .find(|s| total / s <= (w as f64 / 74.))
            .unwrap_or(1200.);
        let mut t = 0.;
        while t == 0. || (total - t) / total * w as f64 > 52. {
            let xx = x + (t / total) as f32 * w;
            p.rect(xx, ty - 5., 1., 5., grey(110));
            p.text(
                &clock(t),
                xx + if t == 0. { 0. } else { 0. },
                ty - 14.,
                12.5,
                false,
                soft,
                if t == 0. { Align::Left } else { Align::Center },
            );
            t += step
        }
        p.text(&clock(total), x + w, ty - 14., 12.5, false, soft, Align::Right);
        // left click jumps to a spot, hold the right button and drag to move through the song
        let (ux, hold) = (self.ui.x, self.ui.rheld);
        let spot = |ux: f32| (((ux - x) / w).clamp(0., 1.) as f64 * len).min(len - 1.).max(0.);
        if self.ui.over(x - 12., ty - 28., w + 24., th + 44.) {
            self.ui.hand = true;
            if self.ui.rclick && self.pcm.is_some() {
                self.scrub = Some((-1., Instant::now()))
            } else if self.ui.pressed && self.pcm.is_some() {
                let t = spot(ux);
                self.scrub = Some((t, Instant::now()));
                self.music(Some(t));
                self.scrub = None
            }
        }
        if let Some((was, when)) = self.scrub {
            let t = spot(ux);
            if !hold {
                if (t - was).abs() > 0.01 {
                    self.music(Some(t))
                }
                self.scrub = None
            } else if (t - was).abs() > 0.01 && (was < 0. || when.elapsed() > Duration::from_millis(70)) {
                self.music(Some(t));
                self.scrub = Some((t, Instant::now()))
            }
        }
        let line = if self.scrub.is_some() {
            Some(spot(ux))
        } else {
            self.music_at()
        };
        if let Some(t) = line {
            let q = (t / len.max(1.)).clamp(0., 1.) as f32;
            p.rect(x + q * w - 1., ty, 2., th, WHITE);
            if self.scrub.is_none() && self.pcm.as_ref().map_or(false, |a| t > a.seconds() + 0.2) {
                self.music(None)
            }
        }
        // the space in between: your runs, with the preview on top when Space is pressed
        let (dy, dh) = (y, ty - 34. - y);
        if dh > 120. {
            if !self.preview {
                // what a 4K chart is hard at goes under the run, when there is room for both
                let big = dh >= 50. + SHEET + 70.;
                let four = keys == 4 && (big || dh >= 160. && self.scores.tab != scores::Tab::All);
                let rh = match (four, big) {
                    (true, true) => (dh - 70.).min(610.),
                    (true, false) => 50. + 74.,
                    _ => dh,
                };
                self.runs(p, x, dy, w, rh, dt);
                if four && self.scene == Scene::Menu {
                    let gap = if big { 10. } else { 6. };
                    let skills = self.chart_skills(self.song, set.pick).unwrap_or_default();
                    skill_row(p, &skills, self.glass, (x, dy + rh + gap, w, (dh - rh - gap).min(84.)))
                }
            }
            if self.preview {
                self.draw_preview(p, x, dy, w, dh)
            }
        }
        // the notes per second of the column you point at
        if let Some(i) = on {
            let t = format!("{} note{} per second", a[i], if a[i] == 1 { "" } else { "s" });
            let when = clock((i as f64 + 0.5) / bars as f64 * len / set.rate);
            let (tw, cw) = (p.text_width(&t, 15., true), p.text_width(&when, 14., false));
            let bw2 = tw + cw + 34.;
            let bx = (x + (i as f32 + 0.5) * bw - bw2 / 2.).clamp(x, (x + w - bw2).max(x));
            let by = ty - 42.;
            p.round(bx, by, bw2, 32., 6., MID);
            p.outline(bx, by, bw2, 32., 6., 1., grey(120));
            p.text(&t, bx + 12., by + 16., 15., true, WHITE, Align::Left);
            p.text(&when, bx + bw2 - 12., by + 16., 14., false, soft, Align::Right)
        }
        p.unclip();
    }

    fn draw_preview(&mut self, p: &mut Pen, x: f32, y: f32, w: f32, h: f32) {
        let set = self.cfg().clone();
        let now = self.music_at().unwrap_or(0.) - set.offset / 1000.;
        let fresh = self.mini.as_ref().map_or(true, |m| {
            m.1 != self.song
                || m.2 != set.pick
                || m.3 != set.rate
                || m.4 != set.mods
                || now < m.0.now - 0.1
                || now > m.0.now + 1.
        });
        if fresh {
            let s = &self.st().songs[self.song];
            let extra = if set.mods.sv || set.mods.mines {
                self.st().extras(s, &s.charts[set.pick])
            } else {
                Extras::default()
            };
            let mut r = Run::new(
                s,
                &s.charts[set.pick],
                true,
                set.rate,
                4,
                false,
                set.mods,
                self.seed,
                &extra,
            );
            r.skip_to(now);
            self.mini = Some((r, self.song, set.pick, set.rate, set.mods))
        }
        let m = &mut self.mini.as_mut().unwrap().0;
        m.update(now);
        let sh = p.height();
        let z = h / sh;
        let k = m.lanes.len() as f32;
        let look = Look {
            x: 0.5,
            ..set.look.clone()
        };
        let skin = self.ready.as_ref().map(|x| &*x.0);
        let vw = if look.skinned {
            (look.lane * sh / 480. * (k + 0.8)).min(w / z)
        } else {
            (look.lane * (k + 0.4)).min(w / z)
        };
        let px = x + (w - vw * z) / 2.;
        p.clip(px, y, vw * z, h);
        p.place(px, y, z);
        field::draw(
            p,
            &field::Frame {
                run: m,
                look: &look,
                skin,
                even: set.even_holds,
                line_up: set.line_up,
                speed: set.speed,
                mine: set.mine,
                hitboxes: false,
                note_shape: self.art,
                keys: None,
                mini: true,
                edit: false,
                game: None,
                boxes: None,
            },
            vw,
            sh,
        );
        p.unplace();
        p.unclip()
    }

    /// The panel on the right, over half the window. It slides in.
    fn side_box(&mut self, p: &mut Pen, least: f32) -> (f32, f32, f32, f32) {
        let (sw, h) = (p.width(), p.height());
        let w = (sw - (sw * 0.524).round()).max(least).max(600.).min(sw);
        if self.side.0.is_none() || self.frame > self.side.1 + 1 {
            self.side.0 = Some(Instant::now())
        }
        self.side.1 = self.frame;
        let t = self.side.0.map_or(1., |t| t.elapsed().as_secs_f32() / 0.16).min(1.);
        let x = (sw - w * (1. - (1. - t).powi(3))).round();
        p.rect(x, 0., w, h, PANEL);
        p.rect(x, 0., 1., h, grey(60));
        if self.ui.pressed && !self.ui.over(x, 0., w, h) {
            self.skin_typing = false
        }
        if self.ui.released && !self.ui.over(x, 0., w, h) && self.ui.drag.is_none() && self.ui.click(0., 0., x, h) {
            self.log = None;
            self.popup = Popup::Settings;
            self.close()
        }
        // the frame rate goes in the last few lines of the screen
        (x, 0., w, if self.cfg().video.fps { h - 18. } else { h })
    }

    fn popup_box(&mut self, p: &mut Pen, w: f32, h: f32) -> (f32, f32, f32, f32) {
        let (sw, sh) = (p.width(), p.height());
        p.rect(0., 0., sw, sh, alpha(BLACK, 0.78));
        let (w, h) = (w.min(sw - 24.), h.min(sh - 32.));
        let (x, y) = (((sw - w) / 2.).round(), ((sh - h) / 2.).round());
        p.round(x, y, w, h, 12., PANEL);
        if self.ui.released && !self.ui.over(x, y, w, h) && self.ui.drag.is_none() && self.ui.click(0., 0., sw, sh) {
            self.close()
        }
        (x, y, w, h)
    }

    /// Which songs to show, right under the search. The list behind it changes while you pick.
    fn filters(&mut self, p: &mut Pen) {
        let lw = (p.width() * 0.524).round();
        let (x, y, w, h) = (12., 112., lw - 24., 254.);
        p.blur_rect(x - 12., y - 4., w + 24., h + 24., 18., alpha(BLACK, 0.8));
        p.round(x, y, w, h, 8., PANEL);
        p.outline(x, y, w, h, 8., 1.5, grey(90));
        if self.ui.released && !self.ui.over(x, y, w, h) && self.ui.click(0., 0., p.width(), p.height()) {
            return self.close();
        }
        let mut f = self.filter;
        let (ix, iw) = (x + 100., w - 116.);
        let row = |p: &mut Pen, n: usize, t: &str| -> f32 {
            let ry = y + 16. + n as f32 * 52.;
            p.text(t, x + 18., ry + 20., 16., false, SOFT, Align::Left);
            ry
        };
        let ry = row(p, 0, "Show");
        if let Some(n) = self
            .ui
            .pick(p, ix, ry, iw, &["All", "Played", "Never played"], f.played as usize)
        {
            f.played = n as u8
        }
        let ry = row(p, 1, "From");
        let l = [(1, "osu!"), (2, "Etterna"), (3, "Quaver"), (0, "Yours")];
        let bw = (iw - 18.) / 4.;
        for (i, (b, t)) in l.iter().enumerate() {
            if self
                .ui
                .button(p, ix + i as f32 * (bw + 6.), ry, bw, 40., t, f.games >> b & 1 == 1)
            {
                f.games ^= 1 << b
            }
        }
        let mut keys: Vec<usize> = self
            .st()
            .songs
            .iter()
            .flat_map(|s| s.charts.iter().map(|c| c.keys))
            .collect();
        keys.sort();
        keys.dedup();
        let ry = row(p, 2, "Keys");
        let bw = ((iw + 6.) / keys.len().max(4) as f32 - 6.).max(30.);
        for (i, k) in keys.iter().enumerate() {
            if self.ui.button(
                p,
                ix + i as f32 * (bw + 6.),
                ry,
                bw,
                40.,
                &format!("{k}K"),
                f.keys >> k & 1 == 1,
            ) {
                f.keys ^= 1 << k
            }
        }
        let ry = y + h - 60.;
        let n = self.shown.len();
        p.text(
            &format!("{n} song{}", if n == 1 { "" } else { "s" }),
            x + 18.,
            ry + 22.,
            16.,
            true,
            WHITE,
            Align::Left,
        );
        if self.ui.button(p, x + w - 116., ry, 100., 44., "Done", true) {
            self.close()
        }
        if f != Filter::default() && self.ui.button(p, x + w - 242., ry, 120., 44., "Show all", false) {
            f = Filter::default()
        }
        if f != self.filter {
            self.filter = f;
            self.shut.clear();
            self.layout();
            self.centre()
        }
    }

    /// The same number for the list. New ones are worked out beside the game, a few at a time, and are empty until then.
    fn level(&mut self, i: usize, c: usize) -> String {
        let k = self.hard_key(i, c);
        if self.hard.contains_key(&k) {
            return self.hard(i, c).1;
        }
        if self.working.len() < 2 && !self.working.contains(&k) {
            self.work_out(i, c, k)
        }
        String::new()
    }

    /// Works out how hard a chart is beside the game.
    fn work_out(&mut self, i: usize, c: usize, k: String) {
        let st = self.st();
        let (song, rate, tx) = (st.songs[i].clone(), st.settings.rate, self.news.0.clone());
        let ett = st.settings.etterna && song.charts[c].keys == 4;
        self.working.insert(k.clone());
        std::thread::spawn(move || {
            let l = &song.charts[c];
            let v = if ett {
                msd::msd(&l.notes, rate)[0] as f64
            } else {
                rating::stars(&l.notes, l.keys, rate)
            };
            let _ = tx.send(News::Hard(k, v));
        });
    }

    /// The difficulty number of a chart: osu! stars, or Etterna's scale for 4K.
    fn hard(&mut self, i: usize, c: usize) -> (&'static str, String) {
        let st = self.st();
        let (s, rate) = (&st.songs[i], st.settings.rate);
        let l = &s.charts[c];
        let ett = st.settings.etterna && l.keys == 4;
        let k = self.hard_key(i, c);
        let v = match self.hard.get(&k) {
            Some(v) => *v,
            None => {
                let v = if ett {
                    msd::msd(&l.notes, rate)[0] as f64
                } else {
                    rating::stars(&l.notes, l.keys, rate)
                };
                self.hard.insert(k, v);
                v
            }
        };
        if ett {
            ("Etterna", format!("{v:.1}"))
        } else {
            ("stars", format!("{v:.2}"))
        }
    }

    /// The big number of the chart you are on. The menu doesn't wait for it; the one before stays while only the speed
    /// changed.
    fn big_level(&mut self, i: usize, c: usize) -> (&'static str, String) {
        let k = self.hard_key(i, c);
        if self.hard.contains_key(&k) {
            self.big = Some(((i, c), self.hard(i, c)));
        } else if !self.working.contains(&k) {
            self.work_out(i, c, k)
        }
        match &self.big {
            Some((at, shown)) if *at == (i, c) => shown.clone(),
            _ => ("", String::new()),
        }
    }

    /// What a 4K chart is hard at, in Etterna's numbers. Worked out beside the game the first time.
    fn chart_skills(&mut self, i: usize, c: usize) -> Option<[f32; 8]> {
        let st = self.st();
        let (chart, rate) = (&st.songs[i].charts[c], st.settings.rate);
        if chart.keys != 4 {
            return None;
        }
        let k = self.hard_key(i, c);
        if let Some(known) = self.skills.get(&k) {
            return *known;
        }
        let (song, tx) = (st.songs[i].clone(), self.news.0.clone());
        self.skills.insert(k.clone(), None);
        std::thread::spawn(move || {
            let _ = tx.send(News::Skills(k, msd::msd(&song.charts[c].notes, rate)));
        });
        None
    }

    fn mod_rows(&mut self, p: &mut Pen, x: f32, y: f32, w: f32) -> f32 {
        let two = w >= 620.;
        let cw = if two { (w - 36.) / 2. } else { w };
        let across = if two { 2 } else { 1 };
        let m = self.cfg().mods;
        for (i, (k, n, hint)) in MODS.iter().enumerate() {
            if self.ui.toggle(
                p,
                x + (i % across) as f32 * (cw + 36.),
                y + (i / across) as f32 * 54.,
                cw,
                n,
                hint,
                m.get(k),
            ) {
                self.set().mods.set(k, !m.get(k));
                self.mini = None;
                self.save()
            }
        }
        let rows = MODS.len().div_ceil(across) as f32 * 54. + 2.;
        let t = if m.cover > 0 {
            format!("{}%", m.cover)
        } else {
            "off".into()
        };
        if let Some(v) = self
            .ui
            .slider(p, 90, x, y + rows, cw, "Lane cover", &t, m.cover as f64, (0., 80., 5.))
        {
            self.set().mods.cover = v as u8;
            self.mini = None
        }
        rows + 58.
    }

    /// A page of text on top of the settings.
    fn log_page(&mut self, p: &mut Pen) {
        let Some((t, l)) = self.log.clone() else { return };
        let (x, y, w, h) = self.side_box(p, 0.);
        p.text(&t, x + 28., y + 38., 28., true, WHITE, Align::Left);
        if self.ui.button(p, x + w - 108., y + 16., 80., 44., "Back", false) {
            self.log = None;
            self.scroll_to = 0.;
            self.scroll = 0.;
            return;
        }
        let done = self.copied.map_or(false, |t| t.elapsed() < Duration::from_secs(2));
        let word = if done { "Copied" } else { "Copy" };
        if self.ui.button(p, x + w - 206., y + 16., 90., 44., word, false) {
            self.copy_log()
        }
        let (top, view) = (y + 74., h - 90.);
        self.scroll_to = (self.scroll_to - self.ui.wheel).clamp(0., (self.scroll_end - view).max(0.));
        self.scroll += (self.scroll_to - self.scroll) * 0.2;
        p.clip(x, top, w, view);
        let start = top - (self.scroll * p.zoom).round() / p.zoom;
        let mut yy = start;
        for s in &l {
            let (big, s) = match s.strip_prefix("## ") {
                Some(s) => (true, s),
                None => (false, s.as_str()),
            };
            if s.is_empty() {
                yy += 8.;
                continue;
            }
            if big {
                yy += 8.
            }
            for q in p.wrap(s, w - 56., if big { 19. } else { 15. }, big) {
                if yy > top - 30. && yy < top + view + 30. {
                    p.text(
                        &q,
                        x + 28.,
                        yy + 12.,
                        if big { 19. } else { 15. },
                        big,
                        if big { WHITE } else { SOFT },
                        Align::Left,
                    )
                }
                yy += if big { 28. } else { 22. }
            }
        }
        p.unclip();
        self.scroll_end = yy - start + 20.
    }

    fn settings(&mut self, p: &mut Pen, dt: f32) {
        if self.log.is_some() {
            return self.log_page(p);
        }
        let (x, y, w, h) = self.side_box(p, 0.);
        p.text("Settings", x + 28., y + 38., 28., true, WHITE, Align::Left);
        if self.ui.button(p, x + w - 28. - 80., y + 16., 80., 44., "Close", false) {
            return self.close();
        }
        let tab = if self.section < TABS.len() { self.section } else { 0 };
        let side = if w >= 800. { 172. } else { 156. };
        let step = ((h - 90.) / TABS.len() as f32).min(46.);
        for (i, t) in TABS.iter().enumerate() {
            let ty = y + 78. + i as f32 * step;
            if self.ui.button(p, x + 20., ty, side, step - 6., t, tab == i) && tab != i {
                self.section = i;
                self.scroll = 0.;
                self.scroll_to = 0.;
                self.wait_key = None;
                self.save()
            }
        }
        p.rect(x + side + 38., y + 78., 1., h - 102., LINE);
        let (top, view) = (y + 74., h - 90.);
        if self.ui.over(x, top, w, view) && !self.list_over {
            self.scroll_to -= self.ui.wheel
        }
        self.list_over = false;
        let end = (self.scroll_end - view).max(0.);
        self.scroll_to = self.scroll_to.clamp(0., end);
        self.scroll += (self.scroll_to - self.scroll) * (1. - (-dt * 18.).exp());
        if (self.scroll_to - self.scroll).abs() < 0.4 {
            self.scroll = self.scroll_to
        }
        self.scroll = self.scroll.clamp(0., end);
        p.clip(x, top, w, view);
        let was = (self.ui.x, self.ui.y);
        if self.ui.y < top || self.ui.y > top + view {
            self.ui.y = -9999.
        }
        let (ix, iw) = (x + side + 58., w - side - 86.);
        // two columns when there is room, one under the other when there isn't
        let two = iw >= 620.;
        let cw = if two { (iw - 36.) / 2. } else { iw };
        let x2 = if two { ix + cw + 36. } else { ix };
        let dn = |h: f32| if two { 0. } else { h };
        let sub = dn(18.);
        let mut yy = top + 6. - (self.scroll * p.zoom).round() / p.zoom;
        let start = yy;
        for i in 0..TABS.len() {
            if tab == i {
                let s = self.cfg().clone();
                let v = s.video.clone();
                match i {
                    0 => {
                        if let Some(n) = self.ui.slider(
                            p,
                            1,
                            ix,
                            yy,
                            cw,
                            "Scroll speed",
                            &format!("{:.0}", s.speed),
                            s.speed,
                            (10., 45., 1.),
                        ) {
                            self.set().speed = n
                        }
                        if let Some(n) = self.ui.slider(
                            p,
                            2,
                            x2,
                            yy + dn(62.),
                            cw,
                            "Song rate",
                            &format!("{:.2}x", s.rate),
                            s.rate,
                            (0.5, 2., 0.05),
                        ) {
                            let d = n - s.rate;
                            self.rate(d)
                        }
                        yy += 62. + dn(62.);
                        let t = format!(
                            "{}{}",
                            s.judge,
                            if s.judge == 4 {
                                " standard"
                            } else if s.judge < 4 {
                                " easier"
                            } else {
                                " stricter"
                            }
                        );
                        if let Some(n) = self
                            .ui
                            .slider(p, 3, ix, yy, cw, "Judge", &t, s.judge as f64, (1., 9., 1.))
                        {
                            self.set().judge = n as usize
                        }
                        if self.ui.toggle(
                            p,
                            x2,
                            yy + dn(62.),
                            cw,
                            "Timed hold releases",
                            "Release hold judgments like osu!",
                            s.timed_releases,
                        ) {
                            self.set().timed_releases = !s.timed_releases
                        }
                        yy += 70. + dn(62.);
                        p.text("Difficulty number", ix, yy, 16., false, WHITE, Align::Left);
                        p.text(
                            "Etterna score is 4K only, others use osu! stars",
                            if two { ix + iw } else { ix },
                            yy + sub,
                            14.,
                            false,
                            SOFT,
                            if two { Align::Right } else { Align::Left },
                        );
                        if let Some(n) = self.ui.pick(
                            p,
                            ix,
                            yy + 18. + sub,
                            iw,
                            &["osu! stars", "Etterna"],
                            s.etterna as usize,
                        ) {
                            self.set().etterna = n == 1;
                            self.save()
                        }
                        yy += 80. + sub;
                        p.text("Accuracy", ix, yy, 16., false, WHITE, Align::Left);
                        p.text(
                            if s.osu_acc {
                                "Uses the chart's OD, or 8 if it has none"
                            } else {
                                "Wife3, the same as Etterna"
                            },
                            if two { ix + iw } else { ix },
                            yy + sub,
                            14.,
                            false,
                            SOFT,
                            if two { Align::Right } else { Align::Left },
                        );
                        if let Some(n) =
                            self.ui
                                .pick(p, ix, yy + 18. + sub, iw, &["osu!", "Etterna"], !s.osu_acc as usize)
                        {
                            self.set().osu_acc = n == 0;
                            self.save()
                        }
                        yy += 76. + sub
                    }
                    1 => {
                        if self.ui.button(p, ix, yy, iw, 46., "Open the editor", true) {
                            p.unclip();
                            self.ui.x = was.0;
                            self.ui.y = was.1;
                            return self.customize();
                        }
                        yy += 62.;
                        p.text("Skin", ix, yy + 8., 16., false, WHITE, Align::Left);
                        p.text(
                            if self.skin_wait {
                                "Loading"
                            } else {
                                "Saved per skin and key count"
                            },
                            ix + iw,
                            yy + 8.,
                            14.,
                            false,
                            SOFT,
                            Align::Right,
                        );
                        yy += 26.;
                        let n = self.st().skins.len() + 1;
                        let lh = 48. + (n.div_ceil(2) as f32 * 44. - 6.).min(302.);
                        if let Some(id) = self.skin_list(p, ix, yy, iw - 8., lh, 2, &s.skin, false, (x, x + w)) {
                            if id != s.skin {
                                self.set().skin = id;
                                self.mini = None;
                                self.save()
                            }
                        }
                        yy += lh + 10.;
                        if self.ui.button(p, ix, yy, cw, 42., "Create your own skin", false) {
                            p.unclip();
                            self.ui.x = was.0;
                            self.ui.y = was.1;
                            return self.open_forge();
                        }
                        if self
                            .ui
                            .button(p, x2, yy + dn(50.), cw, 42., "Export or delete skins", false)
                        {
                            p.unclip();
                            self.ui.x = was.0;
                            self.ui.y = was.1;
                            return self.open_skins(None);
                        }
                        yy += 58. + dn(50.);
                        let u = s.look.clone();
                        if let Some(n) = self.ui.slider(
                            p,
                            4,
                            ix,
                            yy,
                            cw,
                            "Lane width",
                            &format!("{:.0}", u.lane),
                            u.lane as f64,
                            (20., 160., 1.),
                        ) {
                            self.set().look.lane = n as f32
                        }
                        let size = if u.skinned { u.group("notes").size } else { u.note };
                        if let Some(n) = self.ui.slider(
                            p,
                            5,
                            x2,
                            yy + dn(62.),
                            cw,
                            "Note size",
                            &format!("{size:.0}%"),
                            size as f64,
                            if u.skinned { (20., 250., 1.) } else { (40., 100., 1.) },
                        ) {
                            let l = &mut self.set().look;
                            if u.skinned {
                                l.resize("notes", n as f32)
                            } else {
                                l.note = n as f32
                            }
                        }
                        yy += 62. + dn(62.);
                        if let Some(n) = self.ui.slider(
                            p,
                            6,
                            ix,
                            yy,
                            cw,
                            "Hit line height",
                            &format!("{:.0}%", u.line),
                            u.line as f64,
                            (0., 60., 1.),
                        ) {
                            self.set().look.line = n as f32
                        }
                        if self.ui.toggle(
                            p,
                            x2,
                            yy + dn(62.),
                            cw,
                            "Scroll up",
                            "Notes come from the bottom",
                            u.upscroll,
                        ) {
                            edit::flip(&mut self.set().look);
                            self.save()
                        }
                        yy += 62. + dn(62.);
                        if let Some(n) = self.ui.slider(
                            p,
                            7,
                            ix,
                            yy,
                            cw,
                            "Background dim, menu",
                            &if s.back_menu > 0 {
                                format!("{}%", 100 - s.back_menu)
                            } else {
                                "100%, hidden".into()
                            },
                            100. - s.back_menu as f64,
                            (0., 100., 5.),
                        ) {
                            self.set().back_menu = 100 - n as u32
                        }
                        if let Some(n) = self.ui.slider(
                            p,
                            8,
                            x2,
                            yy + dn(62.),
                            cw,
                            "Background dim, playing",
                            &if s.back_play > 0 {
                                format!("{}%", 100 - s.back_play)
                            } else {
                                "100%, hidden".into()
                            },
                            100. - s.back_play as f64,
                            (0., 100., 5.),
                        ) {
                            self.set().back_play = 100 - n as u32
                        }
                        yy += 62. + dn(62.);
                        if self.ui.toggle(
                            p,
                            ix,
                            yy,
                            cw,
                            "Picture across the whole menu",
                            "Disabling it keeps it behind the title",
                            s.back_wide,
                        ) {
                            self.set().back_wide = !s.back_wide;
                            self.save()
                        }
                        // only there for those who have the add-on, or songs from when they did
                        if !s.singers && !crate::addon::is_there() {
                            let t = if self.getting {
                                "Getting it"
                            } else {
                                "Get the FNF add-on"
                            };
                            if self.ui.button(p, x2, yy + 2. + dn(60.), cw, 42., t, false) && !self.getting {
                                self.getting = true;
                                let tx = self.news.0.clone();
                                std::thread::spawn(move || {
                                    let _ = tx.send(News::Addon(crate::update::get_addon()));
                                });
                            }
                        } else if self.ui.toggle(
                            p,
                            x2,
                            yy + dn(60.),
                            cw,
                            "FNF look",
                            "Songs from FNF mods look like they do there",
                            s.singers,
                        ) {
                            self.set().singers = !s.singers;
                            self.save()
                        }
                        yy += 60. + dn(60.);
                        if crate::addon::is_there() {
                            if self.ui.button(p, ix, yy + 2., cw, 42., "Remove the FNF add-on", false) {
                                let said = match crate::addon::remove() {
                                    Ok(_) => {
                                        self.set().singers = false;
                                        self.save();
                                        "Removed. Your FNF songs are still here.".into()
                                    }
                                    Err(e) => format!("Could not remove it: {e}"),
                                };
                                self.toast = Some((said, Instant::now()))
                            }
                            yy += 60.
                        }
                        if u.skinned {
                            if self.ui.toggle(
                                p,
                                ix,
                                yy,
                                cw,
                                "Makes every skin's LNs the same length",
                                "Off puts the LNs where the original file put them",
                                s.even_holds,
                            ) {
                                self.set().even_holds = !s.even_holds;
                                self.save()
                            }
                            if self
                                .ui
                                .button(p, x2, yy + 2. + dn(54.), cw, 42., "Skin's original file config", false)
                            {
                                if let Some((id, k)) = self.skin_for.clone() {
                                    if let Some(b) = self.st().skins.iter().find(|s| s.id == id).map(|s| s.look(k)) {
                                        let slots = self.cfg().look.slots.clone();
                                        self.set().reset_look(Look { slots, ..b });
                                        self.save()
                                    }
                                }
                            }
                        } else if self
                            .ui
                            .button(p, ix, yy + 2., cw, 42., "Back to the normal layout", false)
                        {
                            self.set().reset_look(Look::default());
                            self.save()
                        }
                        yy += 60. + if u.skinned { dn(54.) } else { 0. };
                        if u.skinned {
                            if self.ui.toggle(
                                p,
                                ix,
                                yy,
                                cw,
                                "Line up notes and receptors",
                                "Fixes skins where they're broken",
                                s.line_up,
                            ) {
                                self.set().line_up = !s.line_up;
                                self.save()
                            }
                            yy += 60.
                        }
                    }
                    2 => {
                        yy += self.mod_rows(p, ix, yy, iw);
                        p.text("Mine shape", ix, yy + 10., 16., false, WHITE, Align::Left);
                        if let Some(n) = self.ui.pick(p, ix, yy + 26., iw, &MINES.map(|m| m.1), s.mine) {
                            self.set().mine = n;
                            self.save()
                        }
                        yy += 84.;
                        if self.ui.button(p, ix, yy, cw, 42., "Turn all off", false) {
                            self.set().mods = Mods::default();
                            self.mini = None;
                            self.save()
                        }
                        yy += 58.
                    }
                    3 => {
                        p.text("Window", ix, yy + 10., 16., false, WHITE, Align::Left);
                        let at = match v.screen {
                            Screen::Windowed => 0,
                            Screen::Borderless => 1,
                            Screen::Fullscreen => 2,
                        };
                        if let Some(n) =
                            self.ui
                                .pick(p, ix, yy + 26., iw, &["Windowed", "Borderless", "Fullscreen"], at)
                        {
                            self.set().video.screen = [Screen::Windowed, Screen::Borderless, Screen::Fullscreen][n];
                            self.screen = true
                        }
                        yy += 80.;
                        if self.monitors.len() > 1 {
                            p.text("Monitor", ix, yy + 10., 16., false, WHITE, Align::Left);
                            let l = self.monitors.clone();
                            let l: Vec<&str> = l.iter().map(|x| x.as_str()).collect();
                            if let Some(n) = self.ui.pick(p, ix, yy + 26., iw, &l, v.monitor.min(l.len() - 1)) {
                                self.set().video.monitor = n;
                                self.set().video.mode.clear();
                                self.screen = true
                            }
                            yy += 80.
                        }
                        if v.screen == Screen::Fullscreen && !self.modes.is_empty() {
                            let n = self.modes.len();
                            let at = self.modes.iter().position(|m| *m == v.mode).unwrap_or(0);
                            p.text("Resolution", ix, yy + 10., 16., false, WHITE, Align::Left);
                            let mut to = None;
                            if self.ui.button(p, ix, yy + 26., 52., 40., "<", false) {
                                to = Some((at + n - 1) % n)
                            }
                            p.text(
                                &self.modes[at].clone(),
                                ix + iw / 2.,
                                yy + 46.,
                                17.,
                                true,
                                WHITE,
                                Align::Center,
                            );
                            if self.ui.button(p, ix + iw - 52., yy + 26., 52., 40., ">", false) {
                                to = Some((at + 1) % n)
                            }
                            if let Some(i) = to {
                                let m = self.modes[i].clone();
                                self.set().video.mode = m;
                                self.screen = true
                            }
                            yy += 80.
                        }
                        p.text("Frame rate", ix, yy + 10., 16., false, WHITE, Align::Left);
                        let at = if v.sync == Sync::VSync {
                            1
                        } else if v.cap > 0 {
                            2
                        } else {
                            0
                        };
                        if let Some(n) = self.ui.pick(p, ix, yy + 26., iw, &["Unlimited", "VSync", "Limit"], at) {
                            let o = &mut self.set().video;
                            o.sync = if n == 1 { Sync::VSync } else { Sync::Unlimited };
                            o.cap = if n == 2 { 360 } else { 0 };
                            self.resync = true
                        }
                        yy += 80.;
                        if at == 2 {
                            if let Some(n) = self.ui.slider(
                                p,
                                21,
                                ix,
                                yy,
                                iw,
                                "Limit while playing",
                                &format!("{} fps", v.cap),
                                v.cap as f64,
                                (60., 1000., 10.),
                            ) {
                                self.set().video.cap = n as u32
                            }
                            yy += 62.
                        }
                        if let Some(n) = self.ui.slider(
                            p,
                            22,
                            ix,
                            yy,
                            cw,
                            "Limit in menus",
                            &if v.menu_cap == 0 {
                                "off".into()
                            } else {
                                format!("{} fps", v.menu_cap)
                            },
                            v.menu_cap as f64,
                            (0., 500., 10.),
                        ) {
                            self.set().video.menu_cap = n as u32
                        }
                        let z = self.ui.drag == Some(23);
                        if let Some(n) = self.ui.slider(
                            p,
                            23,
                            x2,
                            yy + dn(62.),
                            cw,
                            "Interface size",
                            &format!("{}%", v.zoom),
                            v.zoom as f64,
                            (60., 200., 10.),
                        ) {
                            if !z || self.frame % 6 == 0 {
                                self.set().video.zoom = n as u32
                            }
                        }
                        yy += 62. + dn(62.);
                        if self.ui.toggle(
                            p,
                            ix,
                            yy,
                            cw,
                            "Show frame rate",
                            "And sound delay and key timing, everywhere",
                            v.fps,
                        ) {
                            self.set().video.fps = !v.fps
                        }
                        if cfg!(windows)
                            && self.ui.toggle(
                                p,
                                x2,
                                yy + dn(60.),
                                cw,
                                "Use Vulkan",
                                if v.vulkan != self.info[1].eq_ignore_ascii_case("vulkan") {
                                    "Restart Featherkey to switch"
                                } else {
                                    "Off uses DirectX 12. Enable if you see flickering"
                                },
                                v.vulkan,
                            )
                        {
                            self.set().video.vulkan = !v.vulkan
                        }
                        yy += 60. + if cfg!(windows) { dn(60.) } else { 0. };
                        for t in [
                            format!("Graphics card: {}", self.info[0]),
                            format!("Drawing through: {}, {}", self.info[1], self.info[2]),
                        ] {
                            p.text_in(&t, ix, yy + 8., iw, 14., false, SOFT);
                            yy += 22.
                        }
                        yy += 14.
                    }
                    4 => {
                        if let Some(n) = self.ui.slider(
                            p,
                            31,
                            ix,
                            yy,
                            cw,
                            "Volume",
                            &format!("{}%", s.volume),
                            s.volume as f64,
                            (0., 100., 1.),
                        ) {
                            self.set().volume = n as u32;
                            self.audio.volume(n as f32 / 100.)
                        }
                        if let Some(n) = self.ui.slider(
                            p,
                            32,
                            x2,
                            yy + dn(62.),
                            cw - 100.,
                            "Offset",
                            &format!("{:.0} ms", s.offset),
                            s.offset,
                            (-200., 200., 1.),
                        ) {
                            self.set().offset = n
                        }
                        for (i, t) in ["-", "+"].iter().enumerate() {
                            if self
                                .ui
                                .button(p, x2 + cw - 84. + i as f32 * 44., yy + 6. + dn(62.), 40., 40., t, false)
                            {
                                self.set().offset = (s.offset + [-1., 1.][i]).clamp(-200., 200.)
                            }
                        }
                        yy += 62. + dn(62.);
                        if self.ui.toggle(
                            p,
                            ix,
                            yy,
                            cw,
                            "Play songs in the menu",
                            "Starts at the \"hype\" part of a song",
                            s.menu_song,
                        ) {
                            self.set().menu_song = !s.menu_song;
                            if s.menu_song {
                                self.audio.stop()
                            } else {
                                self.music(None)
                            }
                        }
                        if self.ui.toggle(
                            p,
                            x2,
                            yy + dn(60.),
                            cw,
                            "Keep normal pitch",
                            "Off: faster songs sound higher",
                            s.keep_pitch,
                        ) {
                            let at = self.music_at();
                            self.set().keep_pitch = !s.keep_pitch;
                            self.save();
                            if let Some(t) = at {
                                self.music(Some(t))
                            }
                        }
                        yy += 60. + dn(60.);
                        let (d, b) = self.audio.delay();
                        for t in [
                            format!("Sound device: {}, {} Hz", self.audio.device().0, self.audio.device().1),
                            format!("Sound delay: {:.1} ms, in blocks of {b}", d * 1000.),
                        ] {
                            p.text_in(&t, ix, yy + 8., iw, 14., false, SOFT);
                            yy += 22.
                        }
                        yy += 14.
                    }
                    5 => {
                        p.text(
                            "Click, then press a new key.",
                            ix,
                            yy + 8.,
                            15.,
                            false,
                            SOFT,
                            Align::Left,
                        );
                        yy += 30.;
                        for (k, l) in &s.keys {
                            p.text(&format!("{k}K"), ix, yy + 22., 17., true, WHITE, Align::Left);
                            let bw = ((iw - 50.) - 6. * (*k as f32 - 1.)) / *k as f32;
                            for (i, n) in l.iter().enumerate() {
                                let wait = self.wait_key == Some((*k, i));
                                if self.ui.button(
                                    p,
                                    ix + 50. + i as f32 * (bw + 6.),
                                    yy,
                                    bw,
                                    44.,
                                    &if wait { "...".into() } else { input::label(n) },
                                    wait,
                                ) {
                                    self.wait_key = if wait { None } else { Some((*k, i)) }
                                }
                            }
                            yy += 52.
                        }
                        if self.ui.toggle(
                            p,
                            ix,
                            yy + 6.,
                            iw,
                            "Block the Windows key",
                            "Only while you play a song. Off: it opens Start and pauses",
                            s.no_win,
                        ) {
                            self.set().no_win = !s.no_win;
                            self.save()
                        }
                        yy += 74.
                    }
                    6 => {
                        p.text_in(
                            "Loads songs, skins or a Featherkey backup.",
                            ix,
                            yy + 8.,
                            iw,
                            15.,
                            false,
                            SOFT,
                        );
                        if self.ui.button(p, ix, yy + 28., cw, 46., "Add files", true) {
                            self.browse()
                        }
                        if self
                            .ui
                            .button(p, x2, yy + 28. + dn(54.), cw, 46., "Add a folder", false)
                        {
                            self.browse_folder()
                        }
                        yy += dn(54.);
                        p.text_in(
                            "Drop these supported files to load songs and skins: .osz, .qp, .osk, .qs, .zip, .7z and folders.",
                            ix,
                            yy + 94.,
                            iw,
                            14.,
                            false,
                            SOFT,
                        );
                        yy += 126.;
                        p.text("Save a backup", ix, yy + 8., 16., true, WHITE, Align::Left);
                        yy += 24.;
                        let q = (iw - 24.) / 4.;
                        for (i, n) in ["Songs", "Skins", "Settings", "Scores"].iter().enumerate() {
                            let v = &mut self.want;
                            let v = [&mut v.songs, &mut v.skins, &mut v.settings, &mut v.scores];
                            let on = *v[i];
                            if self.ui.button(p, ix + i as f32 * (q + 8.), yy, q, 40., n, on) {
                                *v.into_iter().nth(i).unwrap() = !on
                            }
                        }
                        yy += 48.;
                        if self.ui.button(p, ix, yy, iw, 46., "Save backup", true) {
                            return {
                                p.unclip();
                                self.ui.x = was.0;
                                self.ui.y = was.1;
                                self.save_backup(None)
                            };
                        }
                        yy += 62.
                    }
                    7 => {
                        if self.ui.toggle(
                            p,
                            ix,
                            yy,
                            iw,
                            "Show hit boxes",
                            "Draws each note's real timing windows while you play",
                            s.boxes,
                        ) {
                            self.set().boxes = !s.boxes;
                            self.save()
                        }
                        yy += 58.;
                        if self.ui.toggle(
                            p,
                            ix,
                            yy,
                            iw,
                            "Show frame rate",
                            "And sound delay and key timing, everywhere",
                            v.fps,
                        ) {
                            self.set().video.fps = !v.fps;
                            self.save()
                        }
                        yy += 58.;
                        if self.ui.toggle(
                            p,
                            ix,
                            yy,
                            iw,
                            "Log performance",
                            "How each song ran and what held it back",
                            s.perf,
                        ) {
                            if s.perf {
                                self.end_log()
                            }
                            self.set().perf = !s.perf;
                            self.save()
                        }
                        yy += 60.;
                        let q = (iw - 16.) / 3.;
                        if self.ui.button(p, ix, yy, q, 42., "Change log", false) {
                            self.log = Some((
                                "Change log".into(),
                                include_str!("../CHANGES.md").lines().map(String::from).collect(),
                            ));
                            self.scroll_to = 0.;
                            self.scroll = 0.
                        }
                        if self.ui.button(p, ix + q + 8., yy, q, 42., "Error log", false) {
                            let t = std::fs::read_to_string(self.st().dir.join("crash.txt")).unwrap_or_default();
                            self.log = Some((
                                "Error log".into(),
                                if t.trim().is_empty() {
                                    vec!["Nothing has gone wrong yet.".into()]
                                } else {
                                    t.lines().map(String::from).collect()
                                },
                            ));
                            self.scroll_to = 0.;
                            self.scroll = 0.
                        }
                        if self
                            .ui
                            .button(p, ix + (q + 8.) * 2., yy, q, 42., "Open my files", false)
                        {
                            #[cfg(windows)]
                            {
                                let _ = std::process::Command::new("explorer").arg(&self.st().dir).spawn();
                            }
                        }
                        yy += 50.;
                        let q = (iw - 8.) / 2.;
                        if self.ui.button(p, ix, yy, q, 42., "Performance log", false) {
                            self.end_log();
                            let t = std::fs::read_to_string(self.perf_file()).unwrap_or_default();
                            self.log = Some((
                                "Performance log".into(),
                                if t.trim().is_empty() {
                                    vec!["Nothing yet. Turn on Log performance and play a song.".into()]
                                } else {
                                    t.lines().map(String::from).collect()
                                },
                            ));
                            self.scroll_to = 0.;
                            self.scroll = 0.
                        }
                        let look = self.ui.button(p, ix + q + 8., yy, q, 42., "Check for updates", false);
                        p.text_in(&self.checked, ix, yy + 60., iw, 15.5, false, SOFT);
                        if look && self.checked != "Looking" {
                            self.checked = "Looking".into();
                            let tx = self.news.0.clone();
                            std::thread::spawn(move || {
                                let _ = tx.send(News::Checked(crate::update::check()));
                            });
                        }
                        yy += 84.
                    }
                    8 => {
                        if self.ui.toggle(
                            p,
                            ix,
                            yy,
                            iw,
                            "Look for new versions",
                            "At the start, on GitHub. You are asked before anything is downloaded",
                            s.updates,
                        ) {
                            self.set().updates = !s.updates;
                            self.save()
                        }
                        yy += 62.;
                        for t in [
                            format!("Featherkey {}", env!("CARGO_PKG_VERSION")),
                            format!("Your files: {}", self.st().dir.display()),
                            "Made from scratch in Rust. (fast)".into(),
                            "Built-in song: Hyper Ultra Racing (AugustUltraAmbience) by cynicmusic, CC0. Chart by HXDgmd (developer).".into(),
                            "Font: Familjen Grotesk, SIL Open Font License.".into(),
                            "This has no affiliation with osu!, Etterna or Quaver.".into(),
                        ] { p.text_in(&t, ix, yy + 8., iw, 15., false, SOFT); yy += 24. }
                        yy += 12.
                    }
                    _ => {}
                }
            }
        }
        p.unclip();
        self.ui.x = was.0;
        self.ui.y = was.1;
        self.scroll_end = yy - start;
    }

    /// Test runs drive the app with a list of steps, like "wait 60; key KeyM; shot a.ppm".
    fn script(&mut self) {
        while let Some(l) = self.script.first().cloned() {
            let mut w = l.split_whitespace();
            match (w.next().unwrap_or(""), w.next().unwrap_or("")) {
                ("wait", n) => {
                    let n: u64 = n.parse().unwrap_or(1);
                    if n > 0 {
                        self.script[0] = format!("wait {}", n - 1);
                        return;
                    }
                }
                ("ready", _) => {
                    if self.pcm.is_none() {
                        return;
                    }
                }
                ("key", k) => {
                    let k = k.to_string();
                    self.key(&k, false)
                }
                ("auto", _) => self.begin(true),
                ("end", _) => {
                    if let Some(r) = &mut self.run {
                        r.auto = false
                    }
                    self.finish()
                }
                ("skin", n) => {
                    let i: i32 = n.parse().unwrap_or(-1);
                    let id = self.st().skins.get(i as usize).map_or(String::new(), |s| s.id.clone());
                    println!("skin {id}");
                    self.set().skin = id;
                    self.skin_wait = true;
                    self.skin_for = None
                }
                ("chart", n) => {
                    let i = n.parse().unwrap_or(0);
                    self.set().pick = i;
                    self.layout()
                }
                ("song", n) => {
                    let t = n.replace('_', " ");
                    if let Some(i) = self.st().songs.iter().position(|s| s.title == t) {
                        self.select(i, 0)
                    }
                }
                ("at", n) => self.freeze = n.parse().ok(),
                ("mod", k) => {
                    let k = k.to_string();
                    let m = &mut self.set().mods;
                    let v = !m.get(&k);
                    m.set(&k, v)
                }
                ("flip", _) => {
                    let l = &mut self.set().look;
                    l.upscroll = !l.upscroll
                }
                ("say", _) => {
                    let m = &self.meter;
                    let q = self.run.as_ref().map(|r| (r.now, r.counts, r.percent()));
                    println!(
                        "{:?} {:.0} fps slow {:.1} ms {:?} rows {} song {}",
                        self.scene,
                        m.fps,
                        m.slow,
                        q,
                        self.rows.len(),
                        self.song
                    )
                }
                ("section", n) => self.section = n.parse().unwrap_or(0),
                ("mouse", a) => {
                    self.ui.x = a.parse().unwrap_or(0.);
                    self.ui.y = w.next().unwrap_or("0").parse().unwrap_or(0.)
                }
                ("down", _) => self.ui.press(),
                ("up", _) => self.ui.release(),
                ("wheel", n) => self.ui.wheel += n.parse::<f32>().unwrap_or(0.),
                ("custom", _) => self.customize(),
                ("pick", a) => {
                    let a = a.to_string();
                    self.edit_script(&a)
                }
                ("panel", n) => {
                    let v = n.parse().unwrap_or(0.);
                    self.edit_scroll(v)
                }
                ("mine", f) => {
                    let f = PathBuf::from(f);
                    self.my_picture(&f)
                }
                ("look", _) => {
                    let u = &self.cfg().look;
                    println!(
                        "look x {:.3} line {} lane {} combo {:.3},{:.3} s{} on {} groups {:?} slots {:?}",
                        u.x, u.line, u.lane, u.combo.x, u.combo.y, u.combo.size, u.combo.on, u.groups, u.slots
                    )
                }
                ("export", a) => {
                    let f = w.next().map(PathBuf::from);
                    let k = match a {
                        "osu" => export::Kind::Osu,
                        "qua" => export::Kind::Quaver,
                        "sm" => export::Kind::Etterna,
                        _ => export::Kind::Own,
                    };
                    let l = self.whole_song(self.song);
                    self.export(l, k, f)
                }
                ("backup", f) => {
                    let f = PathBuf::from(f);
                    self.save_backup(Some(f))
                }
                ("pic", f) => self.new_back(std::path::Path::new(f)),
                ("rclick", _) => self.ui.rclick = true,
                ("rhold", _) => {
                    self.ui.rclick = true;
                    self.ui.rheld = true
                }
                ("rup", _) => self.ui.rheld = false,
                ("forge", _) => self.open_forge(),
                ("skins", _) => self.open_skins(None),
                ("exskin", f) => {
                    let game = match w.next() {
                        Some("osu") => crate::forge::To::Osu,
                        Some("quaver") => crate::forge::To::Quaver,
                        Some("etterna") => crate::forge::To::Etterna,
                        _ => crate::forge::To::AsItWas,
                    };
                    let l: Vec<String> = self.ticked.iter().cloned().collect();
                    let l = if l.is_empty() { vec![self.cfg().skin.clone()] } else { l };
                    self.export_skins(l, game, Some(PathBuf::from(f)))
                }
                ("for", game) => {
                    let game = match game {
                        "osu" => crate::forge::To::Osu,
                        "quaver" => crate::forge::To::Quaver,
                        _ => crate::forge::To::Etterna,
                    };
                    let id = self.cfg().skin.clone();
                    self.export_to(id, game)
                }
                ("filter", _) => self.popup = Popup::Filter,
                ("more", _) => self.open_ctx(context::Ctx::More(self.song, self.pick()), 600., 300.),
                ("compose", _) => {
                    let c = self.pick();
                    self.compose(c)
                }
                ("newchart", k) => self.new_chart(k.parse().unwrap_or(4)),
                ("state", _) => println!("{}", self.compose_state()),
                ("front", _) => self.focused = true,
                ("raw", k) => {
                    self.focused = true;
                    let d = w.next() == Some("1");
                    let _ = self.input.send.send(input::Key {
                        at: Instant::now(),
                        code: input::code_of(k),
                        down: d,
                    });
                }
                ("hold", "ctrl") => self.mods_down.0 = !self.mods_down.0,
                ("hold", "shift") => self.mods_down.1 = !self.mods_down.1,
                ("rdown", _) => {
                    self.ui.right = true;
                    self.ui.press()
                }
                ("test", _) => {
                    if self.compose.is_some() {
                        self.test_here()
                    }
                }
                ("scene", _) => println!("{:?}", self.scene),
                ("popup", _) => println!("{:?} scroll {:.1} list {:.1}", self.popup, self.scroll, self.pos),
                ("type", t) => {
                    // only where the keyboard would type too
                    let t = t.replace('_', " ");
                    if self.takes_text() {
                        self.text(&t)
                    }
                }
                ("load", f) => {
                    let f = PathBuf::from(f);
                    self.script.remove(0);
                    self.take_files(vec![f]);
                    return;
                }
                ("shot", f) => self.shot = Some((0, f.into())),
                ("quit", _) => {
                    self.end_log();
                    std::process::exit(0)
                }
                _ => {}
            }
            if self.store.is_none() {
                return;
            }
            self.script.remove(0);
            if self.shot.is_some() {
                return;
            }
        }
    }
}

/// Never rounded up to 100.
fn pct(v: f64) -> String {
    format!("{:.2}%", if v < 100. { v.min(99.99) } else { v })
}

fn mark(v: f64, osu: bool) -> &'static str {
    if osu {
        osu_grade(v)
    } else {
        grade(v)
    }
}

/// The least height a whole run fits in.
const SHEET: f32 = 236.;

/// The Etterna skills of a chart, one box for each, or all in one when they would be too small. The highest is white.
fn skill_row(p: &mut Pen, skills: &[f32; 8], glass: f32, (x, y, w, h): (f32, f32, f32, f32)) {
    let (back, soft) = (alpha(PANEL, glass), if glass < 1. { grey(200) } else { SOFT });
    let most = skills[1..].iter().fold(0f32, |a, v| a.max(*v));
    let apart = w >= 800.;
    let (gap, pad) = if apart { (10., 16.) } else { (0., 10.) };
    let wide = (w - gap * 6.) / 7.;
    if !apart {
        p.round(x, y, w, h, 8., back)
    }
    for (i, (name, &value)) in SKILLS.iter().zip(skills).skip(1).enumerate() {
        let left = x + i as f32 * (wide + gap);
        if apart {
            p.round(left, y, wide, h, 8., back)
        }
        let top = value > 0. && value == most;
        let size = if apart { 14. } else { 12. };
        p.text_in(name, left + pad, y + h * 0.3, wide - pad, size, false, soft);
        let text = if value > 0. { format!("{value:.2}") } else { "-".into() };
        let color = if top { WHITE } else { grey(176) };
        p.text(
            &text,
            left + pad,
            y + h * 0.67,
            (h * 0.34).min(27.),
            true,
            color,
            Align::Left,
        )
    }
}

/// A run: the grade, its score and the speed, how often you got what, and beside it the graph. When there is little room,
/// only the first three, in a row.
fn sheet(
    p: &mut Pen,
    r: &Record,
    terms: &field::Terms,
    keys: usize,
    worth: Option<f32>,
    note: &str,
    glass: f32,
    (x, y, w, h): (f32, f32, f32, f32),
) {
    let back = alpha(PANEL, glass);
    let soft = if glass < 1. { grey(200) } else { SOFT };
    let shown = r.shown(terms.osu);
    let grade = if r.failed.is_some() {
        "F"
    } else {
        mark(shown, terms.osu)
    };
    // like Etterna, which only has it for 4 keys
    let score = match worth {
        Some(v) => format!("{v:.2}"),
        None if keys != 4 => "4K only".into(),
        None => "-".into(),
    };
    let facts = [("Score", score), ("Rate", format!("{:.2}x", r.rate))];
    let (gap, pad) = if h < 340. { (6., 12.) } else { (10., 18.) };
    let head = |p: &mut Pen, x: f32, y: f32, w: f32, h: f32| {
        let (big, small) = (h * 0.67, h * 0.5);
        let long = p.text_width(grade, big, true) + big * 0.3 + p.text_width(&pct(shown), small, false);
        let fit = ((w - pad * 2.) / long).min(1.);
        p.round(x, y, w, h, 8., back);
        p.text(grade, x + pad, y + h * 0.51, big * fit, true, WHITE, Align::Left);
        let left = x + pad + p.text_width(grade, big * fit, true) + big * 0.3 * fit;
        p.text(&pct(shown), left, y + h * 0.52, small * fit, false, WHITE, Align::Left)
    };
    let fact = |p: &mut Pen, i: usize, x: f32, y: f32, w: f32, h: f32| {
        let (name, value) = &facts[i];
        p.round(x, y, w, h, 8., back);
        p.text(
            name,
            x + pad,
            y + h * 0.27,
            (h * 0.2).clamp(12., 14.),
            false,
            soft,
            Align::Left,
        );
        p.text_in(value, x + pad, y + h * 0.66, w - pad * 2., h * 0.4, true, WHITE)
    };
    if h < SHEET || w < 440. {
        let h = h.min(74.);
        let small = (w - gap * 2.) * 0.24;
        let wide = w - (small + gap) * 2.;
        head(p, x, y, wide, h);
        for i in 0..2 {
            fact(p, i, x + wide + gap + i as f32 * (small + gap), y, small, h)
        }
        return;
    }
    let lw = (w * 0.4).clamp(240., 460.);
    let (top, middle) = ((h * 0.2).clamp(54., 92.), (h * 0.16).clamp(46., 70.));
    head(p, x, y, lw, top);
    let half = (lw - gap) / 2.;
    for i in 0..2 {
        fact(p, i, x + i as f32 * (half + gap), y + top + gap, half, middle)
    }
    let at = y + top + middle + gap * 2.;
    let room = y + h - at;
    p.round(x, at, lw, room, 8., back);
    let edge = if h < 340. { 4. } else { 8. };
    field::counts(p, terms, x + pad, at + edge, lw - pad * 2., (room - edge * 2.) / 6.);
    let (px, pw) = (x + lw + gap, w - lw - gap);
    let foot = if h < 340. { 30. } else { 44. };
    p.round(px, y, pw, h, 8., back);
    field::plot(p, r, terms, px + pad, y + pad, pw - pad - 6., h - pad - foot);
    p.text_in(note, px + pad, y + h - foot / 2., pw - pad * 2., 14.5, false, soft)
}

const MODS_TAB: usize = 2;
const TABS: [&str; 9] = [
    "Gameplay",
    "Customize",
    "Mods",
    "Video",
    "Sound",
    "Keys",
    "Import and backup",
    "Dev tools",
    "About",
];

fn average(r: &Record) -> String {
    if r.hits.is_empty() {
        return "You are not trying, so there's nothing on the graph.".into();
    }
    format!(
        "Average {:.1} ms {}, spread {:.1} ms. Up is early, down is late.",
        r.mean.abs() * 1000.,
        if r.mean < 0. { "early" } else { "late" },
        r.spread * 1000.
    )
}

#[derive(Clone, Copy)]
enum Icon {
    Filter,
    Star,
    Pin,
    Pencil,
    Folder,
    Right,
    Down,
    Up,
    Left,
    Eye,
    Shut,
    Plus,
}

fn draw_icon(p: &mut Pen, i: Icon, x: f32, y: f32, c: Rgba, full: bool) {
    let i_ = i;
    let mut line = |a: (f32, f32), b: (f32, f32)| {
        let n = (((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() / 0.6)
            .ceil()
            .max(1.) as i32;
        for k in 0..=n {
            let t = k as f32 / n as f32;
            p.disc(x + a.0 + (b.0 - a.0) * t, y + a.1 + (b.1 - a.1) * t, 0.95, c)
        }
    };
    match i {
        Icon::Star => {
            let q = |k: i32, m: f32| {
                let a = -std::f32::consts::FRAC_PI_2 + k as f32 * std::f32::consts::PI / 5.;
                let r = if k % 2 == 0 { 9. } else { 4. } * m;
                (a.cos() * r, a.sin() * r + 0.6)
            };
            for m in if full { vec![1., 0.8, 0.6, 0.4, 0.2] } else { vec![1.] } {
                for k in 0..10 {
                    line(q(k, m), q(k + 1, m))
                }
            }
        }
        Icon::Pin => {
            let t = [
                (-3., -8.),
                (3., -8.),
                (2.4, -2.),
                (5., 1.),
                (-5., 1.),
                (-2.4, -2.),
                (-3., -8.),
            ];
            for k in t.windows(2) {
                line(k[0], k[1])
            }
            if full {
                for q in [-2., -1., 0., 1., 2.] {
                    line((q * 0.9, -7.5), (q * 1.7, 0.5))
                }
            }
            line((0., 1.), (0., 8.))
        }
        Icon::Pencil => {
            for k in [
                ((-7., 7.), (-6., 3.)),
                ((-6., 3.), (3.5, -6.5)),
                ((3.5, -6.5), (6.5, -3.5)),
                ((6.5, -3.5), (-3., 6.)),
                ((-3., 6.), (-7., 7.)),
            ] {
                line(k.0, k.1)
            }
        }
        Icon::Folder => {
            for k in [
                ((-9., -6.), (-3., -6.)),
                ((-3., -6.), (-1., -3.5)),
                ((-1., -3.5), (9., -3.5)),
                ((9., -3.5), (9., 7.)),
                ((9., 7.), (-9., 7.)),
                ((-9., 7.), (-9., -6.)),
                ((0., -0.5), (0., 4.5)),
                ((-2.5, 2.), (2.5, 2.)),
            ] {
                line(k.0, k.1)
            }
        }
        Icon::Filter => {
            for k in [
                ((-8., -7.), (8., -7.)),
                ((8., -7.), (2., 0.5)),
                ((2., 0.5), (2., 5.)),
                ((2., 5.), (-2., 8.)),
                ((-2., 8.), (-2., 0.5)),
                ((-2., 0.5), (-8., -7.)),
            ] {
                line(k.0, k.1)
            }
        }
        Icon::Plus => {
            line((-7., 0.), (7., 0.));
            line((0., -7.), (0., 7.))
        }
        Icon::Left => {
            line((2., -4.5), (-2.5, 0.));
            line((-2.5, 0.), (2., 4.5))
        }
        Icon::Eye | Icon::Shut => {
            let q = |i: i32, s: f32| {
                let t = i as f32 / 8.;
                (-9. + 18. * t, s * 5.5 * (std::f32::consts::PI * t).sin())
            };
            for i in 0..8 {
                line(q(i, 1.), q(i + 1, 1.));
                if matches!(i_, Icon::Eye) {
                    line(q(i, -1.), q(i + 1, -1.))
                }
            }
            if matches!(i_, Icon::Eye) {
                for k in 0..8 {
                    let a = |k: i32| {
                        let a = k as f32 * std::f32::consts::FRAC_PI_4;
                        (a.cos() * 2.2, a.sin() * 2.2)
                    };
                    line(a(k), a(k + 1))
                }
            } else {
                for x in [-5.5, 0., 5.5f32] {
                    let y = 5.5 * (std::f32::consts::PI * (x + 9.) / 18.).sin();
                    line((x, y), (x * 1.25, y + 3.5))
                }
            }
        }
        Icon::Right => {
            line((-2., -4.5), (2.5, 0.));
            line((2.5, 0.), (-2., 4.5))
        }
        Icon::Down => {
            line((-4.5, -2.), (0., 2.5));
            line((0., 2.5), (4.5, -2.))
        }
        Icon::Up => {
            line((-4.5, 2.), (0., -2.5));
            line((0., -2.5), (4.5, 2.))
        }
    }
}

/// Where to save a file. Nothing when canceled.
fn ask_save(_name: &str, _ext: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        return rfd::FileDialog::new()
            .set_file_name(_name)
            .add_filter(_ext, &[_ext])
            .save_file();
    }

    #[allow(unreachable_code)]
    None
}

/// The window library keeps a fullscreen window above everything, even when you switch to something else. This lets
/// other windows go over it.
fn not_on_top(_w: &Window) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = _w.window_handle() {
            if let RawWindowHandle::Win32(h) = h.as_raw() {
                unsafe {
                    SetWindowPos(
                        h.hwnd.get() as *mut std::ffi::c_void,
                        HWND_NOTOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }
}

#[derive(Default)]
struct App {
    gfx: Option<Gfx>,
    core: Option<Core>,
    broken: Option<String>,
    opening: Option<Opening>,
}

/// Your songs and skins being read, before there is anything to show.
struct Opening {
    win: Arc<Window>,
    info: [String; 3],
    store: Receiver<Store>,
    done: Arc<AtomicUsize>,
    all: Arc<AtomicUsize>,
    since: Instant,
    /// Closed before it was done.
    close: bool,
}

impl App {
    fn window_mode(&mut self) {
        // window, borderless or exclusive fullscreen, on the picked monitor
        let Some(c) = &mut self.core else { return };
        if c.store.is_none() {
            return;
        }
        c.screen = false;
        let mons: Vec<_> = c.win.available_monitors().collect();
        c.monitors = mons
            .iter()
            .enumerate()
            .map(|(i, m)| {
                m.name().map_or(format!("Monitor {}", i + 1), |n| {
                    format!("{}: {}", i + 1, n.trim_start_matches("\\\\.\\"))
                })
            })
            .collect();
        let v = c.cfg().video.clone();
        let m = mons
            .get(v.monitor)
            .cloned()
            .or(c.win.current_monitor())
            .or(mons.first().cloned());
        let name = |x: &winit::monitor::VideoModeHandle| {
            format!(
                "{} x {}, {} Hz",
                x.size().width,
                x.size().height,
                (x.refresh_rate_millihertz() as f64 / 1000.).round()
            )
        };
        let mut l: Vec<_> = m
            .iter()
            .flat_map(|m| m.video_modes())
            .filter(|x| x.size().height >= 600)
            .collect();
        l.sort_by_key(|x| {
            std::cmp::Reverse((
                x.size().width,
                x.size().height,
                x.refresh_rate_millihertz(),
                x.bit_depth(),
            ))
        });
        let mut seen = HashSet::new();
        l.retain(|x| seen.insert(name(x)));
        c.modes = l.iter().map(name).collect();
        let full = match v.screen {
            Screen::Windowed => None,
            Screen::Borderless => Some(Fullscreen::Borderless(m)),
            Screen::Fullscreen => l
                .iter()
                .find(|x| name(x) == v.mode)
                .or(l.first())
                .cloned()
                .map(Fullscreen::Exclusive)
                .or(Some(Fullscreen::Borderless(m))),
        };
        c.win.set_fullscreen(full);
        not_on_top(&c.win);
        c.save()
    }

    /// The loading screen. Gives way to the menu once everything is read.
    fn opening(&mut self) {
        let (Some(g), Some(o)) = (&mut self.gfx, &mut self.opening) else {
            return;
        };
        if let Ok(store) = o.store.recv_timeout(Duration::from_millis(8)) {
            let mut c = Core::new(o.win.clone(), store, o.info.clone());
            c.leave = o.close;
            c.focused = c.win.has_focus();
            self.core = Some(c);
            self.opening = None;
            return;
        }
        g.begin();
        // not for a blink
        if o.since.elapsed() > Duration::from_millis(150) {
            let p = &mut g.pen;
            let (w, h) = (p.width(), p.height());
            let (done, all) = (o.done.load(Relaxed), o.all.load(Relaxed));
            p.text("Featherkey", w / 2., h / 2. - 26., 34., true, WHITE, Align::Center);
            p.rect(w / 2. - 130., h / 2. + 14., 260., 4., grey(38));
            p.rect(
                w / 2. - 130.,
                h / 2. + 14.,
                260. * done as f32 / all.max(1) as f32,
                4.,
                WHITE,
            );
            let what = if done < all {
                format!("Loading songs, {done} of {all}")
            } else {
                "Loading".into()
            };
            p.text(&what, w / 2., h / 2. + 42., 16., false, SOFT, Align::Center)
        }
        g.end()
    }

    fn frame(&mut self) {
        if self.opening.is_some() {
            return self.opening();
        }
        let (Some(g), Some(c)) = (&mut self.gfx, &mut self.core) else {
            return;
        };
        if c.minimized {
            c.perf.skip();
            std::thread::sleep(Duration::from_millis(30));
            c.news();
            return;
        }
        let free = Instant::now();
        // waiting for the next frame when a limit is set: sleep most of it, then watch the clock
        let cap = if !c.focused {
            60
        } else if c.scene == Scene::Play {
            c.store.as_ref().map_or(60, |s| s.settings.video.cap)
        } else {
            c.store.as_ref().map_or(60, |s| {
                if s.settings.video.cap > 0 && s.settings.video.menu_cap > 0 {
                    s.settings.video.menu_cap.min(s.settings.video.cap)
                } else {
                    s.settings.video.menu_cap.max(s.settings.video.cap)
                }
            })
        };
        if cap > 0 {
            let gap = Duration::from_secs_f64(1. / cap as f64);
            loop {
                let now = Instant::now();
                if now >= c.next {
                    break;
                }
                let left = c.next - now;
                if left > Duration::from_micros(1500) {
                    std::thread::sleep(left - Duration::from_micros(1200))
                } else {
                    std::hint::spin_loop()
                }
            }
            c.next = (c.next + gap).max(Instant::now())
        } else {
            c.next = Instant::now()
        }
        if c.resync && c.store.is_some() {
            c.resync = false;
            let s = c.cfg().video.sync;
            g.sync(s);
            c.info[2] = g.mode();
            c.save()
        }
        let zoom = c.win.scale_factor() as f32 * c.store.as_ref().map_or(100, |s| s.settings.video.zoom) as f32 / 100.;
        if zoom != g.pen.zoom {
            let old = g.pen.zoom;
            c.ui.x *= old / zoom;
            c.ui.y *= old / zoom;
            g.pen.zoom = zoom
        }
        let begun = Instant::now();
        c.log_frame(g, begun, if cap > 0 { perf::between(free, begun) } else { 0. });
        g.begin();
        c.draw(&mut g.pen);
        let drawn = Instant::now();
        if let Some((_, f)) = c.shot.take() {
            g.save_shot(f)
        }
        let see = c.scene != Scene::Play;
        if see != c.cursor {
            c.cursor = see;
            c.win.set_cursor_visible(see)
        }
        g.end();
        c.parts = Parts {
            game: perf::between(begun, drawn),
            send: (drawn.elapsed().as_secs_f64() - g.waited).max(0.),
            wait: g.waited,
            limit: 0.,
        };
        if c.screen {
            self.window_mode()
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.core.is_some() || self.opening.is_some() || self.broken.is_some() {
            return;
        }
        let icon = Icon_::from_rgba(include_bytes!("../assets/icon.rgba").to_vec(), 64, 64).ok();
        let look = Window::default_attributes()
            .with_title("Featherkey")
            .with_window_icon(icon.clone())
            .with_inner_size(LogicalSize::new(1280, 800))
            .with_min_inner_size(LogicalSize::new(760, 520));
        // the taskbar has an icon of its own, and is given the ones in the .exe, which are drawn for every size
        #[cfg(windows)]
        let look = {
            use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
            look.with_taskbar_icon(Icon_::from_resource(1, None).ok().or(icon))
        };
        let win = match el.create_window(look) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.broken = Some(e.to_string());
                el.exit();
                return;
            }
        };
        let mut store = Store::start();
        match Gfx::new(win.clone(), store.settings.video.vulkan) {
            Ok(mut g) => {
                g.sync(store.settings.video.sync);
                let info = [g.name.clone(), g.api.clone(), g.mode()];
                g.pen.zoom = win.scale_factor() as f32 * store.settings.video.zoom as f32 / 100.;
                self.gfx = Some(g);
                let (tx, rx) = unbounded();
                let (done, all) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
                self.opening = Some(Opening {
                    win,
                    info,
                    store: rx,
                    done: done.clone(),
                    all: all.clone(),
                    since: Instant::now(),
                    close: false,
                });
                std::thread::spawn(move || {
                    store.read_all(&done, &all);
                    let _ = tx.send(store);
                });
            }
            Err(e) => {
                self.broken = Some(e);
                el.exit()
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        if let (Some(g), Some(o)) = (&mut self.gfx, &mut self.opening) {
            match e {
                WindowEvent::CloseRequested => {
                    o.close = true;
                    o.win.set_visible(false)
                }
                WindowEvent::Resized(s) => g.resize(s.width, s.height),
                _ => {}
            }
            return;
        }
        let (Some(g), Some(c)) = (&mut self.gfx, &mut self.core) else {
            return;
        };
        let z = g.pen.zoom;
        match e {
            WindowEvent::CloseRequested => {
                if c.scene == Scene::Menu && c.store.is_some() && c.popup != Popup::Quit {
                    c.popup = Popup::Quit;
                    c.context_menu = None;
                    return;
                }
                if c.scene == Scene::Compose {
                    c.compose_done()
                }
                c.save_now();
                el.exit()
            }
            WindowEvent::Resized(s) => {
                c.minimized = s.width == 0 || s.height == 0;
                g.resize(s.width, s.height)
            }
            WindowEvent::Focused(f) => {
                not_on_top(&c.win);
                c.focused = f;
                if !f {
                    c.pause();
                    c.ui.held = false
                }
            }
            WindowEvent::CursorMoved { position: q, .. } => {
                c.ui.x = q.x as f32 / z;
                c.ui.y = q.y as f32 / z
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if state == ElementState::Pressed {
                    c.ui.press()
                } else {
                    if c.ui.drag.is_some() {
                        c.save()
                    }
                    c.ui.right = false;
                    c.ui.release()
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } if c.scene == Scene::Menu => {
                c.ui.rclick = true;
                c.ui.rheld = true
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: MouseButton::Right,
                ..
            } if c.scene != Scene::Compose => c.ui.rheld = false,
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } if c.scene == Scene::Compose => {
                if state == ElementState::Pressed {
                    c.ui.right = true;
                    c.ui.press()
                } else {
                    c.ui.right = false;
                    c.ui.release()
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                c.ui.wheel += match delta {
                    MouseScrollDelta::LineDelta(_, y) => y * 100.,
                    MouseScrollDelta::PixelDelta(q) => q.y as f32 / z,
                }
            }
            WindowEvent::ModifiersChanged(m) => {
                let m = m.state();
                // AltGr says it is Ctrl and Alt, but it is for typing
                c.mods_down = (m.control_key() && !m.alt_key(), m.shift_key())
            }
            WindowEvent::DroppedFile(f) => {
                if c.scene == Scene::Edit {
                    c.my_picture(&f)
                } else if c.scene == Scene::Menu
                    && c.store.is_some()
                    && f.extension().and_then(|x| x.to_str()).map_or(false, |x| {
                        matches!(x.to_lowercase().as_str(), "png" | "jpg" | "jpeg" | "bmp")
                    })
                {
                    c.new_back(&f)
                } else {
                    c.dropped.push(f)
                }
            }
            WindowEvent::KeyboardInput { event: k, .. } => {
                let at = Instant::now();
                let PhysicalKey::Code(code) = k.physical_key else {
                    return;
                };
                let name = match code {
                    KeyCode::Enter => "Enter".to_string(),
                    x => format!("{x:?}"),
                };
                let down = k.state == ElementState::Pressed;
                if !c.input.raw && !k.repeat {
                    let _ = c.input.send.send(input::Key {
                        at,
                        code: input::code_of(&name),
                        down,
                    });
                }
                if !down {
                    return;
                }
                if name == "F11" && !k.repeat && c.store.is_some() && c.scene != Scene::Play {
                    let v = &mut c.set().video;
                    v.screen = if v.screen == Screen::Windowed {
                        Screen::Borderless
                    } else {
                        Screen::Windowed
                    };
                    c.screen = true;
                    return;
                }
                let was = c.takes_text();
                c.key(&name, k.repeat);
                if was
                    && c.takes_text()
                    && !c.mods_down.0
                    && !matches!(
                        k.logical_key,
                        WKey::Named(
                            winit::keyboard::NamedKey::Backspace
                                | winit::keyboard::NamedKey::Enter
                                | winit::keyboard::NamedKey::Escape
                                | winit::keyboard::NamedKey::Tab
                        )
                    )
                {
                    if let Some(t) = k.text {
                        c.text(&t)
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        el.set_control_flow(ControlFlow::Poll);
        self.frame();
        if let Some(c) = self.core.as_ref().filter(|c| c.leave) {
            c.save_now();
            el.exit()
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        if let Some(c) = &mut self.core {
            c.end_log()
        }
    }
}

pub fn run() -> Result<(), String> {
    let el = EventLoop::new().map_err(|e| e.to_string())?;
    el.set_control_flow(ControlFlow::Poll);
    let mut a = App::default();
    el.run_app(&mut a).map_err(|e| e.to_string())?;
    if let Some(c) = &a.core {
        c.save()
    }
    a.broken.map_or(Ok(()), Err)
}
