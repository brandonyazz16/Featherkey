//! How hard a chart is, as one number. `stars` is osu!mania's star rating, step by step the same as
//! osu!lazer's (ppy/osu, MIT license, version 20241007).
use crate::chart::Note;

/// osu!mania stars at a song speed.
pub fn stars(notes: &[Note], keys: usize, rate: f64) -> f64 {
    let mut l: Vec<(f64, f64, usize)> = notes
        .iter()
        .map(|n| (n.time * 1000., n.end.max(n.time) * 1000., n.lane))
        .collect();
    if l.len() < 2 {
        return 0.;
    }
    l.sort_by_key(|n| n.0.round() as i64); // notes that start together keep their order
    for n in &mut l {
        n.0 /= rate;
        n.1 /= rate
    }
    let fade = |v: f64, base: f64, ms: f64| v * base.powf(ms / 1000.);
    let more = |a: f64, b: f64| a - b > 1.;
    let mut before: Vec<Option<(f64, f64)>> = vec![None; keys];
    let mut seen: Vec<Option<f64>> = vec![None; keys];
    let mut own = vec![0f64; keys];
    let (mut high, mut all) = (0f64, 1f64);
    let (mut peaks, mut peak, mut until) = (vec![], 0f64, (l[1].0 / 400.).ceil() * 400.);
    for i in 1..l.len() {
        let (t, e, c) = l[i];
        let last = l[i - 1];
        if i > 1 {
            before[last.2] = Some((last.0, last.1))
        }
        while t > until {
            peaks.push(peak);
            peak = fade(high, 0.125, until - last.0) + fade(all, 0.3, until - last.0);
            until += 400.
        }
        let (mut held, mut over, mut near) = (1., false, (e - t).abs());
        for &(s, x) in before.iter().flatten() {
            over |= more(x, t) && more(e, x) && more(t, s);
            if more(x, e) && more(t, s) {
                held = 1.25
            }
            near = near.min((e - x).abs())
        }
        let hold = if over {
            1. / (1. + (0.27 * (30. - near)).exp())
        } else {
            0.
        };
        own[c] = fade(own[c], 0.125, t - seen[c].unwrap_or(0.)) + 2. * held;
        seen[c] = Some(t);
        let gap = t - last.0;
        high = if gap <= 1. { high.max(own[c]) } else { own[c] };
        all = fade(all, 0.3, gap) + (1. + hold) * held;
        peak = peak.max(high + all);
    }
    peaks.push(peak);
    peaks.sort_by(|a, b| b.total_cmp(a));
    let mut w = 1.;
    let mut sum = 0.;
    for p in peaks {
        sum += p * w;
        w *= 0.9
    }
    sum * 0.018
}
