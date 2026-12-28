//! Sound, and the clock everything else follows. The song is mixed right in the sound card's own callback, so what you hear and what you see come from one place.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use parking_lot::Mutex;
use std::{
    io::Cursor,
    sync::Arc,
    time::{Duration, Instant},
};

pub struct Pcm {
    pub rate: f64,
    pub data: Vec<[f32; 2]>,
}

impl Pcm {
    pub fn seconds(&self) -> f64 {
        self.data.len() as f64 / self.rate
    }
}

/// Opus songs. The container is simple enough to read right here.
fn decode_opus(b: &[u8]) -> Result<Pcm, String> {
    let (mut at, mut packets, mut cur): (usize, Vec<Vec<u8>>, Vec<u8>) = (0, vec![], vec![]);
    let mut last = 0u64;
    let mut serial = None;
    while at + 27 <= b.len() && &b[at..at + 4] == b"OggS" {
        let n = b[at + 26] as usize;
        if at + 27 + n > b.len() {
            break;
        }
        let own = &b[at + 14..at + 18];
        let mine = *serial.get_or_insert(own) == own;
        let g = u64::from_le_bytes(b[at + 6..at + 14].try_into().unwrap());
        let lace = &b[at + 27..at + 27 + n];
        let mut p = at + 27 + n;
        for &l in lace {
            let e = (p + l as usize).min(b.len());
            if mine {
                cur.extend(&b[p..e]);
                if l < 255 {
                    packets.push(std::mem::take(&mut cur))
                }
            }
            p = e
        }
        if mine && g != u64::MAX {
            last = last.max(g)
        }
        at = p
    }
    let head = packets
        .first()
        .filter(|h| h.starts_with(b"OpusHead") && h.len() >= 19)
        .ok_or("Unknown audio")?;
    if head[18] != 0 {
        return Err("Surround Opus is not supported".into());
    }
    let skip = u16::from_le_bytes([head[10], head[11]]) as usize;
    let gain = 10f32.powf(i16::from_le_bytes([head[16], head[17]]) as f32 / 256. / 20.);
    let mut d = opus_pure::OpusDecoder::new(48000, 2).map_err(|e| e.to_string())?;
    let mut out = vec![0f32; 5760 * 2];
    let mut data: Vec<[f32; 2]> = Vec::with_capacity(last as usize + 5760);
    for p in packets.iter().skip(2) {
        if p.is_empty() {
            continue;
        }
        match d.decode(p, 5760, &mut out) {
            Ok(n) => data.extend(out[..n * 2].chunks_exact(2).map(|x| [x[0] * gain, x[1] * gain])),
            Err(_) => data.extend(std::iter::repeat([0.; 2]).take(960)),
        }
    }
    if last > 0 {
        data.truncate(last as usize)
    }
    data.drain(..skip.min(data.len()));
    if data.is_empty() {
        return Err("No sound in that file".into());
    }
    Ok(Pcm { rate: 48000., data })
}

/// The song at another speed and its normal pitch. It is cut into short overlapping slices that are laid closer together or further apart; each is nudged a few ms to join smoothly.
pub fn stretch(s: &Pcm, rate: f64) -> Pcm {
    let n = s.data.len() as i64;
    let h = (s.rate / 100.).round() as i64;
    let w = h * 2;
    let far = (s.rate / 250.).round() as i64;
    let out = (n as f64 / rate).ceil() as i64;
    let mut o = vec![[0f32; 2]; out as usize];
    let win: Vec<f32> = (0..w)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * (i as f32 + 0.5) / w as f32).cos())
        .collect();
    let mono: Vec<f32> = s.data.iter().map(|x| x[0] + x[1]).collect();
    let at = |i: i64| if i >= 0 && i < n { mono[i as usize] } else { 0. };
    let fits = |a: i64, b: i64, step: i64| {
        let (mut xy, mut yy) = (0f32, 1e-9f32);
        let mut i = 0;
        while i < w {
            let (p, q) = (at(a + i), at(b + i));
            xy += p * q;
            yy += q * q;
            i += step
        }
        xy / yy.sqrt()
    };
    let mut prev: Option<i64> = None;
    let mut m = -1;
    while m * h < out {
        let ideal = ((m + 1) as f64 * h as f64 * rate).round() as i64 - h;
        let mut pick = ideal;
        if let Some(p) = prev {
            let want = p + h;
            let (mut best, mut d0) = (-1e9f32, 0);
            let mut d = -far;
            while d <= far {
                let mut v = fits(want, ideal + d, 12);
                v -= v.abs() * 0.3 * d.abs() as f32 / far as f32;
                if v > best {
                    best = v;
                    d0 = d
                }
                d += 8
            }
            best = -1e9;
            let mut d1 = d0;
            for d in (d0 - 7).max(-far)..=(d0 + 7).min(far) {
                let v = fits(want, ideal + d, 5);
                if v > best {
                    best = v;
                    d1 = d
                }
            }
            pick = ideal + d1
        }
        let q = m * h;
        for i in 0i64.max(-q).max(-pick)..w.min(out - q).min(n - pick) {
            let (a, b) = ((q + i) as usize, (pick + i) as usize);
            for c in 0..2 {
                o[a][c] += s.data[b][c] * win[i as usize]
            }
        }
        prev = Some(pick);
        m += 1
    }
    Pcm { rate: s.rate, data: o }
}

