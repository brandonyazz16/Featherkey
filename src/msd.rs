//! Etterna's difficulty rating (MSD) for 4K, rewritten in Rust from MinaCalc 527 (etternagame/etterna, MIT license).
//! Every step, constant and rounding is the same as theirs, odd ones included, so the numbers come out the same.
//! What their calculator works out but never uses for 4K is left out.
#![allow(clippy::excessive_precision)]
use crate::chart::Note;

const FINAL: f32 = 3.632 * 1.06;
const EMPTY: f32 = 5000.;
const LONG_AGO: f32 = -5.;
const MOST_ROWS: usize = 50;

fn mx(a: f32, b: f32) -> f32 {
    if a < b {
        b
    } else {
        a
    }
}

fn mn(a: f32, b: f32) -> f32 {
    if b < a {
        b
    } else {
        a
    }
}

fn ms_from(now: f32, last: f32) -> f32 {
    (now - last) * 1000.
}

fn scaled(ms: f32) -> f32 {
    1000. / ms * FINAL
}

fn blend(a: f32, b: f32, x: f32, y: f32) -> f32 {
    (x * a + ((y - x) * b)) / y
}

fn low_by_high(a: f32, b: f32) -> f32 {
    if b > a {
        a / b
    } else {
        b / a
    }
}

/// Their quick square root, which is a little off on purpose.
fn root(v: f32) -> f32 {
    if v == 0. {
        return 0.;
    }

    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::*;
        unsafe {
            let i = _mm_set_ss(v);
            return _mm_cvtss_f32(_mm_mul_ss(i, _mm_rsqrt_ss(i)));
        }
    }

    #[allow(unreachable_code)]
    v.sqrt()
}

/// Their quick power, done on the upper half of the bits.
fn power(a: f64, b: f64) -> f32 {
    let hi = (a.to_bits() >> 32) as u32 as i32;
    let hi = (b * (hi as f64 - 1072632447.) + 1072632447.) as i32;
    f64::from_bits((hi as u32 as u64) << 32) as f32
}

fn mean(l: &[f32]) -> f32 {
    l.iter().fold(0f32, |a, x| a + x) / l.len() as f32
}

fn spread(l: &[f32]) -> f32 {
    let m = mean(l);
    root(l.iter().fold(0f32, |a, x| a + (x - m) * (x - m)) / l.len() as f32) / m
}

/// The last six values.
#[derive(Clone, Copy, Default)]
struct Last([f32; 6]);

impl Last {
    fn push(&mut self, v: f32) {
        self.0.copy_within(1.., 0);
        self.0[5] = v
    }

    fn now(&self) -> f32 {
        self.0[5]
    }

    fn total(&self, w: usize) -> f32 {
        self.0[6 - w..].iter().rev().fold(0., |a, x| a + x)
    }

    fn mean(&self, w: usize) -> f32 {
        self.total(w) / w as f32
    }

    fn max(&self, w: usize) -> f32 {
        self.0[6 - w..].iter().rev().fold(0., |a, &x| if x > a { x } else { a })
    }

    fn min(&self, w: usize) -> f32 {
        self.0[6 - w..]
            .iter()
            .rev()
            .fold(self.0[5], |a, &x| if x < a { x } else { a })
    }

    fn spread(&self, w: usize) -> f32 {
        let m = self.mean(w);
        root(self.0[6 - w..].iter().rev().fold(0f32, |a, x| a + (x - m) * (x - m)) / w as f32) / m
    }

    fn shorter(&mut self, by: f32, limit: f32) -> bool {
        self.0[4] /= by;
        let o = self.spread(3);
        self.0[4] *= by;
        o < limit
    }

    fn longer(&mut self, by: f32, limit: f32) -> bool {
        self.0[4] *= by;
        let o = self.spread(3);
        self.0[4] /= by;
        o < limit
    }

    fn roll(&mut self, by: f32, limit: f32) -> bool {
        if self.0[4] - self.0[5] > 0.1 {
            self.shorter(by, limit)
        } else {
            self.longer(by, limit)
        }
    }
}

#[derive(Clone, Copy)]
struct Row {
    t: f32,
    notes: u8,
}

/// Pattern adjustments that end up in the rating.
#[derive(Clone, Copy, PartialEq)]
enum P {
    Stream,
    Js,
    Hs,
    Cj,
    CjDense,
    Flam,
    Thing,
    Thing2,
    OldJump,
    Ohj,
    Balance,
    Roll,
    RollJs,
    Trill,
    VTrill,
    Chaos,
    WideBalance,
    WideRoll,
    WideTrill,
    WideJj,
    Mini,
    OldAnchor,
    OldOhj,
    OldRoll,
    WideAnchor,
}

const PATTERNS: usize = 25;
const BOTH: usize = 9;
const SMOOTHED: usize = 24; // the first 9 are for both hands together, the last one is not smoothed
#[derive(Clone, Copy, PartialEq)]
enum Col {
    Left,
    Right,
    Jump,
    None,
}

#[derive(Clone, Copy, PartialEq)]
enum Base {
    LeftRight,
    RightLeft,
    JumpSingle,
    SingleSingle,
    SingleJump,
    JumpJump,
    None,
}

