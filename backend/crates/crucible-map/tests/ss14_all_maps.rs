//! Format regression test that loads every map in the SS14 corpus.
//!
//! Skips when `CRUCIBLE_SS14_MAPS` is unset. The test checks parsing, the `tilemap`,
//! chunks, transforms, and hierarchy. It ignores missing prototypes and uses a stub
//! component spawner.

mod common;

use std::time::Instant;

#[test]
fn ss14_all_maps_load() {
    let Some(dir) = common::corpus_dir() else {
        eprintln!("CRUCIBLE_SS14_MAPS is unset. Skipping the test.");
        return;
    };
    let started = Instant::now();
    let files = common::map_files(&dir);
    let mut entities = 0;
    for path in &files {
        let text = std::fs::read_to_string(path).unwrap();
        let tiles = common::tiles_of(&text);
        let (_world, loaded, _) = common::load(&tiles, path, &text);
        entities += loaded.entities.len();
    }
    println!(
        "SS14 maps: {} files, {} entities, {:.2} s",
        files.len(),
        entities,
        started.elapsed().as_secs_f64()
    );
    assert!(!files.is_empty());
}
