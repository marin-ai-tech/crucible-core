//! Measures the load time and peak memory of the largest map in the SS14 corpus.
//!
//! Skips when `CRUCIBLE_SS14_MAPS` is unset. Point it at `Resources/Maps` in an SS14 checkout
//! and run the release test executable on its own:
//!
//! ```text
//! CRUCIBLE_SS14_MAPS=/path/to/ss14/Resources/Maps \
//!   cargo test --release -p crucible-map --test ss14_largest_map -- --nocapture
//! ```
//!
//! The test ignores missing prototypes (`MissingPrototypes::Ignore`) and uses a stub
//! component spawner. It measures parsing into a compact tree and loading entities, maps,
//! grids with tiles, and transforms with spatial indexing and anchoring.

mod common;

use std::time::Instant;

#[test]
fn ss14_largest_map_load_time_and_memory() {
    let Some(dir) = common::corpus_dir() else {
        eprintln!("CRUCIBLE_SS14_MAPS is unset. Skipping the benchmark.");
        return;
    };
    let mut files = common::map_files(&dir);
    files.sort_by_key(|p| std::cmp::Reverse(std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)));
    let path = files.first().expect("the corpus contains maps").clone();
    let text = std::fs::read_to_string(&path).unwrap();
    let tiles = common::tiles_of(&text);

    common::reset_peak_rss();
    let rss_before = common::status_kib("VmRSS:");
    let started = Instant::now();
    let (mut world, loaded, components) = common::load(&tiles, &path, &text);
    let elapsed = started.elapsed();
    let peak = common::status_kib("VmHWM:");
    let rss_after = common::status_kib("VmRSS:");

    let grid_tiles: usize = loaded
        .grids
        .iter()
        .map(|&g| {
            world
                .get::<crucible_map::MapGrid>(g)
                .unwrap()
                .tiles()
                .count()
        })
        .sum();
    println!(
        "SS14 largest map: {} ({} bytes), {} entities, {} grids, {} non-empty tiles, {} spawned components",
        path.display(),
        text.len(),
        loaded.entities.len(),
        loaded.grids.len(),
        grid_tiles,
        components
    );
    println!(
        "load time {:.3} s; VmRSS before {} KiB, after {} KiB; peak VmHWM {} KiB (increase {} KiB)",
        elapsed.as_secs_f64(),
        rss_before.unwrap_or(0),
        rss_after.unwrap_or(0),
        peak.unwrap_or(0),
        peak.unwrap_or(0).saturating_sub(rss_before.unwrap_or(0)),
    );
    assert!(loaded.entities.len() > 1000);
    // The E8 tree used 0.8–1.3 GiB for maps. The compact tree and world must stay below it.
    if let Some(peak) = peak {
        assert!(
            peak < 800 * 1024,
            "peak of {peak} KiB exceeds the E8 tree baseline"
        );
    }
    world.end_tick();
}
