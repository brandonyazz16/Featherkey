//! The performance log says what held the game back.
use featherkey::perf::*;

fn section(limit: f64, vsync: bool, card: f64, game: f64) -> Section {
    let mut s = Section {
        name: "A song".into(),
        vsync,
        threads: 20,
        cpu: (5., 5.),
        ..Default::default()
    };
    for i in 0..5000 {
        let took = if i % 1000 == 0 { 0.02 } else { 0.001 };
        s.add(
            took,
            Parts {
                game,
                limit,
                wait: 0.0002,
                send: 0.,
            },
        );
        s.card.0 += card;
        s.card.1 += 1
    }
    s
}

#[test]
fn says_what_it_was() {
    let last = |s: Section| {
        let all = s.report().unwrap();
        all.iter().find(|l| l.starts_with("Held back by")).unwrap().clone()
    };
    assert!(last(section(0., false, 0.00105, 0.0001)).contains("graphics card"));
    assert!(last(section(0., false, 0.0003, 0.0008)).contains("one core"));
    assert!(last(section(0.0005, false, 0.0003, 0.0002)).contains("limit"));
    assert!(last(section(0., true, 0.0003, 0.0002)).contains("VSync"));
    let report = section(0., false, 0.0003, 0.0008).report().unwrap();
    assert!(
        report[1].starts_with("981 fps on average, 345 in the slowest 1%, 50 in the slowest 0.1%"),
        "{}",
        report[1]
    );
    assert!(report.iter().any(|l| l == "Processor: 1.0 of 20 threads, 5% in all"));
    // too short to say anything
    assert!(Section::default().report().is_none());

    // the newest first, whole ones only
    let long = |i: usize| format!("## {i}\n{}\n", "é".repeat(20_000));
    let all = (0..6).fold(String::new(), |old, i| join(&long(i), &old));
    let names: Vec<&str> = all.lines().filter(|l| l.starts_with("## ")).collect();
    assert_eq!(names, ["## 5", "## 4"]);
    assert!(all
        .lines()
        .filter(|l| l.starts_with('é'))
        .all(|l| l.chars().count() == 20_000));
}
