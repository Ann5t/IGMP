//! Offline comparison across seeded sites. No audio device or downloads.
use igmp_core::{
    ambient::{self, Place, Planner},
    journal::Journal,
    music::{Library, Rules},
};
use std::{env, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(env::args_os().nth(1).ok_or("expected output directory")?);
    let mut log = Journal::open(&dir)?;
    let mut library = Library::new(dir.join("music"), None);
    for path in
        env::split_paths(&env::var_os("IGMP_CATALOG_ROOTS").ok_or("missing IGMP_CATALOG_ROOTS")?)
    {
        library.add_objects(path);
    }
    fastrand::seed(1401);
    let mut counts = [0; ambient::COUNT];
    for site in 0..6000 {
        let mut planner = Planner::default();
        let mut p = Place {
            group: 0,
            scene: [0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11][site as usize % 11],
            site,
            rain: true,
            storm: true,
            elapsed: 0,
            until: 360000,
        };
        planner.poll(p);
        // One late wake per site. This deliberately samples types, not frequency.
        p.elapsed = 360000;
        let frame = planner.poll(p);
        for (slot, n) in counts.iter_mut().enumerate() {
            if *n >= 16 || frame.shots & (1 << slot) == 0 {
                continue;
            }
            let kind = ambient::WATER + slot as u8;
            let samples = ambient::render(&mut library, Rules(108), kind, &mut log);
            let _ = frame.logged_stereo(samples, kind, &mut log);
            *n += 1;
        }
        if counts.iter().all(|n| *n == 16) {
            break;
        }
    }
    log.write("exit", 0)?;
    println!("{counts:?}");
    Ok(())
}
