use featherkey::audio::*;
#[test]
fn opus_like_ffmpeg() {
    let (Ok(f), Ok(r)) = (std::env::var("FK_OPUS"), std::env::var("FK_OPUS_RAW")) else {
        return;
    };
    let t = std::time::Instant::now();
    let p = decode(std::fs::read(f).unwrap()).unwrap();
    println!("{:.2} s of song in {:.2} s", p.seconds(), t.elapsed().as_secs_f64());
    let b = std::fs::read(r).unwrap();
    let w: Vec<f32> = b
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
        .collect();
    println!("{} / {} samples", p.data.len(), w.len() / 2);
    let (mut e, mut s) = (0f64, 0f64);
    for (i, x) in p.data.iter().enumerate().take(w.len() / 2) {
        for c in 0..2 {
            e += (x[c] - w[i * 2 + c]).powi(2) as f64;
            s += (w[i * 2 + c] as f64).powi(2)
        }
    }
    println!("{:.1} dB below the song", 10. * (s / e.max(1e-20)).log10());
    assert!(e < s * 1e-4);
    let t = std::time::Instant::now();
    let q = stretch(&p, 1.5);
    println!(
        "stretched to {:.2} s in {:.2} s",
        q.seconds(),
        t.elapsed().as_secs_f64()
    );
}

#[test]
fn stretch_keeps_the_pitch() {
    let n = 44100 * 6;
    let p = Pcm {
        rate: 44100.,
        data: (0..n)
            .map(|i| {
                let v = (i as f64 / 44100. * 440. * std::f64::consts::TAU).sin() as f32 * 0.5;
                [v, v]
            })
            .collect(),
    };
    for r in [0.5, 0.8, 1.3, 2.] {
        let q = stretch(&p, r);
        assert!((q.seconds() - 6. / r).abs() < 0.01);
        let d = &q.data[4410..q.data.len() - 4410];
        let c = d.windows(2).filter(|w| w[0][0] < 0. && w[1][0] >= 0.).count() as f64 / (d.len() as f64 / 44100.);
        assert!((c - 440.).abs() < 2., "{r}: {c} Hz");
        assert!(d.iter().all(|x| x[0].abs() < 0.56))
    }
    // clicks stay where the beat is
    let mut p = Pcm {
        rate: 44100.,
        data: vec![[0.; 2]; n],
    };
    for k in 1..11 {
        for i in 0..300 {
            let v = (i as f32 * 0.3).sin() * (-(i as f32) / 60.).exp();
            p.data[k * 22050 + i] = [v, v]
        }
    }
    for r in [0.75, 1.5] {
        let q = stretch(&p, r);
        for k in 1..11 {
            let at = (k as f64 * 0.5 / r * 44100.) as usize;
            let a = at - 1500;
            let m = (a..at + 1500)
                .max_by(|x, y| q.data[*x][0].abs().total_cmp(&q.data[*y][0].abs()))
                .unwrap();
            assert!(
                (m as f64 - at as f64).abs() / 44.1 < 12.,
                "{r}: beat {k} is {:.1} ms off",
                (m as f64 - at as f64) / 44.1
            )
        }
    }
}

/// Songs from 1.0.34 to 1.0.38 can be a few sounds in one file.
#[test]
fn old_songs_with_parts() {
    let sound = |level: i16, seconds: u32| {
        let n = 16000 * seconds;
        let mut o = b"RIFF".to_vec();
        o.extend((n + 36).to_le_bytes());
        o.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        o.extend(8000u32.to_le_bytes());
        o.extend(16000u32.to_le_bytes());
        o.extend(b"\x02\0\x10\0data");
        o.extend(n.to_le_bytes());
        (0..n / 2).for_each(|_| o.extend(level.to_le_bytes()));
        o
    };
    let mut file = b"FKMIX1".to_vec();
    for part in [sound(8000, 3), sound(4000, 2)] {
        file.extend((part.len() as u64).to_le_bytes());
        file.extend(part)
    }
    let p = featherkey::audio::decode(file.clone()).unwrap();
    assert!((p.seconds() - 3.).abs() < 0.01);
    let at = |i: usize| (p.data[i][0] * 32768.).round() as i32;
    assert_eq!([at(100), at(p.data.len() - 100)], [12000, 8000]);
    // other games get an ordinary sound
    assert!(featherkey::export::wav(file).unwrap().starts_with(b"RIFF"));
}
