//! Replay the native SDK transcript on the exact same host used for playback.
use igmp_player::runtime::Guest;
use igmp_protocol::{Input, Plan};
use serde_json::Value;
use std::{
    error::Error,
    fs,
    io::{BufRead, BufReader},
    time::Instant,
};

fn equivalent(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|other| equivalent(v, other)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(u, v)| equivalent(u, v))
        }
        (Value::Number(x), Value::Number(y)) if x.is_f64() && y.is_f64() => {
            let diff = (x.as_f64().unwrap() - y.as_f64().unwrap()).abs();
            if diff >= 1e-5 {
                eprintln!("absolute gain error={diff} numbers={x} {y}");
            }
            diff < 1e-5
        }
        _ => a == b,
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let wasm = fs::read(args.next().expect("module"))?;
    let f = BufReader::new(fs::File::open(args.next().expect("native transcript"))?);
    let start = Instant::now();
    let mut vm = Guest::new(&wasm)?;
    let init = start.elapsed().as_micros();
    let mut samples = Vec::new();
    let mut fuel = 0;
    let mut total = 0;
    let mut last = 0;
    let mut cues = 0;
    for (i, line) in f.lines().enumerate() {
        let (input, expected): (Input, Plan) = serde_json::from_str(&line?)?;
        let start = Instant::now();
        let result = vm.send(&input);
        let us = start.elapsed().as_nanos();
        if let Err(e) = &result {
            eprintln!(
                "line {}: {:?}, fuel={}, memory={}",
                i + 1,
                e,
                vm.fuel_used(),
                vm.memory_bytes()
            );
        }
        let actual = result?;
        last = input.now_ms;
        cues += actual
            .batches
            .iter()
            .map(|b| b.actions.len())
            .sum::<usize>();
        samples.push(us);
        total += us;
        fuel = fuel.max(vm.fuel_used());
        if actual != expected
            && !equivalent(
                &serde_json::to_value(&actual)?,
                &serde_json::to_value(&expected)?,
            )
        {
            let a = serde_json::to_string(&actual)?;
            let b = serde_json::to_string(&expected)?;
            let k = a
                .bytes()
                .zip(b.bytes())
                .position(|(u, v)| u != v)
                .unwrap_or(a.len().min(b.len()));
            eprintln!(
                "mismatch at event {} t={}ms, byte {}\nactual   {}\nexpected {}",
                i + 1,
                last,
                k,
                String::from_utf8_lossy(&a.as_bytes()[k.saturating_sub(40)..a.len().min(k + 120)]),
                String::from_utf8_lossy(&b.as_bytes()[k.saturating_sub(40)..b.len().min(k + 120)])
            );
            return Err("non-equivalent plan".into());
        }
    }
    if samples.is_empty() {
        return Err("empty trace".into());
    }
    let first = samples[0] / 1000;
    samples.sort_unstable();
    println!(
        "ok events={} actions={} simulated_ms={} guest_bytes={} memory_bytes={} fuel_max={} init_us={} open_us={} p50_ns={} p99_ns={} max_us={} total_us={}",
        samples.len(),
        cues,
        last,
        wasm.len(),
        vm.memory_bytes(),
        fuel,
        init,
        first,
        samples[samples.len() / 2],
        samples[samples.len() * 99 / 100],
        samples.last().unwrap() / 1000,
        total / 1000
    );
    Ok(())
}
