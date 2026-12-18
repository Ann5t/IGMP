use igmp_core::remix::{Player, rules::select, sim::simulate};
use std::{
    io::{self, BufRead},
    path::Path,
    time::Instant,
};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args.get(1).is_some_and(|x| x == "rules") {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            let mut v = line.split_ascii_whitespace();
            let board = v.next().unwrap();
            let stage = v.next().unwrap().parse().unwrap();
            let prev = v.next().unwrap().as_bytes().try_into().unwrap();
            let f = |var| {
                String::from_utf8(
                    select(board, stage, prev, var)
                        .map(|k| if k == 0 { b'-' } else { k })
                        .to_vec(),
                )
                .unwrap()
            };
            println!("{} {}", f(false), f(true));
        }
        return;
    }
    let mut lengths = vec![];
    let mut rolls = vec![];
    let mut paths = std::collections::HashSet::new();
    for seed in 0..10000 {
        let plan = simulate(seed, None);
        lengths.push(plan.end);
        rolls.push(plan.events.last().unwrap().rolls);
        paths.insert(plan.events.iter().map(|x| x.board).collect::<Vec<_>>());
    }
    lengths.sort();
    rolls.sort();
    println!(
        "10k plans: p10/50/90 duration ds {:?}, rerolls {:?}, {} board paths",
        [lengths[1000], lengths[5000], lengths[9000]],
        [rolls[1000], rolls[5000], rolls[9000]],
        paths.len()
    );
    let n = args
        .get(1)
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(3600);
    let start = Instant::now();
    let mut player = Player::open(
        Path::new(args.get(2).map_or("no-pack", String::as_str)),
        2026,
    )
    .unwrap();
    let mut peak = 0f32;
    let mut power = 0.;
    let mut prev = String::new();
    let mut changes = 0;
    let mut silent = 0;
    for _ in 0..n * 10 {
        let b = player.block().unwrap();
        let mut e = 0.;
        for x in b {
            assert!(x.is_finite() && x.abs() <= 1.);
            peak = peak.max(x.abs());
            e += x * x;
        }
        if e < 1e-8 {
            silent += 1;
        }
        power += e as f64;
        if prev != player.label() {
            changes += 1;
            prev = player.label().to_owned();
        }
    }
    println!(
        "render {n}s in {:?} peak {peak:.4}, rms {:.4}, silent blocks {silent}, status changes {changes}",
        start.elapsed(),
        (power / (n as f64 * 24000.)).sqrt()
    );
}