pub fn decode(bytes: Vec<u8>) -> Result<Pcm, String> {
    if bytes.starts_with(b"OggS") && bytes.get(28..36) == Some(b"OpusHead") {
        return decode_opus(&bytes);
    }
    use symphonia::core::{
        audio::SampleBuffer,
        codecs::{DecoderOptions, CODEC_TYPE_NULL},
        errors::Error,
        formats::FormatOptions,
        io::MediaSourceStream,
        probe::Hint,
    };
    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut f = symphonia::default::get_probe()
        .format(
            &Hint::new(),
            mss,
            &FormatOptions {
                enable_gapless: true,
                ..Default::default()
            },
            &Default::default(),
        )
        .map_err(|e| format!("Unknown audio: {e}"))?
        .format;
    let tr = f
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or("No sound in that file")?;
    let id = tr.id;
    let mut rate = tr.codec_params.sample_rate.unwrap_or(44100) as f64;
    let mut dec = symphonia::default::get_codecs()
        .make(&tr.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Unknown audio: {e}"))?;
    let mut data = Vec::with_capacity(tr.codec_params.n_frames.unwrap_or(0) as usize);
    let mut buf: Option<SampleBuffer<f32>> = None;
    loop {
        let p = match f.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if p.track_id() != id {
            continue;
        }
        match dec.decode(&p) {
            Ok(a) => {
                let s = *a.spec();
                rate = s.rate as f64;
                let ch = s.channels.count();
                if buf.as_ref().map_or(true, |b| b.capacity() < a.capacity() * ch) {
                    buf = Some(SampleBuffer::new(a.capacity() as u64, s))
                }
                let b = buf.as_mut().unwrap();
                b.copy_interleaved_ref(a);
                data.extend(
                    b.samples()
                        .chunks_exact(ch)
                        .map(|x| [x[0], x[if ch > 1 { 1 } else { 0 }]]),
                )
            }
            Err(Error::DecodeError(_)) => continue,
            Err(_) => break,
        }
    }
    if data.is_empty() {
        return Err("No sound in that file".into());
    }
    Ok(Pcm { rate, data })
}

struct Anchor {
    heard: Instant,
    pos: f64,
    speed: f64,
    serial: u64,
} // the moment a spot in the song reaches your ears
struct Mix {
    song: Option<Arc<Pcm>>,
    pos: f64,
    speed: f64,
    gain: f32,
    want: f32,
    step: f32,
    vol: f32,
    on: bool,
    serial: u64,
    anchor: Option<Anchor>,
    delay: f64,
    block: usize,
    quiet: f64,
    extra: Vec<(Arc<Pcm>, f64)>,
    clicks: Vec<(f64, u8)>,
    sounds: Vec<Arc<Pcm>>,
}

pub struct Audio {
    mix: Arc<Mutex<Mix>>,
    _stream: Option<cpal::Stream>,
    pub device: String,
    pub rate: u32,
    off: Option<f64>,
    seen: Option<Instant>,
    settle: Instant,
    zero: Instant,
    serial: u64,
}

impl Audio {
    pub fn new(vol: f32) -> Audio {
        let mix = Arc::new(Mutex::new(Mix {
            song: None,
            pos: 0.,
            speed: 1.,
            gain: 0.,
            want: 1.,
            step: 0.0002,
            vol,
            on: false,
            serial: 0,
            anchor: None,
            delay: 0.,
            block: 0,
            quiet: 0.,
            extra: vec![],
            clicks: vec![],
            sounds: [1800., 1050., 700.]
                .iter()
                .map(|hz| {
                    Arc::new(Pcm {
                        rate: 48000.,
                        data: (0..1440)
                            .map(|i| {
                                let v = (i as f64 / 48000. * std::f64::consts::TAU * hz).sin() as f32
                                    * (-(i as f32) / 240.).exp()
                                    * 0.5;
                                [v, v]
                            })
                            .collect(),
                    })
                })
                .collect(),
        }));
        let now = Instant::now();
        let mut a = Audio {
            mix: mix.clone(),
            _stream: None,
            device: "No sound device".into(),
            rate: 48000,
            off: None,
            seen: None,
            settle: now,
            zero: now,
            serial: 0,
        };
        if !a.connect(&mix) {
            a.device = "No sound device".into();
            std::thread::spawn(move || {
                let mut next = Instant::now();
                let mut out = vec![0f32; 960];
                loop {
                    fill(&mix, &mut out, 2, 48000., next, Duration::from_millis(10));
                    next += Duration::from_millis(10);
                    std::thread::sleep(next.saturating_duration_since(Instant::now()))
                }
            });
        }
        a
    }

    fn connect(&mut self, mix: &Arc<Mutex<Mix>>) -> bool {
        let a = self;
        let own = mix.clone();
        let host = cpal::default_host();
        let Some(d) = host.default_output_device() else {
            return false;
        };
        let Ok(c) = d.default_output_config() else { return false };
        a.device = d.name().unwrap_or("Sound device".into());
        a.rate = c.sample_rate().0;
        let (ch, rate) = (c.channels() as usize, c.sample_rate().0 as f64);
        let conf: cpal::StreamConfig = c.config();
        // 32-bit float is what Windows mixes in; anything else goes through the same path
        let s = d.build_output_stream(
            &conf,
            move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
                let t = info.timestamp();
                fill(
                    &own,
                    out,
                    ch,
                    rate,
                    Instant::now(),
                    t.playback.duration_since(&t.callback).unwrap_or_default(),
                )
            },
            |e| eprintln!("sound: {e}"),
            None,
        );
        if let Ok(s) = s {
            if s.play().is_ok() {
                a._stream = Some(s);
                return true;
            }
        }
        false
    }

    pub fn volume(&self, v: f32) {
        self.mix.lock().vol = v
    }

    /// Starts at a spot in the song. A negative spot is quiet lead-in, and nothing is heard before `quiet`.
    pub fn play(&mut self, song: Arc<Pcm>, at: f64, speed: f64, fade: f32, quiet: f64) {
        let mut m = self.mix.lock();
        m.quiet = quiet * song.rate;
        m.pos = at * song.rate;
        m.song = Some(song);
        m.speed = speed;
        m.on = true;
        m.serial += 1;
        m.anchor = None;
        m.gain = if fade > 0. { 0. } else { 1. };
        m.want = 1.;
        m.step = 1. / (fade.max(0.005) * self.rate as f32);
        self.serial = m.serial;
        drop(m);
        self.off = None;
        self.settle = Instant::now() + Duration::from_millis(1500)
    }

    pub fn stop(&mut self) {
        let mut m = self.mix.lock();
        m.on = false;
        m.anchor = None;
        m.clicks.clear();
        m.extra.clear();
        drop(m);
        self.off = None
    }

    /// Moments in the song that should click, for the song editor. They land on the exact sample.
    pub fn clicks(&self, l: &[(f64, u8)]) {
        let mut m = self.mix.lock();
        let r = m.song.as_ref().map_or(48000., |s| s.rate);
        m.clicks = l.iter().map(|x| (x.0 * r, x.1)).collect()
    }

    /// A short sound on top of the song, for skins that have hit sounds.
    pub fn blip(&self, s: &Arc<Pcm>) {
        let mut m = self.mix.lock();
        if m.extra.len() < 24 {
            m.extra.push((s.clone(), 0.))
        }
    }

    pub fn playing(&self) -> bool {
        self.mix.lock().on
    }

    /// Sound delay and block size, for the readout.
    pub fn delay(&self) -> (f64, usize) {
        let m = self.mix.lock();
        (m.delay, m.block)
    }

    /// Keeps a steady line between the computer's clock and the sound card's.
    pub fn sync(&mut self) {
        let m = self.mix.lock();
        let Some(a) = &m.anchor else { return };
        if a.serial != self.serial || self.seen == Some(a.heard) {
            return;
        }
        let o = a.heard.duration_since(self.zero).as_secs_f64() - a.pos / a.speed;
        self.seen = Some(a.heard);
        self.off = Some(match self.off {
            Some(x) if (o - x).abs() < 0.04 => x + (o - x) * if Instant::now() < self.settle { 0.08 } else { 0.01 },
            _ => o,
        })
    }

    /// Where the song is, as heard, at a given moment.
    pub fn at(&self, t: Instant, speed: f64) -> Option<f64> {
        self.off
            .map(|o| (t.saturating_duration_since(self.zero).as_secs_f64() - o) * speed)
    }
}

