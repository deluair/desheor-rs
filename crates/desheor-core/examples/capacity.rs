//! Controlled capacity experiment. Times are in years. Inputs are illustrative.
use desheor_core::*;

#[derive(Default, Clone)]
struct History {
    visits: u64,
    first_start: Option<f64>,
}

fn main() -> Result<(), Error> {
    let discount = Discount::new(0.03, 0.03)?;
    let rows = population_psa::<_, _, _, 2>(
        42,
        32,
        |k| 0.2 + 0.1 * k.uniform(0),
        |&mortality, key, arm| {
            let report = simulate(
                vec![History::default(); 1000],
                &[2 + arm],
                1.,
                discount,
                key,
                20000,
                |h, e, c| {
                    match e {
                        Event::Enter => {
                            c.schedule(c.key.uniform(0) * 0.25, 0, 0)?;
                        }
                        Event::Clinical(0) => {
                            c.rates(Value::new(0., 0.6));
                            c.schedule(-c.key.uniform(1).ln() / mortality, -1, 1)?;
                            c.request(0, 4. / 8760.)?;
                        }
                        Event::Clinical(1) => c.terminate(),
                        Event::Start(_) => {
                            h.first_start.get_or_insert(c.now());
                            h.visits += 1;
                            c.reward(Value::new(150., 0.))?;
                        }
                        Event::Finish(_) => {
                            c.rates(Value::new(0., 0.8));
                            if h.visits < 3 {
                                c.schedule(21. / 365., 0, 2)?
                            }
                        }
                        Event::Clinical(2) => c.request(0, 4. / 8760.)?,
                        _ => unreachable!(),
                    }
                    Ok(())
                },
            )?;
            let mut mean = Value::default();
            for p in report.patients {
                mean.add_value(p.value)
            }
            Ok(Value::new(mean.cost / 1000., mean.qaly / 1000.))
        },
    )?;
    println!("two_chairs_cost,two_chairs_qaly,three_chairs_cost,three_chairs_qaly");
    for [a, b] in rows {
        println!("{},{},{},{}", a.cost, a.qaly, b.cost, b.qaly)
    }
    Ok(())
}