impl Base {
    fn cc(self) -> bool {
        matches!(self, Base::LeftRight | Base::RightLeft)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Meta {
    Roll,
    Turn,
    Acca,
    Jumps,
    JumpsBack,
    Odd,
    Odder,
    Oddest,
    None,
}

// ---- both hands together

#[derive(Default)]
struct Interval {
    taps: i32,
    chords: i32,
    size: [i32; 4],
    mixed: i32,
    singles: i32,
    not_jacks: i32,
    jacks: i32,
    jacks_cj: i32,
    not_js: i32,
    not_hs: i32,
    dunk: bool,
    kinds: [u8; 3],
    num: i32,
    vibro: bool,
}

#[derive(Default)]
struct Flam {
    seen: u8,
    size: usize,
    on: bool,
    ms: [f32; 3],
    count: usize,
    parts: [f32; 4],
    fifth: bool,
}

impl Flam {
    fn length(&self) -> f32 {
        match self.size {
            2 => self.ms[0],
            3 => self.ms[0] + self.ms[1],
            _ => self.ms[0] + self.ms[1] + self.ms[2],
        }
    }

    fn grow(&mut self, ms: f32, n: u8) {
        if self.size == 4 {
            return;
        }
        self.seen |= n;
        self.ms[self.size - 1] = ms;
        self.size += 1
    }

    fn start(&mut self, ms: f32, n: u8) {
        self.on = true;
        self.seen = 0;
        self.grow(ms, n)
    }

    fn finish(&mut self) {
        if self.count < 4 {
            let mut d = self.length() / 35.;
            d /= self.size as f32 / 0.001;
            self.parts[self.count] = root(d.clamp(0., 1.));
            self.count += 1
        } else {
            self.fifth = true
        }
        self.on = false;
        self.size = 1
    }

    fn row(&mut self, ms: f32, n: u8) {
        if self.fifth {
            return;
        }
        if !self.on {
            if ms <= 17.5 {
                self.start(ms, n)
            }
            return;
        }
        if ms > 35. || self.length() + ms > 35. {
            self.finish()
        } else if self.seen & n == 0 {
            self.grow(ms, n)
        } else {
            self.finish();
            self.start(ms, n)
        }
    }

    fn end(&mut self) -> f32 {
        if self.parts[0] == 1. {
            return 1.;
        }
        let v = self.parts.iter().fold(1f32, |a, x| a + x) / 5.;
        self.fifth = false;
        self.count = 0;
        self.parts = [1.; 4];
        (0.5 + v).clamp(0.3, 1.)
    }
}

/// A jump on one side, then steps across to a jump on the other.
struct Slip {
    second: bool,
    first: u8,
    on: bool,
    step: usize,
    count: usize,
    parts: [f32; 4],
}

impl Slip {
    fn new(second: bool) -> Slip {
        Slip {
            second,
            first: 0,
            on: false,
            step: 0,
            count: 0,
            parts: [1.; 4],
        }
    }

    fn fits(&self, n: u8) -> bool {
        if self.second {
            let a = self.first == 3;
            match self.step {
                1 => n == if a { 4 } else { 2 },
                2 => n == if a { 10 } else { 5 },
                3 => n == if a { 1 } else { 8 },
                _ => n == if a { 12 } else { 3 },
            }
        } else {
            let a = self.first == 3 || self.first == 7;
            match self.step {
                1 => n == if a { 8 } else { 1 },
                2 => n == 6,
                3 => n == if a { 1 } else { 8 },
                _ => {
                    if a {
                        n == 12 || n == 14
                    } else {
                        n == 3 || n == 7
                    }
                }
            }
        }
    }

    fn start(&mut self, n: u8) {
        self.first = n;
        self.step = 1;
        self.on = true
    }

    fn row(&mut self, n: u8) {
        if n == 15 {
            self.on = false;
            return;
        }
        if !self.on {
            if n == 3 || n == 12 || (!self.second && (n == 7 || n == 14)) {
                self.start(n)
            }
            return;
        }
        if self.fits(n) {
            self.step += 1;
            if self.step == 5 {
                if self.count < 4 {
                    self.parts[self.count] = 0.2
                }
                self.count += 1;
                self.start(n)
            }
        } else {
            self.on = false
        }
    }

    fn end(&mut self) -> f32 {
        let v = (self.parts[0] + self.parts[1] + self.parts[2] + self.parts[3]) / 4.;
        self.count = 0;
        self.parts = [1.; 4];
        (0.05 + v).clamp(0.15, 1.)
    }
}

fn chord_stream(a: u8, b: u8, c: u8) -> bool {
    let one = |x: u8| x.count_ones() <= 1;
    if one(a) {
        if one(b) || !one(c) {
            return false;
        }
    } else if !one(b) || one(c) {
        return false;
    }
    !(a & b != 0 && b & c != 0)
}

fn vibro(v: f32, i: &Interval) -> f32 {
    if !i.vibro {
        return v;
    }
    match i.num {
        1 => v * 0.5,
        2 => v * 0.9,
        3 => v * 0.95,
        _ => v,
    }
}

fn together(itv: &[Vec<Row>], mods: &mut [Vec<f32>; PATTERNS]) {
    let mut i = Interval::default();
    let mut flam = Flam {
        size: 1,
        parts: [1.; 4],
        ..Flam::default()
    };
    let (mut s1, mut s2) = (Slip::new(false), Slip::new(true));
    let (mut time, mut count, mut notes, mut before) = (LONG_AGO, 0i32, 0u8, 0u8);
    let (mut js, mut hs, mut cj) = (0.6f32, 0.6f32, 0.6f32);
    for (n, rows) in itv.iter().enumerate() {
        for r in rows {
            let (c, m) = (r.notes.count_ones() as i32, r.notes);
            let ms = ms_from(r.t, time);
            i.taps += c;
            if c > 1 {
                i.chords += c
            }
            i.size[c as usize - 1] += c;
            if i.size[2] > 0 {
                i.mixed += i.size[1]
            }
            let shared = m & notes;
            i.jacks += shared.count_ones() as i32;
            if shared != 0 {
                i.jacks_cj += 1
            }
            if i.vibro {
                for k in 0..3 {
                    if i.kinds[k] == 0 {
                        i.kinds[k] = m;
                        i.num += 1;
                        if i.kinds[2] != 0 {
                            i.vibro = false
                        }
                        break;
                    }
                    if i.kinds[k] == m {
                        break;
                    }
                }
            }
            if chord_stream(m, notes, before) {
                i.not_jacks += 1
            }
            if ((c > 1 && count == 1) || (c == 1 && count > 1)) && shared == 0 {
                i.singles -= 3
            }
            if count == 1 && c == 1 {
                i.singles = i.singles.max(0) + 1;
                if i.singles > 3 {
                    i.not_js += i.singles;
                    i.not_hs += i.singles
                }
            } else if count > 1 && c > 1 {
                i.not_hs += c;
                i.not_js += c;
                if shared == 0 {
                    i.not_hs += 1;
                    i.not_js += 1
                }
            }
            if shared == 0 && c > 1 && count > 1 && notes & before == 0 {
                i.dunk = true
            }
            flam.row(ms, m);
            s1.row(m);
            s2.row(m);
            before = notes;
            notes = m;
            count = c;
            time = r.t;
        }
        let t = i.taps as f32;
        let mut set = |p: P, v: f32| mods[p as usize][n] = v;
        set(
            P::Stream,
            if i.taps < 2 {
                1.
            } else if i.size[0] == 0 {
                0.6
            } else {
                vibro(
                    root((i.size[0] as f32 + 1.) / (t - 1.) * 1.41 * (4. - i.jacks as f32).clamp(0.5, 1.))
                        .clamp(0.6, 1.),
                    &i,
                )
            },
        );
        set(
            P::Js,
            if i.taps == 0 {
                1.
            } else if i.size[1] == 0 {
                js = (js - 0.05).clamp(0.6, 1.1);
                js
            } else {
                let a = root((i.size[1] as f32 + 1.) / (t - 1.) * 2.714).clamp(0.6, 1.1);
                let b = (1.5 - i.not_js as f32 / t).clamp(0.9, 1.);
                let c = (1.35 - i.jacks as f32 / t).clamp(0.5, 1.);
                js = (a * b * c).clamp(0.6, 1.1);
                if i.dunk {
                    js *= 0.99
                }
                js
            },
        );
        set(
            P::Hs,
            if i.taps == 0 {
                1.
            } else if i.size[2] == 0 {
                hs = (hs - 0.05).clamp(0.6, 1.1);
                hs
            } else {
                let a = root(0.4 + ((i.size[2] + i.mixed) as f32 + 1.) / (t - 1.) * 5.571).clamp(0.6, 1.1);
                let b = (1.6 - i.not_hs as f32 / t).clamp(0.89, 1.);
                let c = (1.35 - i.jacks as f32 / t).clamp(0.5, 1.);
                hs = (a * b * c).clamp(0.6, 1.1);
                if i.dunk {
                    hs *= 0.99
                }
                hs
            },
        );
        set(
            P::Cj,
            if i.taps == 0 {
                1.
            } else if i.chords == 0 {
                cj = (cj - 0.1).clamp(0.6, 1.);
                cj
            } else {
                let a = root((i.chords as f32 + 1.) / (t - 1.) * 5.428).clamp(0.6, 1.);
                let b = (i.jacks_cj as f32 - 2.).clamp(0.625, 1.);
                let c = (1.2 - i.not_jacks as f32 / t).clamp(0.4, 1.);
                cj = vibro((a * b * c).clamp(0.6, 1.), &i);
                cj
            },
        );
        set(
            P::CjDense,
            if i.taps == 0 {
                1.
            } else {
                let q = |k: usize, by: f32| i.size[k] as f32 * by / t;
                (q(0, 1.) + q(1, 1.) + q(2, 0.95) + q(3, 0.75)).clamp(0.7, 1.)
            },
        );
        set(P::Flam, flam.end());
        set(P::Thing, s1.end());
        set(P::Thing2, s2.end());
        set(
            P::OldJump,
            if i.taps == 0 {
                1.
            } else {
                root(root(1. - i.size[1] as f32 / t / 6.)).clamp(0.6, 1.1)
            },
        );
        i = Interval {
            singles: i.singles,
            vibro: true,
            ..Interval::default()
        };
    }
}

// ---- one hand at a time

#[derive(Clone, Copy, PartialEq)]
enum State {
    Slow,
    Fast,
    On,
    New,
}

/// Taps in a row on one column. `jack` is the strict kind, the other one is an anchor.
#[derive(Clone, Copy)]
struct Finger {
    jack: bool,
    state: State,
    len: i32,
    ms: f32,
    max: f32,
    cap: f32,
    last: f32,
    start: f32,
}

impl Finger {
    fn new(jack: bool) -> Finger {
        Finger {
            jack,
            state: State::New,
            len: 1,
            ms: EMPTY,
            max: EMPTY,
            cap: EMPTY,
            last: LONG_AGO,
            start: LONG_AGO,
        }
    }

    fn tap(&mut self, now: f32) {
        self.ms = ms_from(now, self.last);
        let by = if self.jack { 1.9 } else { 2.34 };
        self.state = if self.ms > self.max + 10. {
            State::Slow
        } else if self.ms * by < self.max {
            State::Fast
        } else {
            State::On
        };
        if self.state == State::On {
            self.len += 1
        } else {
            self.start = self.last;
            self.len = 2
        }
        self.max = self.ms;
        self.last = now
    }

    fn jack_ms(&mut self) -> f32 {
        if self.len > 4 {
            return self.cap;
        }
        let total = ms_from(self.last, self.start);
        let len = (self.len - 1) as f32;
        let avg = total / len;
        let mut ms = (total + 30. + avg * 1.5) / len;
        if self.len == 2 {
            ms *= 1.1;
            ms = if ms < 180. { 180. } else { ms }
        }
        ms = if ms < 95. { 95. } else { ms };
        if ms.is_nan() {
            ms = self.max
        }
        if self.len == 4 {
            self.cap = ms
        }
        ms
    }
}

struct Hand {
    any: Last,
    cross: Last,
    same: [Last; 2],
    anchor: [Finger; 2],
    jack: [Finger; 2],
    seen: [i32; 2],
    longest: [Last; 2],
}

impl Hand {
    fn new() -> Hand {
        let e = Last([EMPTY; 6]);
        Hand {
            any: e,
            cross: e,
            same: [e; 2],
            anchor: [Finger::new(false); 2],
            jack: [Finger::new(true); 2],
            seen: [0; 2],
            longest: [Last::default(); 2],
        }
    }

    fn tap(&mut self, c: usize, t: f32) {
        self.anchor[c].tap(t);
        self.jack[c].tap(t);
        self.seen[c] = self.seen[c].max(self.anchor[c].len)
    }

    fn row(&mut self, ct: Col, t: f32, ms: f32) {
        if ct == Col::Jump {
            self.tap(0, t);
            self.tap(1, t);
            for c in 0..2 {
                self.same[c].push(self.anchor[c].ms)
            }
            let v = self.same_ms(ct, true);
            self.cross.push(v)
        } else {
            let c = ct as usize;
            let e = Last([EMPTY; 6]);
            if ms_from(t, self.anchor[c].last) > 1000. {
                self.anchor[c] = Finger::new(false);
                self.jack[c] = Finger::new(true);
                self.same[c] = e;
                self.cross = e;
                self.any = e
            }
            self.tap(c, t);
            if ms_from(t, self.anchor[1 - c].last) > 1000. {
                self.anchor[1 - c] = Finger::new(false);
                self.jack[1 - c] = Finger::new(true)
            }
            self.same[c].push(self.anchor[c].ms);
            self.cross.push(ms_from(t, self.anchor[1 - c].last))
        }
        self.any.push(ms)
    }

    fn same_ms(&self, ct: Col, lower: bool) -> f32 {
        let (a, b) = (self.same[0].now(), self.same[1].now());
        match ct {
            Col::Left => a,
            Col::Right => b,
            _ => {
                if lower {
                    if a < b {
                        a
                    } else {
                        b
                    }
                } else if a > b {
                    a
                } else {
                    b
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Did {
    OffOther,
    OffSame,
    Anchor,
    Jack,
    None,
}

/// One column holding a steady beat while the others run around it.
#[derive(Clone, Copy)]
struct Runner {
    col: Col,
    on: bool,
    last: Did,
    burst: bool,
    had_burst: bool,
    at: f32,
    start: f32,
    len: i32,
    off: i32,
    off_len: i32,
    off_same: i32,
    trill: i32,
    same_len: i32,
    jack: i32,
    anch: i32,
}

impl Runner {
    fn new(col: Col) -> Runner {
        Runner {
            col,
            on: false,
            last: Did::None,
            burst: false,
            had_burst: false,
            at: LONG_AGO,
            start: LONG_AGO,
            len: 0,
            off: 0,
            off_len: 0,
            off_same: 0,
            trill: 0,
            same_len: 0,
            jack: 0,
            anch: 0,
        }
    }

    fn add_off_same(&mut self) {
        self.off_same += 1;
        self.same_len += 1;
        self.off_len += 1;
        self.off += 1
    }

    fn too_far(&mut self) -> bool {
        if self.off_len <= 3 {
            return false;
        }
        if self.had_burst || self.off_len > 6 {
            return true;
        }
        self.burst = true;
        false
    }

    fn restart(&mut self, f: &Finger) {
        self.start = f.last - f.ms / 1000.;
        self.at = f.last;
        self.len = 2;
        self.burst = false;
        self.had_burst = false;
        self.off_same = 0;
        self.off = 0;
        self.off_len = 0;
        self.trill = 0;
        self.jack = 0;
        self.anch = 0;
        self.add_off_same()
    }

    fn other_hand(&mut self) {
        self.off_len += 1;
        self.off += 1;
        if self.too_far() {
            self.on = false
        } else {
            self.jack = 0
        }
        self.last = Did::OffOther
    }

    fn row(&mut self, ct: Col, bt: Base, mt: Meta, f: &Finger) {
        if mt == Meta::Roll && ct != self.col {
            if self.trill == 0 {
                self.trill += 1
            }
            self.trill += 1;
            if self.trill > 2 {
                self.on = false
            }
        }
        self.at = f.last;
        if self.at == LONG_AGO {
            let keep = self.same_len;
            *self = Runner::new(self.col);
            self.same_len = keep;
            return;
        }
        let own = if self.col == ct { Did::Anchor } else { Did::OffSame };
        let off = self.last == Did::OffOther;
        let did = match bt {
            Base::LeftRight | Base::RightLeft | Base::SingleSingle => own,
            Base::JumpSingle => {
                if off {
                    own
                } else {
                    Did::Jack
                }
            }
            Base::SingleJump | Base::JumpJump => {
                if off {
                    Did::Anchor
                } else {
                    Did::Jack
                }
            }
            Base::None => return,
        };
        if !self.on {
            if did == Did::Anchor && self.last == Did::OffSame {
                self.on = true;
                self.restart(f)
            }
        } else {
            match did {
                Did::OffSame => {
                    self.add_off_same();
                    if self.too_far() || self.same_len > 2 {
                        self.on = false
                    } else {
                        self.anch = 0;
                        self.jack = 0
                    }
                }
                Did::Anchor => {
                    if self.anch > 5 {
                        self.on = false
                    } else {
                        match f.state {
                            State::Slow | State::Fast => {
                                if self.last == Did::OffSame {
                                    self.restart(f)
                                } else {
                                    self.on = false
                                }
                            }
                            State::On => {
                                self.len += 1;
                                self.anch += 1;
                                self.off_len = 0;
                                self.same_len = 0
                            }
                            State::New => {}
                        }
                    }
                }
                _ => {
                    self.jack += 1;
                    if self.jack > 3 {
                        self.on = false
                    } else {
                        if self.burst {
                            self.burst = false;
                            self.had_burst = true
                        }
                        self.off_len = 0;
                        self.same_len = 0
                    }
                }
            }
        }
        self.last = did
    }

    fn hard(&self) -> f32 {
        if !self.on || self.len < 3 {
            return 1.;
        }
        let less = (self.len - 1) as f32;
        scaled((ms_from(self.at, self.start) / less) * (self.len as f32 / less)) * (1.06 * 1.06)
    }

    fn worth(&self) -> f32 {
        let p = if self.off - self.off_same <= 0 {
            0.
        } else {
            (self.off - self.off_same) as f32 / self.len as f32
        };
        self.hard() * (1.7 - p * 1.1).clamp(0.75, 1.)
    }
}

/// Both columns of a hand taking turns. The strict kind has other limits.
struct Trill {
    strict: bool,
    on: bool,
    bad: Last,
    taps_w: Last,
    found: [i32; 4],
    num: usize,
    len: i32,
    taps: i32,
    cv: f32,
}

impl Trill {
    fn new(strict: bool) -> Trill {
        Trill {
            strict,
            on: false,
            bad: Last::default(),
            taps_w: Last::default(),
            found: [0; 4],
            num: 0,
            len: 0,
            taps: 0,
            cv: 1.,
        }
    }

    fn reset(&mut self) {
        self.bad = Last::default();
        if !self.strict {
            self.taps_w = Last::default()
        }
        self.on = false;
        self.num = 0;
        self.len = 0;
        self.found = [0; 4];
        self.cv = 1.
    }

    fn finish(&mut self) {
        if !self.on || self.len == 0 {
            return;
        }
        if self.num < 4 {
            self.found[self.num] = self.len
        }
        self.on = false;
        self.len = 0;
        self.num += 1;
        self.cv = (self.cv + 1.) / 2.
    }

    fn row(&mut self, mt: Meta, any: &Last) {
        let (w, limit) = if self.strict { (2, 0.25) } else { (3, 0.5) };
        match mt {
            Meta::Roll => {
                self.cv = (self.cv + any.spread(w)) / 2.;
                if self.cv < limit {
                    let n = if self.on { 1 } else { 3 };
                    self.on = true;
                    self.len += n;
                    self.taps += n
                } else {
                    self.finish()
                }
            }
            Meta::Turn => {}
            _ => self.finish(),
        }
    }

    fn end(&mut self, h: &Taps) -> f32 {
        if self.len > 0 && self.num < 4 {
            self.found[self.num] = self.len;
            self.num += 1
        }
        self.taps_w.push(self.taps as f32);
        let (w, low, base, less) = if self.strict {
            (2, 0.25, 1.5, 0.2)
        } else {
            (3, 0.9, 1.35, 0.4)
        };
        let (all, own) = (h.all.total(w), self.taps_w.total(w));
        let v = if all == 0. || own == 0. || (self.strict && own < 8.) {
            1.
        } else if all == own {
            low
        } else {
            let q = if self.num == 0 {
                0.
            } else {
                let mut g = 0f32;
                for &x in &self.found {
                    if x != 0 {
                        g = x as f32 / h.all.now() - less
                    }
                }
                g.clamp(0.1, 1.)
            };
            self.bad.push(q);
            (base - self.bad.mean(w)).clamp(low, 1.)
        };
        self.found = [0; 4];
        self.num = 0;
        self.len = 0;
        self.taps = 0;
        v
    }
}

struct Taps {
    all: Last,
    col: [Last; 3],
}

/// Left and right taps that nearly land together.
struct Pairs {
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Pairs {
    fn row(&mut self, ct: Col, t: f32) {
        if self.left.len() >= MOST_ROWS || self.right.len() >= MOST_ROWS {
            return;
        }
        if ct != Col::Right {
            self.left.push(t)
        }
        if ct != Col::Left {
            self.right.push(t)
        }
    }

    fn rolls(&self) -> f32 {
        let (mut i, mut j, mut sum) = (0, 0, 0f32);
        while i < self.left.len() && j < self.right.len() {
            let (l, r) = (self.left[i], self.right[j]);
            let d = (l - r).abs();
            if d <= 0.0701 {
                i += 1;
                j += 1;
                let x = d / 0.0701;
                sum += 1. + (x / (x - 2.))
            } else if l > r {
                j += 1
            } else {
                i += 1
            }
        }
        sum
    }

    fn jacks(&self) -> f32 {
        let (mut i, mut j, mut now, mut top, mut going, mut fl, mut fr) = (0, 0, 0f32, 0f32, false, false, false);
        while i < self.left.len() && j < self.right.len() {
            let (l, r) = (self.left[i], self.right[j]);
            let d = (l - r).abs();
            if d < 0.065 {
                i += 1;
                j += 1;
                if !going {
                    now = 0.
                }
                let x = (d / 0.065).powf(6.);
                now += 1. + (x / (x - 2.));
                if now > top {
                    top = now
                }
                going = true
            } else if l > r {
                j += 1;
                if fr {
                    going = false
                }
                fr = true
            } else {
                i += 1;
                if fl {
                    going = false
                }
                fl = true
            }
        }
        top
    }
}

fn roll_mod(sum: f32, taps: f32, by: f32) -> f32 {
    if taps == 0. || sum == 0. || taps < 6. {
        1.
    } else {
        (0.1 + taps / ((sum * 2.) * by)).clamp(0.85, 1.)
    }
}

struct WideRoll {
    max: Last,
    adj: Last,
    passed: bool,
    run: i32,
    top: i32,
    x: f32,
    four: [f32; 4],
    seq: [f32; 3],
    cv: f32,
    v: f32,
}

impl WideRoll {
    fn new() -> WideRoll {
        WideRoll {
            max: Last::default(),
            adj: Last::default(),
            passed: false,
            run: 0,
            top: 0,
            x: 0.,
            four: [0.; 4],
            seq: [0.; 3],
            cv: 1.,
            v: 1.,
        }
    }

    fn even(&mut self, four: bool, by: f32) -> bool {
        if four {
            self.adj.push(self.four[1]);
            self.adj.push(self.four[2])
        } else {
            self.adj.push(self.seq[1])
        }
        if self.adj.spread(5) > 0.3 {
            return false;
        }
        self.x = if four { spread(&self.four) } else { spread(&self.seq) };
        if self.x < 0.12 {
            self.cv = (self.x + self.cv + self.x) / 3.;
            return true;
        }
        self.cv = (self.x + self.cv) / 2.;
        self.cv < 0.35 / by
    }

    fn finish(&mut self) {
        if self.run > 0 {
            self.top = self.top.max(self.run)
        }
        self.run = 0
    }

    fn count(&mut self, was: Meta) {
        if was == Meta::Odd {
            self.cv = (self.cv + self.x) / 2.
        } else if was == Meta::Odder {
            self.cv = (self.cv + self.x + self.x) / 3.
        }
        if !self.passed {
            return self.finish();
        }
        self.run += 1;
        if was == Meta::Odd {
            self.run += 1
        }
        if was == Meta::Odder {
            self.run += 2
        }
    }

    fn row(&mut self, bt: Base, mt: Meta, was: Meta, any: f32, same: f32) {
        self.seq = [
            self.seq[1],
            self.seq[2],
            if bt == Base::SingleSingle { same } else { any },
        ];
        if bt == Base::SingleJump || bt == Base::JumpSingle {
            return;
        }
        if bt == Base::JumpJump {
            if self.run > 0 {
                self.count(was)
            }
            return;
        }
        match mt {
            Meta::Acca | Meta::Odder | Meta::Oddest => self.finish(),
            Meta::Roll => {
                if self.seq[1] - self.seq[0] > 0.1 {
                    self.seq[1] /= 2.5;
                    self.passed = self.even(false, 1.);
                    self.seq[1] *= 2.5
                } else {
                    self.seq[0] /= 2.5;
                    self.seq[2] /= 2.5;
                    self.passed = self.even(false, 1.);
                    self.seq[0] *= 2.5;
                    self.seq[2] *= 2.5
                }
                self.count(was)
            }
            Meta::Turn => {
                self.seq[1] /= 2.5;
                self.passed = self.even(false, 1.25);
                self.seq[1] *= 2.5;
                self.count(was)
            }
            Meta::Jumps | Meta::JumpsBack => {
                self.four = [self.seq[2], self.seq[1], self.seq[0], any];
                for by in [2.5, 3.] {
                    self.four[1] /= by;
                    self.four[2] /= by;
                    self.even(true, 1.25);
                    self.four[1] *= by;
                    self.four[2] *= by;
                    if self.passed {
                        break;
                    }
                }
                self.count(was)
            }
            _ => {}
        }
    }

    fn end(&mut self, h: &Taps) -> f32 {
        self.top = self.top.max(self.run);
        self.max.push(self.top as f32);
        self.v = if h.all.now() == 0. || h.all.total(5) == 0. || self.max.total(5) == 0. {
            1.
        } else {
            (0.15 + root(self.v * (h.all.total(5) / self.max.total(5)))).clamp(0.25, 1.)
        };
        self.top = 0;
        self.v
    }
}

#[derive(Default)]
struct WideTrill {
    w: Last,
    n: i32,
    real: bool,
    passed: bool,
}

impl WideTrill {
    fn row(&mut self, bt: Base, mt: Meta, was: Meta, any: &mut Last) {
        if bt == Base::JumpJump || bt == Base::SingleJump {
            return;
        }
        let ok = match mt {
            Meta::Roll => any.roll(3., 0.05),
            Meta::Turn => any.shorter(3., 0.05),
            Meta::Acca => any.longer(3., 0.05),
            _ => {
                self.real = false;
                return;
            }
        };
        self.passed = ok;
        if !ok {
            self.real = false;
            return;
        }
        self.n += 1;
        if self.real {
            self.n += 1
        }
        if matches!(was, Meta::Acca | Meta::Turn | Meta::Roll) {
            self.n += 1;
            self.real = true
        }
    }

    fn end(&mut self, h: &Taps) -> f32 {
        self.w.push(self.n as f32);
        self.n = 0;
        let (a, b) = (h.all.total(3), self.w.total(3));
        if a == 0. || b == 0. || b < 20. {
            1.
        } else {
            (a / b * 0.75).clamp(0.25, 1.)
        }
    }
}

struct Mini {
    ms: [Last; 2],
    notes: [Last; 2],
    since: [i32; 2],
    off: i32,
    offs: Last,
    n: i32,
} // since[0] counts left taps since the last right one
impl Mini {
    fn new() -> Mini {
        Mini {
            ms: [Last([EMPTY; 6]); 2],
            notes: [Last::default(); 2],
            since: [0; 2],
            off: 0,
            offs: Last::default(),
            n: 0,
        }
    }

    fn check(&mut self, c: usize) {
        let m = &self.ms[c];
        if m.max(3) != EMPTY {
            let (now, last, before) = (m.0[5], m.0[4], m.0[3]);
            if last > 149.5 {
                return;
            }
            if last == m.min(3)
                && now > last * 1.3
                && before > last * 1.9
                && self.notes[1 - c].0[4] == 0.
                && self.offs.0[4] == 0.
            {
                self.n += 1
            }
        }
    }

    fn row(&mut self, ct: Col, ms: f32) {
        if ct == Col::Jump {
            for c in 0..2 {
                self.notes[c].push(self.since[c] as f32);
                self.since[c] = 0;
                self.ms[c].push(ms)
            }
            self.offs.push(self.off as f32);
            self.off = 0;
            self.check(0);
            self.check(1);
            return;
        }
        let c = ct as usize;
        if self.since[0] > 0 || self.since[1] > 0 {
            self.notes[1 - c].push(self.since[1 - c] as f32)
        }
        self.since[c] += 1;
        self.since[1 - c] = 0;
        self.ms[c].push(ms);
        self.offs.push(self.off as f32);
        self.off = 0;
        self.check(c)
    }
}

/// Fills one hand's patterns, its technical base and its jack speeds.
fn one_hand(
    itv: &[Vec<Row>],
    h: usize,
    nps: &[f32],
    mods: &mut [Vec<f32>; PATTERNS],
    tech: &mut [f32],
    jacks: &mut Vec<f32>,
    vt: &mut Trill,
    left_over: &mut [i32; 2],
) {
    let shift = h * 2;
    let mut taps = Taps {
        all: Last::default(),
        col: [Last::default(); 3],
    };
    let mut hand = Hand::new();
    let mut last_t = LONG_AGO;
    let (mut ct0, mut b1, mut b2, mut b3, mut m1) = (Col::None, Base::None, Base::None, Base::None, Meta::None);
    let mut run = [Runner::new(Col::Left), Runner::new(Col::Right)];
    for k in 0..2 {
        run[k].same_len = left_over[k]
    } // theirs forgets to clear this between hands
    let mut trill = Trill::new(false);
    vt.reset();
    let (mut ohj, mut ohj_top) = (0i32, 0i32);
    let (mut u, mut wot) = (Last::default(), Last::default());
    let mut wr = WideRoll::new();
    let mut wt = WideTrill::default();
    let mut mini = Mini::new();
    let (mut jj_w, mut jj) = (Last::default(), 1f32);
    let mut wide_anchor = 1f32;
    let mut smooth = Last::default();
    for (n, rows) in itv.iter().enumerate() {
        let mut c = [0i32; 3];
        let mut pairs = Pairs {
            left: vec![],
            right: vec![],
        };
        let mut all_ms: Vec<f32> = vec![];
        let mut stat: Vec<f32> = vec![];
        let mut best = 0f32;
        for r in rows {
            let ct = match r.notes >> shift & 3 {
                1 => Col::Left,
                2 => Col::Right,
                3 => Col::Jump,
                _ => {
                    for _ in 0..if r.notes.count_ones() == 2 { 2 } else { 1 } {
                        run[0].other_hand();
                        run[1].other_hand()
                    }
                    mini.off += 1;
                    continue;
                }
            };
            let any = ms_from(r.t, last_t);
            hand.row(ct, r.t, any);
            // what kind of step this is, from the ones before it
            let single = ct != Col::Jump;
            let bt = match (ct0, ct) {
                (Col::None, _) => Base::None,
                (Col::Jump, _) => {
                    if single {
                        Base::JumpSingle
                    } else {
                        Base::JumpJump
                    }
                }
                (_, Col::Jump) => Base::SingleJump,
                (Col::Right, Col::Left) => Base::RightLeft,
                (Col::Left, Col::Right) => Base::LeftRight,
                _ => Base::SingleSingle,
            };
            let mt = if bt.cc() && b2.cc() {
                if bt == b2 {
                    Meta::Roll
                } else {
                    Meta::Turn
                }
            } else if bt == Base::SingleSingle && b1.cc() && b2 == Base::SingleSingle {
                Meta::Acca
            } else if bt.cc() && b3.cc() && b1 == Base::JumpSingle && b2 == Base::SingleJump {
                if bt == b3 {
                    Meta::Jumps
                } else {
                    Meta::JumpsBack
                }
            } else {
                match m1 {
                    Meta::Odd => Meta::Odder,
                    Meta::Odder => Meta::Oddest,
                    _ => Meta::Odd,
                }
            };
            match ct {
                Col::Jump => {
                    c[0] += 1;
                    c[1] += 1;
                    c[2] += 2
                }
                x => c[x as usize] += 1,
            }
            if ohj != 0 || ct == Col::Jump {
                if ohj == 0 {
                    ohj = 2
                }
                match bt {
                    Base::JumpJump => ohj += 2,
                    Base::LeftRight | Base::RightLeft => {
                        ohj -= if ohj == 2 { 1 } else { 3 };
                        ohj_top = ohj_top.max(ohj);
                        ohj = 0
                    }
                    Base::SingleSingle | Base::SingleJump => {
                        ohj_top = ohj_top.max(ohj);
                        ohj = 0
                    }
                    _ => {}
                }
            }
            trill.row(mt, &hand.any);
            vt.row(mt, &hand.any);
            for k in 0..2 {
                let f = hand.anchor[k];
                run[k].row(ct, bt, mt, &f)
            }
            let same = hand.same_ms(ct, true);
            wr.row(bt, mt, m1, hand.any.now(), same);
            wt.row(bt, mt, m1, &mut hand.any);
            {
                let (a, b) = (hand.any.0[5], hand.any.0[4]);
                let v = if a.abs() <= 0.1 || b.abs() <= 0.1 || (a - b).abs() <= 0.1 {
                    1.
                } else {
                    let p = if b > a { b / a } else { a / b };
                    let f = p - (p as i32) as f32;
                    if f == 0. {
                        1.
                    } else if f >= 0.5 {
                        (f - 1.).abs() + 1.
                    } else {
                        f + 1.
                    }
                };
                u.push(v);
                wot.push(u.mean(6))
            }
            pairs.row(ct, r.t);
            mini.row(ct, same);
            all_ms.push(hand.any.now());
            if ct == Col::Jump {
                all_ms.push(hand.any.now())
            }
            // jack speed and technical base
            let (a, b) = (hand.jack[0].jack_ms(), hand.jack[1].jack_ms());
            let j = scaled(mn(a, b)) * 1.01;
            jacks.push(if j.is_nan() { 0. } else { j });
            if stat.len() < MOST_ROWS {
                let b = if ct == Col::Jump {
                    hand.same_ms(ct, false)
                } else {
                    hand.cross.now()
                };
                let mid = (same + b) / 2.;
                let q = |l: &Last| (l.spread(4) + 0.5).clamp(0.5, 1.);
                let v = ((q(&hand.any) + q(&hand.same[0]) + q(&hand.same[1])) / 3.).clamp(0.5, 1.);
                smooth.push(mid / v);
                stat.push(smooth.mean(2))
            }
            let top = match (run[0].on, run[1].on) {
                (true, true) => {
                    if run[0].hard() > run[1].hard() {
                        run[0]
                    } else {
                        run[1]
                    }
                }
                (true, false) => run[0],
                _ => run[1],
            };
            best = mx(best, top.worth());
            b3 = b2;
            b2 = b1;
            b1 = bt;
            m1 = mt;
            ct0 = ct;
            last_t = r.t;
        }
        taps.all.push((c[0] + c[1]) as f32);
        for k in 0..3 {
            taps.col[k].push(c[k] as f32)
        }
        for k in 0..2 {
            hand.longest[k].push(hand.seen[k] as f32);
            hand.seen[k] = 0
        }
        let (t, l, r, j) = (taps.all.now(), taps.col[0].now(), taps.col[1].now(), taps.col[2].now());
        let mut set = |p: P, v: f32| mods[p as usize][n] = v;
        let seq = ohj.max(ohj_top);
        ohj_top = 0;
        set(
            P::Ohj,
            if t == 0. || j == 0. {
                1.
            } else if seq as f32 >= t {
                0.75
            } else {
                let v = if seq < 3 {
                    1.5 - j / t
                } else {
                    1.2 - (seq as f32 / t) * 2.
                };
                root(if v < 0.1 { 0.1 } else { v }).clamp(0.75, 1.)
            },
        );
        set(P::Trill, trill.end(&taps));
        set(P::VTrill, vt.end(&taps));
        set(
            P::Balance,
            if t == 0. {
                1.
            } else if l == r {
                0.95
            } else if l == 0. || r == 0. {
                1.05
            } else {
                (0.325 + (1. + (1. / low_by_high(l, r))) / 4.).clamp(0.95, 1.05)
            },
        );
        let sum = pairs.rolls();
        set(P::Roll, roll_mod(sum, t, 2.5));
        set(P::RollJs, roll_mod(sum, t, 2.));
        set(
            P::Chaos,
            if t == 0. {
                1.
            } else {
                (-0.088 + wot.mean(6)).clamp(0.88, 1.07)
            },
        );
        {
            let (l, r) = (taps.col[0].total(2), taps.col[1].total(2));
            set(
                P::WideBalance,
                if t == 0. {
                    1.
                } else if l == r {
                    0.94
                } else {
                    (0.425 + (1. + (1. / low_by_high(l, r))) / 4.).clamp(0.94, 1.05)
                },
            )
        }
        set(P::WideRoll, wr.end(&taps));
        set(P::WideTrill, wt.end(&taps));
        jj_w.push(pairs.jacks());
        {
            let (a, b) = (taps.all.total(3) * 1.2, jj_w.total(3) * 2.5);
            jj = if a == 0. || b < 30. {
                root(jj + 0.05)
            } else {
                a / b * 0.75
            }
            .clamp(0.25, 1.)
        }
        set(P::WideJj, jj);
        {
            let top = mx(hand.longest[0].max(2), hand.longest[1].max(2));
            wide_anchor = if t < 7. || top < 3. {
                root(wide_anchor)
            } else if top == 3. {
                root(wide_anchor) + 0.01
            } else {
                wide_anchor + power(1.025f32 as f64, top as f64) * -0.0034
            }
            .clamp(0.5, 1.);
            set(P::WideAnchor, wide_anchor)
        }
        set(
            P::Mini,
            if mini.n == 0 || t == 0. {
                1.
            } else {
                (0.4 + (mini.n as f32 + 0.3) * 2.6 / (t - 0.3)).clamp(1., 1.25)
            },
        );
        mini.n = 0;
        set(
            P::OldAnchor,
            if l == 0. || r == 0. {
                1.
            } else {
                root(1. - (mn(l, r) / mx(l, r) / 4.45))
            }
            .clamp(0.8, 1.05),
        );
        set(
            P::OldOhj,
            if t == 0. {
                1.
            } else {
                power((1. - (j / t / 1.)) as f64, 0.24f32 as f64)
            }
            .clamp(0.6, 1.1),
        );
        set(
            P::OldRoll,
            if c[0] == 0 || c[1] == 0 || all_ms.len() == 1 {
                1.
            } else {
                let m = mean(&all_ms);
                for x in &mut all_ms {
                    if m / *x < 0.6 {
                        *x = m
                    }
                }
                let s = spread(&all_ms);
                if s >= 0.15 {
                    root(root(0.85 + s))
                } else {
                    power((0.85 + s) as f64, 6.)
                }
            }
            .clamp(0.9, 1.075),
        );
        let base = blend(if stat.is_empty() { 0. } else { scaled(mean(&stat)) }, nps[n], 4., 9.);
        tech[n] = mx(base, best);
    }
    for k in 0..2 {
        left_over[k] = run[k].same_len
    }
}

fn smooth(l: &mut [f32], start: f32) {
    let (mut b, mut c) = (start, start);
    for x in l {
        let a = b;
        b = c;
        c = *x;
        *x = (a + b + c) / 3.
    }
}

// ---- the rating: how good someone has to be for 93%

const SKILLS: [&[P]; 6] = [
    // stream, jumpstream, handstream, jackspeed, chordjack, technical
    &[
        P::Stream,
        P::Trill,
        P::VTrill,
        P::Roll,
        P::WideRoll,
        P::WideTrill,
        P::WideJj,
        P::Flam,
    ],
    &[
        P::Js,
        P::WideBalance,
        P::WideTrill,
        P::WideJj,
        P::VTrill,
        P::RollJs,
        P::Flam,
    ],
    &[
        P::Hs,
        P::Ohj,
        P::Thing,
        P::WideRoll,
        P::WideTrill,
        P::WideJj,
        P::Trill,
        P::VTrill,
        P::Flam,
    ],
    &[],
    &[
        P::Cj,
        P::OldAnchor,
        P::OldJump,
        P::OldRoll,
        P::CjDense,
        P::WideAnchor,
        P::WideTrill,
        P::VTrill,
        P::Flam,
    ],
    &[
        P::Trill,
        P::VTrill,
        P::Balance,
        P::Roll,
        P::Chaos,
        P::WideTrill,
        P::WideJj,
        P::WideBalance,
        P::WideRoll,
        P::Flam,
        P::Mini,
        P::Thing,
        P::Thing2,
    ],
];
const SCALE: [f32; 6] = [0.91, 0.75, 0.77, 1.01, 1.06, 1.06];
const START: [f32; 6] = [1.01, 1., 1., 1.0175, 1., 1.];
const LOSS: [f32; 6] = [1.7, 1.7, 1.7, 1.7, 1.8, 2.];

struct Side {
    hard: [Vec<f32>; 6],
    tiring: [Vec<f32>; 6],
    jacks: Vec<f32>,
    points: Vec<f32>,
}

struct Tire {
    ceil: f32,
    mag: f32,
    scale: f32,
    prop: f32,
    start: f32,
    top: f32,
}

fn tired(x: f32, base: &[f32], hard: &[f32], k: &Tire, out: &mut Vec<f32>) {
    let (mut floor, mut m, mut b) = (0.95f32, k.start, 0f32);
    out.clear();
    for (v, d) in base.iter().zip(hard) {
        let a = b;
        b = *v;
        m += ((((a + b) / 2.) / (k.prop * x)) - 1.) / k.mag;
        if m > 0.95 {
            floor += (m - 0.95) / k.scale
        }
        m = mn(m.clamp(floor, k.ceil * floor), k.top);
        out.push(d * m)
    }
}

fn jack_loss(x: f32, s: &Side, stam: bool, buf: &mut Vec<f32>) -> f32 {
    let l = if stam {
        tired(
            x,
            &s.jacks,
            &s.jacks,
            &Tire {
                ceil: 1.05234,
                mag: 23.,
                scale: 750.,
                prop: 0.49424,
                start: 1.,
                top: 1.01,
            },
            buf,
        );
        &buf[..]
    } else {
        &s.jacks[..]
    };
    let mut sum = 0f32;
    for &y in l {
        if x < y && y > 0. {
            sum += mx((12. * libm::erf((0.04f32 * (y - x)) as f64)) as f32, 0.)
        }
    }
    sum
}

fn chisel(sides: &[Side; 2], (max, goal): (f32, f32), skill: usize, from: f32, by: f32, stam: bool) -> f32 {
    let need = max * goal;
    let mut buf = vec![];
    let mut got = |x: f32| -> f32 {
        let mut g = max * START[skill];
        for s in sides {
            if skill == 3 {
                g -= jack_loss(x, s, stam, &mut buf);
                continue;
            }
            let hard = if stam {
                tired(
                    x,
                    &s.tiring[skill],
                    &s.hard[skill],
                    &Tire {
                        ceil: 1.075234,
                        mag: 243.,
                        scale: 500.,
                        prop: 0.69424,
                        start: 0.95,
                        top: 1.09,
                    },
                    &mut buf,
                );
                &buf[..]
            } else {
                &s.hard[skill][..]
            };
            for (v, p) in hard.iter().zip(&s.points) {
                if x < *v {
                    g -= p - (p * power((x / v) as f64, LOSS[skill] as f64))
                }
            }
            if skill == 5 {
                g -= root(mn(max * 0.1, jack_loss(x * 0.75, s, stam, &mut buf) * 0.85))
            }
        }
        g
    };
    let (mut x, mut by) = (from, by);
    loop {
        if x > 100. {
            return 0.;
        }
        x += by;
        if got(x) >= need {
            break;
        }
    }
    x -= by;
    by /= 2.;
    for _ in 0..7 {
        if x > 100. {
            return 0.;
        }
        x += by;
        if got(x) > need {
            x -= by
        }
        by /= 2.
    }
    x + 2. * by
}

/// Overall, stream, jumpstream, handstream, stamina, jackspeed, chordjack and technical, as Etterna shows them. All
/// 0 for charts it skips.
pub fn msd(notes: &[Note], rate: f64) -> [f32; 8] {
    calc(notes, rate, 0.93, false)
}

/// The same numbers for a run: how good you have to be to get this score. `score` is 1 for 100%.
pub fn run_rating(notes: &[Note], rate: f64, score: f64) -> [f32; 8] {
    calc(notes, rate, (score as f32).min(0.965), true)
}

/// A low score counts for less than what it takes to get it.
fn for_low(rating: f32, goal: f32) -> f32 {
    if goal >= 0.9 {
        rating
    } else {
        (rating / (1. + (0.9 - goal)).powf(3.25)).clamp(0., 100.)
    }
}

/// Short charts, and ones that are mostly empty, count for less.
fn length_factor(nps: &[Vec<f32>; 2]) -> f32 {
    let all: Vec<f32> = nps[0].iter().zip(&nps[1]).map(|(a, b)| 0. + a + b).collect();
    let busy = all.iter().filter(|x| **x > 0.).count();
    if busy == 0 {
        return 0.1;
    }
    let average = all.iter().filter(|x| **x > 0.).fold(0f32, |a, x| a + x) / busy as f32;
    let failed = all.iter().filter(|x| **x > 0. && **x < average * 0.65).count();
    let seconds = (busy - failed) as f32 * 0.5;
    (0.3 * ((seconds + 1.).ln() / 6.2f32.ln()) + 0.3).clamp(0.1, 1.)
}

/// What several ratings come to together. Good ones count for the most.
fn together_as(ratings: &[f32], steep: f64, more: f32) -> f32 {
    let (mut r, mut by) = (0f32, 10.24f32);
    for _ in 0..11 {
        loop {
            r += by;
            let sum: f64 = ratings
                .iter()
                .map(|x| (2. / libm::erfc(steep * (x - r) as f64) - 2.).max(0.))
                .sum();
            if 2f64.powf(r as f64 * 0.1) >= sum {
                break;
            }
        }
        r -= by;
        by /= 2.
    }
    r += by * 2.;
    r * more
}

/// Etterna's player rating from the ratings of your best runs: overall first, then each skill.
pub fn player(runs: &[[f32; 8]]) -> [f32; 8] {
    let mut o = [0.; 8];
    for skill in 1..8 {
        let mut l: Vec<f32> = runs.iter().map(|x| x[skill]).collect();
        l.sort_by(f32::total_cmp);
        o[skill] = together_as(&l, 0.1, 1.05).clamp(0., 100.)
    }
    o[0] = o[1..].iter().sum::<f32>() / 7.;
    o
}

fn calc(notes: &[Note], rate: f64, goal: f32, run: bool) -> [f32; 8] {
    let mut l: Vec<(i64, usize)> = notes
        .iter()
        .filter(|n| n.lane < 4)
        .map(|n| ((n.time * 1000.).round() as i64, n.lane))
        .collect();
    l.sort();
    let mut rows: Vec<(i64, u8)> = vec![];
    for (t, c) in l {
        match rows.last_mut() {
            Some(r) if r.0 == t => r.1 |= 1 << c,
            _ => rows.push((t, 1 << c)),
        }
    }
    if rows.len() < 2 || rows[0].0 < 0 {
        return [0.; 8];
    }
    let rate = rate as f32;
    let mut itv: Vec<Vec<Row>> = vec![];
    let mut size = [0i32; 4];
    for (t, m) in rows {
        let t = (t as f64 / 1000.) as f32 / rate;
        let i = ((t + 0.0005) / 0.5) as usize;
        if i >= 100000 {
            return [0.; 8];
        }
        while itv.len() <= i {
            itv.push(vec![])
        }
        if itv[i].len() >= MOST_ROWS {
            return [0.; 8];
        }
        itv[i].push(Row { t, notes: m });
        size[m.count_ones() as usize - 1] += m.count_ones() as i32
    }
    let n = itv.len();
    let blank = || -> [Vec<f32>; PATTERNS] { std::array::from_fn(|_| vec![1.; n]) };
    let mut mods = [blank(), blank()];
    together(&itv, &mut mods[0]);
    for k in 0..BOTH {
        smooth(&mut mods[0][k], 1.);
        mods[1][k] = mods[0][k].clone()
    }
    let mut vt = Trill::new(true);
    let mut nps = [vec![0f32; n], vec![0f32; n]];
    let mut tech = nps.clone();
    let mut jacks = [vec![], vec![]];
    let mut left_over = [0; 2];
    let mut points = nps.clone();
    for h in 0..2 {
        for i in 0..n {
            let c: u32 = itv[i].iter().map(|r| (r.notes >> (h * 2) & 3).count_ones()).sum();
            nps[h][i] = c as f32 * FINAL * 1.6;
            points[h][i] = (c * 2) as f32
        }
        smooth(&mut nps[h], 0.);
        one_hand(
            &itv,
            h,
            &nps[h],
            &mut mods[h],
            &mut tech[h],
            &mut jacks[h],
            &mut vt,
            &mut left_over,
        );
        for m in &mut mods {
            for k in BOTH..SMOOTHED {
                smooth(&mut m[k], 1.)
            }
        } // theirs smooths both hands each time, so the left one twice
    }
    let max: i32 = points.iter().flatten().map(|x| *x as i32).sum();
    let max = max as f32;
    let sides: [Side; 2] = std::array::from_fn(|h| {
        let (m, b) = (&mods[h], &nps[h]);
        let mut s = Side {
            hard: Default::default(),
            tiring: Default::default(),
            jacks: std::mem::take(&mut jacks[h]),
            points: points[h].clone(),
        };
        for i in 0..n {
            let at = |p: P| m[p as usize][i];
            let all: [f32; 6] = std::array::from_fn(|k| SKILLS[k].iter().fold(1f32, |a, p| a * at(*p)));
            for k in 0..6 {
                let base = b[i] * all[k] * SCALE[k];
                let (mut d, mut t) = (base, base);
                match k {
                    1 => {
                        d /= mx(at(P::Hs), 1.);
                        d /= root(at(P::Ohj) * 0.95);
                        t = mx(d, b[i] * all[2])
                    }
                    2 => t = mx(base, b[i] * all[1]),
                    4 => d *= root(at(P::OldOhj)),
                    5 => {
                        d = tech[h][i] * all[5] * SCALE[5] / mx(power((at(P::Cj) + 0.05) as f64, 2.), 1.);
                        d *= root(at(P::Ohj))
                    }
                    _ => {}
                }
                s.hard[k].push(d);
                s.tiring[k].push(t)
            }
        }
        s
    });
    let mut v: [f32; 6] = std::array::from_fn(|k| chisel(&sides, (max, goal), k, 0.1, 10.24, false));
    let top = |v: &[f32; 6]| {
        let mut b = 0;
        for k in 1..6 {
            if v[k] > v[b] {
                b = k
            }
        }
        b
    };
    let first = top(&v);
    let base = v[first];
    if base <= 0. {
        return [0.; 8];
    }
    for k in 0..6 {
        if v[k] > base * 0.9 {
            v[k] = chisel(&sides, (max, goal), k, v[k] * 0.9, 0.32, true)
        }
    }
    let mut st = v[first];
    let jacks_most = top(&v) == 3;
    if jacks_most {
        st *= 0.8
    }
    let stamina = st * (st / base - 0.015).powf(2.5).clamp(0.8, 1.08) * 0.93;
    let one = size[0] as f32;
    let part = |k: usize| if one == 0. { 9999999. } else { size[k] as f32 / one };
    v[4] *= (part(3) + part(2) + part(1) + 0.2).clamp(0.5, 1.) * 1.015;
    let mut o = [0., v[0], v[1], v[2], stamina, v[3], v[4], v[5]];
    if run {
        for x in &mut o {
            *x = for_low(*x, goal).min(40.);
            if jacks_most {
                *x = for_low(*x, goal)
            }
        }
    }
    let all = together_as(&o, 0.25, 1.11);
    let high = o.iter().fold(0f32, |a, x| mx(a, *x));
    o[0] = mx(high, all);
    if run {
        let mut factor = length_factor(&nps);
        let best = (1..8).fold(1, |a, k| if o[k] > o[a] { k } else { a });
        if best == 5 || best == 6 {
            factor = root(factor)
        }
        o.iter_mut().for_each(|x| *x *= factor)
    }
    o
}
