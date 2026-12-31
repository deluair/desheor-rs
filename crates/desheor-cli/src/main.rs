use desheor_core::{Discount, Line, Value, lifetime, psa};
use std::error::Error;
fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() < 5 || args[0] == "--help" {
        println!(
            "desheor PATIENTS SEED YEARS DISCOUNT_FORCE PROGRESSION,DEATH,COST,UTILITY,ENTRY_COST [LINE ...]"
        );
        if args.first().is_some_and(|x| x == "--help") {
            return Ok(());
        }
        return Err("missing arguments".into());
    }
    let n = args[0].parse()?;
    let seed = args[1].parse()?;
    let years = args[2].parse()?;
    let r = args[3].parse()?;
    let discount = Discount::new(r, r)?;
    let mut lines = vec![];
    for arg in &args[4..] {
        let v = arg
            .split(',')
            .map(str::parse::<f64>)
            .collect::<Result<Vec<_>, _>>()?;
        let &[progression, death, cost, utility, entry] = v.as_slice() else {
            return Err("expected five values per line".into());
        };
        if v.iter().any(|x| !x.is_finite()) || progression < 0. || death < 0. {
            return Err("invalid line parameters".into());
        }
        lines.push(Line {
            progression,
            death,
            rates: Value::new(cost, utility),
            entry: Value::new(entry, 0.),
        });
    }
    let result = psa::<_, _, _, 1>(
        seed,
        1,
        n,
        |_| (),
        |_, key, _| {
            lifetime(
                |i, _| lines.get(i).copied(),
                key,
                years,
                discount,
                lines.len(),
            )
        },
    )?;
    println!(
        "mean_cost,mean_qaly\n{:.10},{:.10}",
        result[0][0].cost, result[0][0].qaly
    );
    Ok(())
}
