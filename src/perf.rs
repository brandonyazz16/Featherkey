//! Writes down how fast the game runs and what holds it back, one report for each song you play and each while in the
//! menus. It is off until you turn it on in Dev tools.
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Where the time of a frame went, in seconds.
#[derive(Clone, Copy, Default, Debug)]
pub struct Parts {
    /// Keys, judging and working out what to draw.
    pub game: f64,
    /// Handing it to the graphics card.
    pub send: f64,
    /// Waiting until the graphics card or the screen takes it.
    pub wait: f64,
    /// Held back by your own limit.
    pub limit: f64,
}

/// A frame that took far longer than the ones around it.
#[derive(Clone, Copy, Debug)]
pub struct Slow {
    /// Where in the song.
    pub at: f64,
    pub took: f64,
    pub parts: Parts,
}

#[derive(Default, Debug)]
pub struct Section {
    pub name: String,
    /// The version, the PC and the screen.
    pub about: Vec<String>,
    pub vsync: bool,
    pub threads: usize,
    pub frames: Vec<f32>,
    pub sum: Parts,
    /// How long the graphics card worked, and in how many frames that was measured.
    pub card: (f64, u32),
    /// How long the processor worked, on all cores together, and over how much time.
    pub cpu: (f64, f64),
    pub keys: (f64, u32, f64),
    pub slow: Vec<Slow>,
    pub slow_count: u32,
}

const MOST: usize = 4_000_000;
const SLOWEST: usize = 15;
const FILE: usize = 120_000;

impl Section {
    pub fn add(&mut self, took: f64, parts: Parts) {
        if self.frames.len() < MOST {
            self.frames.push(took as f32)
        }
        self.sum.game += parts.game;
        self.sum.send += parts.send;
        self.sum.wait += parts.wait;
        self.sum.limit += parts.limit
    }

    fn slow(&mut self, slow: Slow) {
        self.slow_count += 1;
        self.slow.push(slow);
        if self.slow.len() > SLOWEST {
            let least = (0..self.slow.len()).min_by(|a, b| self.slow[*a].took.total_cmp(&self.slow[*b].took));
            self.slow.remove(least.unwrap());
        }
    }

    /// The report, or nothing when there was too little to say.
    pub fn report(&self) -> Option<Vec<String>> {
        let n = self.frames.len();
        let time: f64 = self.frames.iter().map(|x| *x as f64).sum();
        if n < 100 || time < 3. {
            return None;
        }
        let mut sorted = self.frames.clone();
        sorted.sort_by(|a, b| b.total_cmp(a));
        // the average of the slowest ones, which is what a stutter feels like
        let low = |part: usize| {
            let some = &sorted[..(n / part).max(1)];
            some.len() as f64 / some.iter().map(|x| *x as f64).sum::<f64>()
        };
        let each = time / n as f64;
        let ms = |x: f64| x / n as f64 * 1000.;
        let s = &self.sum;
        let rest = (time - s.game - s.send - s.wait - s.limit).max(0.);
        let mut out = vec![format!("## {}", self.name)];
        out.extend(self.about.iter().cloned());
        out.push(format!(
            "{:.0} fps on average, {:.0} in the slowest 1%, {:.0} in the slowest 0.1%, over {}",
            1. / each,
            low(100),
            low(1000),
            clock(time)
        ));
        out.push(format!(
            "A frame takes {:.2} ms: game {:.2}, sending {:.2}, waiting for the graphics card or screen {:.2}, your limit {:.2}, other {:.2}",
            each * 1000.,
            ms(s.game),
            ms(s.send),
            ms(s.wait),
            ms(s.limit),
            ms(rest)
        ));
        let busy = (self.card.1 > 0).then(|| (self.card.0 / self.card.1 as f64 / each).min(1.));
        if let Some(busy) = busy {
            out.push(format!(
                "Graphics card: busy {:.0}% of the time, {:.2} ms a frame",
                busy * 100.,
                self.card.0 / self.card.1 as f64 * 1000.
            ))
        }
        if self.cpu.1 > 0. && self.threads > 0 {
            let used = self.cpu.0 / self.cpu.1;
            out.push(format!(
                "Processor: {:.1} of {} threads, {:.0}% in all",
                used,
                self.threads,
                used / self.threads as f64 * 100.
            ))
        }
        if self.keys.1 > 0 {
            out.push(format!(
                "Keys read after {:.2} ms on average, {:.2} at most",
                self.keys.0 / self.keys.1 as f64 * 1000.,
                self.keys.2 * 1000.
            ))
        }
        let why = if s.limit > time * 0.1 {
            "your own limit, so there is room left"
        } else if self.vsync {
            "VSync"
        } else if busy.unwrap_or(0.) > 0.7 || s.wait > time * 0.6 {
            "the graphics card"
        } else if s.game + s.send > time * 0.6 {
            "the processor, one core of it"
        } else {
            "nothing in particular"
        };
        out.push(format!("Held back by: {why}"));
        out.push(format!("Slow frames: {}", self.slow_count));
        for x in &self.slow {
            let p = x.parts;
            let other = (x.took - p.game - p.send - p.wait - p.limit).max(0.);
            let most = [
                (p.game, "in the game"),
                (p.send, "sending"),
                (p.wait, "waiting for the graphics card or screen"),
                (p.limit, "in the limit"),
                (other, "outside the game's own work"),
            ]
            .into_iter()
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
            out.push(format!(
                "{}  {:.1} ms, {:.1} of it {}",
                clock(x.at),
                x.took * 1000.,
                most.0 * 1000.,
                most.1
            ))
        }
        out.push(String::new());
        Some(out)
    }
}