fn fill(mix: &Mutex<Mix>, out: &mut [f32], ch: usize, rate: f64, now: Instant, wait: Duration) {
    let mut m = mix.lock();
    let frames = out.len() / ch.max(1);
    m.delay = m.delay * 0.95 + wait.as_secs_f64() * 0.05;
    m.block = frames;
    out.fill(0.);
    if !m.on {
        return;
    }
    let Some(song) = m.song.clone() else { return };
    m.anchor = Some(Anchor {
        heard: now + wait,
        pos: m.pos / song.rate,
        speed: m.speed,
        serial: m.serial,
    });
    let (step, n, vol) = (song.rate / rate * m.speed, song.data.len(), m.vol * m.vol);
    if !m.clicks.is_empty() {
        let (a, b) = (m.pos, m.pos + step * frames as f64);
        let l: Vec<(f64, u8)> = {
            let i = m.clicks.partition_point(|x| x.0 < a);
            m.clicks[i..].iter().take_while(|x| x.0 < b).copied().collect()
        };
        for (p, k) in l {
            if let Some(s) = m.sounds.get(k as usize).cloned() {
                let wait = (p - a) / step;
                let go = s.rate / rate;
                m.extra.push((s, -wait * go))
            }
        }
    }
    if !m.extra.is_empty() {
        for (s, at) in &mut m.extra {
            let go = s.rate / rate;
            for f in out.chunks_exact_mut(ch) {
                if *at < 0. {
                    *at += go;
                    continue;
                }
                let i = *at as usize;
                if i >= s.data.len() {
                    break;
                }
                for k in 0..2.min(ch) {
                    f[k] += s.data[i][k] * vol
                }
                *at += go
            }
        }
        m.extra.retain(|x| x.1 < x.0.data.len() as f64)
    }
    for f in out.chunks_exact_mut(ch) {
        let p = m.pos;
        m.pos += step;
        if m.gain < m.want {
            m.gain = (m.gain + m.step).min(m.want)
        }
        if p < 0. || p < m.quiet {
            continue;
        }
        let i = p as usize;
        if i + 2 >= n {
            continue;
        }
        // four-point curve, so other rates stay clean
        let x = (p - i as f64) as f32;
        let g = m.gain * vol;
        let (a, b, c, d) = (
            song.data[i.saturating_sub(1)],
            song.data[i],
            song.data[i + 1],
            song.data[i + 2],
        );
        for k in 0..2.min(ch) {
            let (p0, p1, p2, p3) = (a[k], b[k], c[k], d[k]);
            f[k] = (p1 + 0.5 * x * (p2 - p0 + x * (2. * p0 - 5. * p1 + 4. * p2 - p3 + x * (3. * (p1 - p2) + p3 - p0))))
                * g
                + if ch > 1 { f[k] } else { 0. }
        }
        if ch == 1 {
            f[0] = f[0] * 0.5 + b[1] * 0.5 * g
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plays_at_the_right_speed_and_keeps_time() {
        let pcm = Arc::new(Pcm {
            rate: 44100.,
            data: (0..44100 * 4)
                .map(|i| {
                    let v = (i as f64 / 44100. * 440. * std::f64::consts::TAU).sin() as f32;
                    [v, v]
                })
                .collect(),
        });
        for speed in [0.5, 1., 1.45, 2.] {
            let m = Mutex::new(Mix {
                song: Some(pcm.clone()),
                pos: -44100. * 0.1 * speed,
                speed,
                gain: 1.,
                want: 1.,
                step: 1.,
                vol: 1.,
                on: true,
                serial: 1,
                anchor: None,
                delay: 0.,
                block: 0,
                quiet: 0.,
                extra: vec![],
                clicks: vec![],
                sounds: vec![],
            });
            let mut all = vec![];
            let t = Instant::now();
            let mut anchors = vec![];
            for i in 0..100 {
                let mut b = vec![0f32; 960];
                fill(
                    &m,
                    &mut b,
                    2,
                    48000.,
                    t + Duration::from_millis(10 * i),
                    Duration::from_millis(20),
                );
                all.extend(b.iter().step_by(2).copied());
                let a = m
                    .lock()
                    .anchor
                    .as_ref()
                    .map(|a| (a.heard.duration_since(t).as_secs_f64(), a.pos))
                    .unwrap();
                anchors.push(a)
            }
            assert!(all[..4700].iter().all(|x| *x == 0.), "lead-in is silent");
            let c = all[9600..].windows(2).filter(|w| w[0] < 0. && w[1] >= 0.).count() as f64
                / ((all.len() - 9600) as f64 / 48000.);
            assert!((c - 440. * speed).abs() < 3., "{speed}: {c} Hz");
            assert!(all.iter().all(|x| x.abs() < 1.05));
            for (heard, pos) in anchors {
                assert!((pos - ((heard - 0.02) - 0.1) * speed).abs() < 1e-6, "clock")
            }
        }
    }
}
