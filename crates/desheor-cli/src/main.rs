use desheor_core::{Discount, Line, Value, lifetime, psa};
use desheor_core::{hospital, inference};
use std::error::Error;

fn reports(args: &[String]) -> Result<(), Box<dyn Error>> {
    let mut cohort = hospital::read(&args[1])?;
    eprintln!("complete={} omitted={}", cohort.rows.len(), cohort.omitted);
    if args[0] == "fit" {
        let fit = inference::length_of_stay(&cohort.rows, &args[2])?;
        eprintln!(
            "rank={} condition={} max_leverage={} residual_sd={}",
            fit.rank, fit.condition, fit.max_leverage, fit.residual_sd
        );
        if fit.rank < 3 {
            eprintln!(
                "rank deficient: minimum-norm coefficients, individual effects may be unidentified"
            );
        }
        println!("term,estimate,se");
        for (i, name) in ["intercept", "log_beds", "log_discharges"]
            .iter()
            .enumerate()
        {
            println!("{name},{},{}", fit.coefficients[i], fit.standard_errors[i]);
        }
    } else {
        if args[2] != "ALL" {
            cohort.rows.retain(|h| h.state == args[2]);
        }
        let draws = hospital::capacity_psa(
            &cohort.rows,
            args[3].parse()?,
            args[4].parse()?,
            args[5].parse()?,
            args[6].parse()?,
        )?;
        println!(
            "draw,extra_beds_per_site,wait_days,delayed_fraction,discounted_cost_usd,discounted_bed_days"
        );
        for (i, row) in draws.iter().enumerate() {
            for (arm, a) in row.iter().enumerate() {
                println!(
                    "{i},{arm},{},{},{},{}",
                    a.wait_days, a.delayed, a.cost, a.bed_days
                );
            }
        }
    }
    Ok(())
}
fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if (args.len() == 3 && args[0] == "fit") || (args.len() == 7 && args[0] == "capacity") {
        return reports(&args);
    }
    if args.len() < 5 || args[0] == "--help" {
        println!(
            "desheor fit FILE METHOD\ndesheor capacity FILE STATE|ALL DRAWS SEED LOS_HALF_WIDTH ANNUAL_FORCE\ndesheor PATIENTS SEED YEARS DISCOUNT_FORCE PROGRESSION,DEATH,COST,UTILITY,ENTRY_COST [LINE ...]"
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
