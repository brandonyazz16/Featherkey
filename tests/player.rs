//! Your rating over time comes to the same number as your rating, and the list has the runs it is made of.
use featherkey::{msd, player::*};

fn mark(chart: usize, rate: f64, score: f64, hard: f32) -> Mark {
    Mark {
        file: format!("{chart} {rate} {score}"),
        at: 0.,
        chart,
        rate,
        score,
        skills: [hard; 8],
    }
}

#[test]
fn the_best_two_speeds_of_a_chart() {
    let marks = [
        mark(0, 1., 0.90, 15.),
        mark(0, 1., 0.80, 12.),
        mark(1, 1., 0.95, 20.),
        mark(0, 1.1, 0.91, 17.),
        mark(0, 1.2, 0.92, 18.),
        mark(0, 1., 0.97, 16.),
    ];
    assert_eq!(best(&marks, 0), [2, 4, 3]);
    let path = path(&marks);
    // the second run was worse, and the last is the third speed of its chart
    assert_eq!(path.iter().map(|x| x.run).collect::<Vec<_>>(), [0, 2, 3, 4, 5]);
    let now = msd::player(&[[20.; 8], [18.; 8], [17.; 8]]);
    assert_eq!(path.last().unwrap().skills, now);
    assert!(path.windows(2).all(|x| x[1].skills[0] >= x[0].skills[0]));
}

#[test]
fn thousands_of_runs_end_at_the_same_number() {
    let marks: Vec<Mark> = (0..5001)
        .map(|i| {
            mark(
                i * 7 % 300,
                1.,
                0.8 + i as f64 / 50000.,
                10. + (i * 13 % 97) as f32 / 10.,
            )
        })
        .collect();
    let path = path(&marks);
    assert!(path.len() <= 401);
    let all: Vec<[f32; 8]> = best(&marks, 0).into_iter().map(|i| marks[i].skills).collect();
    assert_eq!(all.len(), 300);
    let (a, b) = (path.last().unwrap().skills[0], msd::player(&all)[0]);
    assert!((a - b).abs() < 0.001, "{a} {b}");
    assert!(self::best(&[], 0).is_empty());
}
