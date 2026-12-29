"""Exercise the real macOS window on generated files in an isolated build.

Run from the checkout with npm dependencies installed, passing an optional
source tree (for example a git archive of the previous tag). No benchmark
commands, automatic triggers or test roots enter a distributed app.
"""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import statistics

ROOT = Path.cwd()
SOURCE = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else ROOT
if sys.platform != "darwin":
    raise SystemExit("This process sampler expects macOS.")
N = 100
FILES = 1000

# Measure the first frame containing results and the first completed frame,
# including Tauri events, React and layout. Drive the normal search handler.
EFFECT = """
  const bench = useRef({ run: 0, start: 0, first: -1, reported: false });
  useEffect(() => {
    if (!ready || !roots.length) return;
    const state = bench.current;
    if (phase === 'idle' && !state.run) {
      state.run++;
      state.start = window.performance.now();
      void startSearch();
      return;
    }
    if (rows.length && state.first < 0) {
      state.first = 0;
      requestAnimationFrame(() => {
        state.first = window.performance.now() - state.start;
      });
    }
    if (phase === 'finished' && !state.reported) {
      state.reported = true;
      requestAnimationFrame(async () => {
        const total = window.performance.now() - state.start;
        const ok = !!document.querySelector('.row') && rows.length === FILE_COUNT;
        if ([10, 50, RUN_COUNT].includes(state.run)) await new Promise(resolve => setTimeout(resolve, 500));
        await invoke('sample_frame', { run: state.run, first: state.first, total, ok });
        if (!ok || state.run === RUN_COUNT) return;
        state.run++;
        state.first = -1;
        state.reported = false;
        state.start = window.performance.now();
        void startSearch();
      });
    }
  }, [ready, phase, roots, rows]);
"""
REPORT = """
#[tauri::command]
fn sample_frame(app: tauri::AppHandle, run: usize, first: f64, total: f64, ok: bool) {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64();
    println!("FRAME {run} {first} {total} {ok} {stamp}");
    if !ok || run == RUN_COUNT {
        app.exit(if ok { 0 } else { 1 });
    }
}
"""


def build(directory, data):
    for name in ("src", "src-tauri", "assets", "languages"):
        shutil.copytree(SOURCE / name, directory / name,
                        ignore=shutil.ignore_patterns("target", "gen", "node_modules"))
    for name in ("index.html", "package.json", "tsconfig.json"):
        shutil.copy2(SOURCE / name, directory / name)
    config = directory / "src-tauri/tauri.conf.json"
    info = json.loads(config.read_text())
    info["app"]["windows"][0]["incognito"] = True
    info["identifier"] = "com.gokcol.tappfind.benchmark"
    info["app"]["windows"][0]["title"] = "Tapp Find · Synthetic search benchmark"
    config.write_text(json.dumps(info))
    manifest = directory / "src-tauri/Cargo.toml"
    manifest.write_text(manifest.read_text().replace("[package]", "[package]\nautobins = false") +
                        '\n[[bin]]\nname = "tapp-benchmark"\npath = "src/main.rs"\n')
    rust = directory / "src-tauri/src/main.rs"
    src = rust.read_text().replace("fn main() {", REPORT.replace("RUN_COUNT", str(N)) + "\nfn main() {")
    rust.write_text(src.replace("            home,", "            sample_frame,\n            home,"))
    # Pin the only allowed scope and disable any index restoration for this run.
    main = directory / "src/main.tsx"
    main.write_text("localStorage.setItem('myfind-roots', JSON.stringify([" + json.dumps(str(data)) + "]));\n"
                    "localStorage.setItem('tapp-index-folders', '[]');\n" + main.read_text())
    draft = directory / "src/components/useSearchDraft.tsx"
    draft.write_text(draft.read_text().replace("mode: 'hybrid', ...ruleDefaults", "mode: 'thorough', ...ruleDefaults"))
    layout = directory / "src/components/AppLayout.tsx"
    bootstrap = EFFECT.replace("FILE_COUNT", str(FILES + 1)).replace("RUN_COUNT", str(N))
    layout.write_text(layout.read_text().replace("  function restoreResults()", bootstrap + "\n  function restoreResults()"))
    # Compile a separate binary and share dependencies with the release build.
    subprocess.run([str(ROOT / "node_modules/.bin/vite"), "build"], cwd=directory, check=True)
    subprocess.run(["cargo", "build", "--manifest-path", "src-tauri/Cargo.toml", "--locked", "--release",
                    "--features", "tauri/custom-protocol", "--target-dir", str(ROOT / "src-tauri/target")],
                   cwd=directory, check=True)
    return shutil.copy2(ROOT / "src-tauri/target/release/tapp-benchmark", directory / "tapp-benchmark")


def snapshot(pid=None):
    lines = subprocess.check_output(["ps", "-axo", "pid=,rss=,comm="], text=True).splitlines()
    rows = (line.strip().split(None, 2) for line in lines)
    return {int(p): (int(rss), Path(command).name) for p, rss, command in rows
            if int(p) == pid or "com.apple.WebKit." in command}


def measure(binary):
    before = snapshot()
    proc = subprocess.Popen([binary], stdout=subprocess.PIPE, text=True)
    samples, stamps = [], []
    deadline = time.monotonic() + 90
    try:
        while proc.poll() is None:
            if time.monotonic() > deadline:
                raise TimeoutError("Timed out waiting for the benchmark window")
            current = snapshot(proc.pid)
            stamps.append(time.time())
            samples.append({pid: row for pid, row in current.items() if pid not in before})
            time.sleep(.08)
        frames = [s.split() for s in proc.stdout.read().splitlines() if s.startswith("FRAME ")]
        if proc.returncode or len(frames) != N or not all(f[4] == "true" for f in frames):
            raise RuntimeError(f"Expected {N} completed searches, got {len(frames)}. Last record: {frames[-1:]}")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()
    time.sleep(1)  # Allow WebKit helpers to exit.
    after = snapshot()
    # Exclude unrelated processes that existed before launch or remain after exit.
    gone = {p: "tapp-benchmark" if p == proc.pid else row[1] for sample in samples for p, row in sample.items() if p not in after}
    print("New processes that exited with the test:", sorted(gone.values()))
    totals = [sum(row[0] for p, row in sample.items() if p in gone) / 1024 for sample in samples]
    print("First frame / completed frame (ms), first search:", frames[0][2:4],
          "repeated medians:", [statistics.median(float(f[i]) for f in frames[1:]) for i in (2, 3)])
    if not any("WebContent" in name for name in gone.values()):
        print("No distinct WebContent sample. Do not treat the RSS as whole-window memory.")
    print("RSS MiB sampled peak:", max(totals), "samples:", len(totals))
    for n in (10, 50, N):
        stamp = float(frames[n-1][5])
        held = [v for t, v in zip(stamps, totals) if stamp - .35 <= t < stamp]
        print("RSS MiB after", n, "searches:", statistics.median(held) if held else "no sample")


(ROOT / "artifacts").mkdir(exist_ok=True)
with tempfile.TemporaryDirectory(prefix="desktop-", dir=ROOT / "artifacts") as tmp:
    work = Path(tmp)
    folder = work / "sample"
    folder.mkdir()
    for i in range(FILES):
        (folder / f"report-{i:04d}.txt").write_text("Annual budget\n")
    executable = build(work, folder)
    for _ in range(int(os.environ.get("TAPP_BENCH_ROUNDS", "1"))):
        measure(executable)
