use desheor_core::{Line, Strategies, Value, paired_psa};
use std::{hint::black_box, time::Instant};
const N: usize = 32768;
const D: usize = 16;
fn run() -> [i64; 4] {
    let rows = paired_psa::<_, _, _, 2>(
        42,
        D,
        N,
        |k| {
            let scale = 0.8 + 0.4 * k.uniform(0);
            Strategies::<2, 3>::new(
                std::array::from_fn(|a| {
                    std::array::from_fn(|i| {
                        let j = i as f64;
                        Line {
                            progression: if i == 2 {
                                0.
                            } else {
                                (0.6 + 0.1 * j) * (1. - 0.2 * a as f64)
                            },
                            death: scale * (0.12 + 0.15 * j),
                            rates: Value::new(
                                12000. + 3000. * j + 1500. * a as f64,
                                0.85 - 0.12 * j,
                            ),
                            entry: Value::default(),
                        }
                    })
                }),
                10.,
                0.03,
            )
            .unwrap()
        },
        |strategies, key| strategies.evaluate(key),
    )
    .unwrap();
    let mut sums = [Value::default(); 2];
    for row in rows {
        for a in 0..2 {
            sums[a].add_value(row[a]);
        }
    }
    let mut out = [0; 4];
    for a in 0..2 {
        out[2 * a] = (sums[a].cost * 1e5).round() as i64;
        out[2 * a + 1] = (sums[a].qaly * 1e9).round() as i64;
    }
    out
}
fn main() {
    let check = black_box(run());
    for _ in 0..9 {
        let start = Instant::now();
        let result = black_box(run());
        let elapsed = start.elapsed().as_secs_f64();
        assert_eq!(check, result);
        println!("{elapsed} {result:?}");
    }
}