fn clock(t: f64) -> String {
    let (sign, t) = (if t < 0. { "-" } else { "" }, t.abs());
    format!("{sign}{}:{:04.1}", (t / 60.) as u32, (t % 60. * 10.).floor() / 10.)
}

#[derive(Default)]
pub struct Perf {
    section: Option<Section>,
    /// The screen and the try it belongs to.
    key: (u8, u32),
    last: Option<Instant>,
    /// The usual length of a frame around here.
    usual: f64,
    begun: Option<(Instant, f64)>,
    /// One report is written after the other.
    order: Arc<Mutex<()>>,
}

impl Perf {
    /// Whether another section has to start for this.
    pub fn is_new(&self, key: (u8, u32)) -> bool {
        self.section.is_none() || self.key != key
    }

    pub fn open(&mut self, key: (u8, u32), section: Section) {
        self.section = Some(section);
        self.key = key;
        self.last = None;
        self.usual = 0.;
        self.begun = Some((Instant::now(), cpu_time()))
    }

    /// The time until the next frame doesn't count: the game was paused or in the background.
    pub fn skip(&mut self) {
        self.last = None
    }

    /// A frame starts. `parts` is what the one before it did, plus the limit after it.
    pub fn frame(&mut self, now: Instant, parts: Parts, at: Option<f64>, card: Option<f64>) {
        let Some(section) = &mut self.section else { return };
        if let Some(t) = card {
            section.card.0 += t;
            section.card.1 += 1
        }
        let Some(last) = self.last.replace(now) else { return };
        let took = now.duration_since(last).as_secs_f64();
        let at = at.unwrap_or_else(|| self.begun.map_or(0., |b| b.0.elapsed().as_secs_f64()));
        section.add(took, parts);
        if self.usual > 0. && took > self.usual * 3. && took > 0.005 {
            section.slow(Slow { at, took, parts })
        }
        self.usual = if self.usual == 0. {
            took
        } else {
            self.usual * 0.98 + took.min(self.usual * 3.) * 0.02
        }
    }

    pub fn key(&mut self, late: f64) {
        if let Some(s) = &mut self.section {
            s.keys = (s.keys.0 + late, s.keys.1 + 1, s.keys.2.max(late))
        }
    }

    /// Ends the section and writes its report on the side, the newest at the top.
    pub fn close(&mut self, file: PathBuf) -> Option<std::thread::JoinHandle<()>> {
        let mut section = self.section.take()?;
        if let Some((from, used)) = self.begun.take() {
            section.cpu = (cpu_time() - used, from.elapsed().as_secs_f64())
        }
        let order = self.order.clone();
        Some(std::thread::spawn(move || {
            let Some(report) = section.report() else { return };
            let _one = order.lock();
            let old = std::fs::read_to_string(&file).unwrap_or_default();
            let _ = std::fs::write(&file, join(&report.join("\n"), &old));
        }))
    }
}

/// The new report above the old ones, without the oldest when it gets long.
pub fn join(new: &str, old: &str) -> String {
    let mut all = format!("{new}\n{old}");
    if all.len() > FILE {
        let mut end = FILE;
        while !all.is_char_boundary(end) {
            end -= 1
        }
        // whole reports only
        if let Some(cut) = all[..end].rfind("\n## ") {
            all.truncate(cut + 1)
        }
    }
    all
}

pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(0, |n| n.get())
}

