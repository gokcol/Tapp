//! Replay coalesced events without OS notification or debounce delays.
//! Set TAPP_BENCH_FULL_REFRESH to reproduce the v2.0.1 directory strategy.
use super::*;
use std::fs;

#[test]
#[ignore = "creates 5,020 documents for a release benchmark"]
fn benchmark_directory_move() {
    let _guard = local::TEST_INDEX.lock().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join(local::FILE);
    let root = tmp.path().join("work");
    let mut old = root.join("draft");
    let mut new = root.join("final");
    fs::create_dir_all(&old).unwrap();
    for (folder, count) in [(&root, 5000), (&old, 20)] {
        for i in 0..count {
            fs::write(folder.join(format!("note-{i}.txt")), "test document").unwrap();
        }
    }
    let roots = std::slice::from_ref(&root);
    let schedule = Schedule::new(Policy::default(), Service::default().activity).unwrap();
    let stop = AtomicBool::new(false);
    sweep(&db, roots, None, &stop, &Shared::default(), &schedule).unwrap();
    let full = std::env::var_os("TAPP_BENCH_FULL_REFRESH").is_some();
    let mut times = Vec::new();
    for i in 0..6 {
        fs::rename(&old, &new).unwrap();
        let progress = Shared::default();
        let paths = (!full).then(|| HashSet::from([old.clone(), new.clone()]));
        let start = Instant::now();
        sweep(&db, roots, paths, &stop, &progress, &schedule).unwrap();
        if i > 0 {
            times.push(start.elapsed());
        }
        let p = progress.lock().unwrap();
        assert!(p.error.is_empty(), "{}", p.error);
        assert_eq!(p.updated, 20);
        assert_eq!(p.checked, if full { 5020 } else { 20 });
        let (docs, _, entries, ready) = local::stats(&db);
        assert_eq!((docs, entries, ready.len()), (5020, 5022, 1));
        std::mem::swap(&mut old, &mut new);
    }
    times.sort_unstable();
    println!(
        "20-file move in 5,020 documents, full={full}, median {:?}, runs {times:?}",
        times[2]
    );
}
