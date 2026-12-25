//! Replays a dense content search, including the cost of serializing batches.
//! An optional output directory receives only generated test data for UI replay.
use super::*;

#[test]
#[ignore = "creates 10,000 synthetic documents for a release-mode measurement"]
fn benchmark_preview_payload() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("Project");
    std::fs::create_dir(&root).unwrap();
    let line = "During the monthly planning meeting, we reviewed the annual budget for the next fiscal year and approved the revised proposal.\n";
    let text = line.repeat(5);
    for i in 0..10_000 {
        std::fs::write(root.join(format!("Report-{i:05}.txt")), &text).unwrap();
    }
    let mut q = query(root.to_string_lossy().into());
    q.rules.push(Rule {
        field: "content".into(),
        op: "contains".into(),
        value: "annual budget".into(),
    });
    let mut times = Vec::new();
    let mut first = Vec::new();
    let mut sizes = Vec::new();
    for i in 0..6 {
        let mut bytes = 0;
        let mut count = 0;
        let mut rows_seen = 0;
        let start = Instant::now();
        super::super::run(
            q.clone(),
            validate(&q).unwrap(),
            Arc::new(AtomicBool::new(false)),
            |event| {
                match &event {
                    SearchEvent::Batch { rows, .. } => {
                        if !rows.is_empty() && rows_seen == 0 && i > 0 {
                            first.push(start.elapsed());
                        }
                        rows_seen += rows.len();
                    }
                    SearchEvent::Done {
                        count: n, skipped, ..
                    } => {
                        count = *n;
                        assert_eq!(*skipped, 0);
                    }
                }
                bytes += serde_json::to_vec(&event).unwrap().len();
            },
        );
        if i > 0 {
            times.push(start.elapsed());
            sizes.push(bytes);
        }
        assert_eq!((count, rows_seen), (10_000, 10_000));
    }
    times.sort_unstable();
    first.sort_unstable();
    sizes.sort_unstable();
    println!(
        "10,000 files × 5 hits: first {:?}, total {:?}, {} bytes",
        first[2], times[2], sizes[2]
    );
    // Measure flag-to-completion latency after the first real batch. This
    // excludes UI dispatch and does not simulate a blocked external drive.
    let mut stops = Vec::new();
    for _ in 0..5 {
        let flag = Arc::new(AtomicBool::new(false));
        let mut stopped = None;
        super::super::run(
            q.clone(),
            validate(&q).unwrap(),
            flag.clone(),
            |event| match event {
                SearchEvent::Batch { rows, .. } if !rows.is_empty() && stopped.is_none() => {
                    stopped = Some(Instant::now());
                    flag.store(true, Ordering::Relaxed);
                }
                SearchEvent::Done {
                    cancelled, count, ..
                } => {
                    assert!(cancelled && count < 10_000);
                    stops.push(stopped.unwrap().elapsed());
                }
                _ => {}
            },
        );
    }
    stops.sort_unstable();
    println!(
        "Engine cancellation after first batch, median {:?}, max {:?}",
        stops[2], stops[4]
    );
    if let Some(dir) = std::env::var_os("TAPP_BENCH_REPLAY") {
        let f = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(Path::new(&dir).join("preview.ndjson"))
            .unwrap();
        let mut out = std::io::BufWriter::new(f);
        use std::io::Write;
        super::super::run(
            q.clone(),
            validate(&q).unwrap(),
            Arc::new(AtomicBool::new(false)),
            |event| {
                if let SearchEvent::Batch { rows, .. } = event {
                    for row in rows {
                        serde_json::to_writer(&mut out, row).unwrap();
                        writeln!(out).unwrap();
                    }
                }
            },
        );
        out.flush().unwrap();
    }
}