/// What the processor is called.
pub fn processor() -> String {
    #[cfg(target_arch = "x86_64")]
    #[allow(unused_unsafe)]
    unsafe {
        use std::arch::x86_64::__cpuid;
        if __cpuid(0x8000_0000).eax >= 0x8000_0004 {
            let mut name = vec![];
            for leaf in 0x8000_0002u32..=0x8000_0004 {
                let r = __cpuid(leaf);
                for part in [r.eax, r.ebx, r.ecx, r.edx] {
                    name.extend(part.to_le_bytes())
                }
            }
            let name = String::from_utf8_lossy(&name).replace('\0', "");
            return name.split_whitespace().collect::<Vec<_>>().join(" ");
        }
    }
    "Unknown processor".into()
}

/// How long all cores together worked for the game so far, in seconds.
fn cpu_time() -> f64 {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::{
            Foundation::FILETIME,
            System::Threading::{GetCurrentProcess, GetProcessTimes},
        };
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut made, mut left, mut system, mut own) = (zero, zero, zero, zero);
        if GetProcessTimes(GetCurrentProcess(), &mut made, &mut left, &mut system, &mut own) != 0 {
            let time = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7;
            return time(system) + time(own);
        }
    }
    #[cfg(target_os = "linux")]
    if let Ok(s) = std::fs::read_to_string("/proc/self/stat") {
        let after: Vec<&str> = s.rsplit(')').next().unwrap_or("").split_whitespace().collect();
        let ticks = |i: usize| after.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.);
        return (ticks(11) + ticks(12)) / 100.;
    }
    0.
}

/// The date and time on this PC.
pub fn date() -> String {
    #[cfg(windows)]
    unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
        return format!(
            "{}-{:02}-{:02} {:02}:{:02}",
            t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute
        );
    }
    #[cfg(not(windows))]
    String::new()
}

/// Only the day.
pub fn today() -> String {
    date()
        .split(' ')
        .next()
        .filter(|d| !d.is_empty())
        .unwrap_or("today")
        .into()
}

/// Times the graphics card itself, when it can do that.
pub struct Watch {
    set: wgpu::QuerySet,
    ticks: wgpu::Buffer,
    /// Buffers to read from; each is busy until its answer is in.
    read: Vec<(wgpu::Buffer, Arc<std::sync::atomic::AtomicU8>)>,
    /// Seconds in one tick.
    tick: f64,
}

const FREE: u8 = 0;
const BUSY: u8 = 1;
const READY: u8 = 2;

impl Watch {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Watch> {
        if !device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return None;
        }
        let buffer = |usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        use wgpu::BufferUsages as U;
        Some(Watch {
            set: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: None,
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            ticks: buffer(U::QUERY_RESOLVE | U::COPY_SRC),
            read: (0..4)
                .map(|_| (buffer(U::MAP_READ | U::COPY_DST), Default::default()))
                .collect(),
            tick: queue.get_timestamp_period() as f64 / 1e9,
        })
    }

    pub fn writes(&self) -> wgpu::RenderPassTimestampWrites<'_> {
        wgpu::RenderPassTimestampWrites {
            query_set: &self.set,
            beginning_of_pass_write_index: Some(0),
            end_of_pass_write_index: Some(1),
        }
    }

    /// Asks for the times of this frame, if there is a buffer free for them.
    pub fn ask(&self, enc: &mut wgpu::CommandEncoder) -> Option<usize> {
        use std::sync::atomic::Ordering::Relaxed;
        let i = self.read.iter().position(|x| x.1.load(Relaxed) == FREE)?;
        enc.resolve_query_set(&self.set, 0..2, &self.ticks, 0);
        enc.copy_buffer_to_buffer(&self.ticks, 0, &self.read[i].0, 0, 16);
        Some(i)
    }

    pub fn sent(&self, i: usize) {
        use std::sync::atomic::Ordering::*;
        let state = self.read[i].1.clone();
        state.store(BUSY, Release);
        self.read[i].0.slice(..).map_async(wgpu::MapMode::Read, move |ok| {
            state.store(if ok.is_ok() { READY } else { FREE }, Release)
        })
    }

    /// How long the card took for a frame a moment ago, in seconds.
    pub fn answer(&self) -> Option<f64> {
        use std::sync::atomic::Ordering::*;
        let (buffer, state) = self.read.iter().find(|x| x.1.load(Acquire) == READY)?;
        let took = {
            let bytes = buffer.slice(..).get_mapped_range();
            let at = |i: usize| u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
            at(8).saturating_sub(at(0)) as f64 * self.tick
        };
        buffer.unmap();
        state.store(FREE, Release);
        (took > 0. && took < 1.).then_some(took)
    }
}

/// How long the parts of a frame took, measured by the main loop.
pub fn between(from: Instant, to: Instant) -> f64 {
    to.checked_duration_since(from).unwrap_or(Duration::ZERO).as_secs_f64()
}
