use desheor_core::hospital::{capacity_psa, read};
use std::{hint::black_box, time::Instant};

fn main() {
    let mut cohort = read(std::env::args().nth(1).unwrap()).unwrap();
    cohort.rows.retain(|h| h.state == "WI");
    let run = || capacity_psa(black_box(&cohort.rows), 4, black_box(42), 0.1, 0.03).unwrap();
    black_box(run());
    for _ in 0..7 {
        let start = Instant::now();
        let result = black_box(run());
        let elapsed = start.elapsed().as_secs_f64() * 1000.;
        let values: Vec<_> = result
            .into_iter()
            .flatten()
            .flat_map(|a| [a.wait_days, a.delayed, a.cost, a.bed_days])
            .collect();
        println!("{elapsed} {values:?}");
    }
}
