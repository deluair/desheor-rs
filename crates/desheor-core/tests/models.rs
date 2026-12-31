use desheor_core::*;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-11, "{a} vs {b}")
}
fn key() -> Key {
    Key::seed(1234)
}

#[test]
fn rewards() {
    let d = Discount::new(0.05, 0.).unwrap();
    let v = d.flow(2., 3., Value::new(45., 0.75)).unwrap();
    close(v.cost, 900. * ((-0.1_f64).exp() - (-0.25_f64).exp()));
    close(v.qaly, 2.25);
    close(
        d.point(2., Value::new(1., 1.)).unwrap().cost,
        (-0.1_f64).exp(),
    );
    assert!(d.flow(0., 1e-20, Value::new(1., 0.)).unwrap().cost > 0.);
    assert!(Discount::new(f64::NAN, 0.).is_err());
}
#[test]
fn cause_specific_clocks() {
    assert_eq!(key().race(&[0., 0.]), Ok(None));
    assert_eq!(key().race(&[-1.]), Err(Error::InvalidInput));
    let mut deaths = 0;
    let mut total = 0.;
    for i in 0..100000 {
        let (cause, t) = key().child(i).race(&[1., 3., 0.]).unwrap().unwrap();
        deaths += cause;
        total += t;
    }
    assert!((deaths as f64 / 100000. - 0.75).abs() < 0.006);
    assert!((total / 100000. - 0.25).abs() < 0.004);
}
#[test]
fn switch_on_history() {
    let time = -key().child(0).uniform(0).ln() / 10.;
    let v = lifetime(
        |i, t| {
            Some(Line {
                progression: if i == 0 { 10. } else { 0. },
                death: 0.,
                rates: Value::new(if i == 0 { 1. } else { t }, 1.),
                entry: Value::new(20., 0.),
            })
        },
        key(),
        5.,
        Discount::default(),
        2,
    )
    .unwrap();
    close(v.cost, 40. + time + (5. - time) * time);
    close(v.qaly, 5.);
}
#[test]
fn fifo_censoring() {
    let report = simulate(
        vec![vec![]; 6],
        &[2],
        2.5,
        Discount::default(),
        key(),
        100,
        |log, e, c| {
            match e {
                Event::Enter => {
                    c.rates(Value::new(0., 0.5));
                    c.request(0, 1.)?
                }
                Event::Start(0) => {
                    log.push(c.now());
                    c.rates(Value::new(10., 1.));
                }
                Event::Finish(0) => c.terminate(),
                _ => unreachable!(),
            }
            Ok(())
        },
    )
    .unwrap();
    for (i, p) in report.patients.iter().enumerate() {
        let t = (i / 2) as f64;
        assert_eq!(p.tracker, [t]);
        close(p.wait, t);
        close(p.value.qaly, 0.5 * t + (2.5 - t).min(1.));
        assert_eq!(p.terminated, i < 4);
    }
    let u = &report.resources[0];
    assert_eq!((u.starts, u.completed, u.peak_queue), (6, 4, 4));
    close(u.busy_time, 5.);
}
#[test]
fn cancel_middle_then_preempt_and_reuse() {
    let r = simulate(
        vec![vec![]; 4],
        &[1, 1],
        10.,
        Discount::default(),
        key(),
        100,
        |log, e, c| {
            match e {
                Event::Enter => {
                    c.request(0, 3.)?;
                    if c.id() == 2 || c.id() == 0 {
                        c.schedule(1., -1, 0)?
                    }
                }
                Event::Clinical(0) if c.id() == 0 => {
                    c.cancel_service();
                    c.request(1, 4.)?
                }
                Event::Clinical(0) => c.terminate(),
                Event::Start(r) => log.push((r, c.now())),
                Event::Finish(_) => c.terminate(),
                _ => unreachable!(),
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(r.patients[0].tracker, [(0, 0.), (1, 1.)]);
    assert_eq!(r.patients[0].exit, 5.);
    assert_eq!(r.patients[1].tracker, [(0, 1.)]);
    assert_eq!(r.patients[2].wait, 1.);
    assert_eq!(r.patients[3].tracker, [(0, 4.)]);
    assert_eq!(r.resources[0].completed, 2);
    close(r.resources[0].busy_time, 7.);
}
#[test]
fn tied_events_and_clock_reset() {
    let r = simulate(
        vec![0],
        &[],
        2.,
        Discount::default(),
        key(),
        10,
        |track, e, c| {
            match e {
                Event::Enter => {
                    c.schedule(2., 0, 2)?;
                    c.schedule(2., -1, 1)?;
                }
                Event::Clinical(1) => {
                    c.reset_clocks();
                    c.schedule(0., 0, 3)?;
                }
                Event::Clinical(3) => {
                    *track += 1;
                    c.reward(Value::new(4., 0.))?
                }
                _ => unreachable!(),
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(r.patients[0].tracker, 1);
    assert_eq!(r.patients[0].value.cost, 4.);
}
#[test]
fn waiting_at_horizon_and_instant_service() {
    let r = simulate(
        vec![(); 3],
        &[1],
        1.,
        Discount::default(),
        key(),
        20,
        |_, e, c| {
            if e == Event::Enter {
                c.request(0, if c.id() == 0 { 0. } else { 2. })?
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(r.resources[0].completed, 1);
    close(r.patients[2].wait, 1.);
    close(r.resources[0].busy_time, 1.);
}
#[test]
fn guards() {
    assert!(matches!(
        simulate(
            vec![()],
            &[],
            1.,
            Discount::default(),
            key(),
            10,
            |_, _, c| c.schedule(0., 0, 0)
        ),
        Err(Error::EventLimit)
    ));
    assert!(matches!(
        simulate(
            vec![()],
            &[1],
            1.,
            Discount::default(),
            key(),
            10,
            |_, _, c| {
                c.request(0, 1.)?;
                c.request(0, 1.)
            }
        ),
        Err(Error::ResourceBusy)
    ));
    assert!(matches!(
        simulate(
            vec![()],
            &[],
            1.,
            Discount::default(),
            key(),
            10,
            |_, _, c| c.request(0, 1.)
        ),
        Err(Error::InvalidInput)
    ));
}
#[test]
fn paired_and_thread_invariant() {
    let run = |n| {
        rayon::ThreadPoolBuilder::new()
            .num_threads(n)
            .build()
            .unwrap()
            .install(|| {
                psa::<_, _, _, 2>(
                    17,
                    12,
                    4111,
                    |k| k.uniform(0),
                    |p, k, _| Ok(Value::new(*p, k.uniform(2))),
                )
                .unwrap()
            })
    };
    let rows = run(1);
    assert_eq!(rows, run(4));
    for row in &rows {
        assert_eq!(row[0], row[1]);
    }
    assert_ne!(rows[0], rows[1]);
}

#[test]
fn paired_kernel_matches_dynamic_paths() {
    let lines: [[Line; 4]; 2] = std::array::from_fn(|a| {
        std::array::from_fn(|i| Line {
            progression: if i == 3 { -0. } else { 0.8 + a as f64 },
            death: if i == 0 { 0. } else { 0.25 },
            rates: Value::new(128. + i as f64, 0.92 - 0.1 * i as f64),
            entry: Value::new(50., -0.05),
        })
    });
    for r in [0., 0.03] {
        let model = Strategies::new(lines, 12., r).unwrap();
        for id in 0..2048 {
            let k = key().child(id);
            let result = model.evaluate(k).unwrap();
            for a in 0..2 {
                let v = lifetime(
                    |i, _| lines[a].get(i).copied(),
                    k,
                    12.,
                    Discount::new(r, r).unwrap(),
                    4,
                )
                .unwrap();
                close(v.cost, result[a].cost);
                close(v.qaly, result[a].qaly);
            }
        }
    }
}

#[test]
fn queue_and_clinical_paths_agree_without_contention() {
    let discount = Discount::new(0.03, 0.02).unwrap();
    let lines = [
        Line {
            progression: 1.,
            death: 0.2,
            rates: Value::new(200., 0.8),
            entry: Value::new(100., 0.),
        },
        Line {
            progression: 0.,
            death: 0.5,
            rates: Value::new(400., 0.6),
            entry: Value::new(200., 0.),
        },
    ];
    let report = simulate(
        vec![0usize; 1024],
        &[],
        10.,
        discount,
        key(),
        5000,
        |i, e, c| {
            match e {
                Event::Enter => {}
                Event::Clinical(0) => *i += 1,
                Event::Clinical(1) => {
                    c.terminate();
                    return Ok(());
                }
                _ => unreachable!(),
            }
            let l = lines[*i];
            c.rates(l.rates);
            c.reward(l.entry)?;
            let (cause, delay) = c
                .key
                .child(*i as u64)
                .race(&[l.progression, l.death])?
                .unwrap();
            c.schedule(delay, 0, cause as u32)
        },
    )
    .unwrap();
    for (i, p) in report.patients.iter().enumerate() {
        let v = lifetime(
            |j, _| lines.get(j).copied(),
            key().child(i as u64),
            10.,
            discount,
            2,
        )
        .unwrap();
        close(p.value.cost, v.cost);
        close(p.value.qaly, v.qaly);
    }
}
