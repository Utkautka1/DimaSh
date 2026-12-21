#!/usr/bin/env bash
# Воспроизводимый бенчмарк dimash против установленных shell (cold/warm start, пайпы, тяжёлые команды, RSS).
# Использование: scripts/bench-shells.sh [runs]
set -euo pipefail

RUNS="${1:-30}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIMASH_BIN="${ROOT}/target/release/dimash"

if [[ ! -x "${DIMASH_BIN}" ]]; then
    echo "Сборка release-бинарника dimash..."
    cargo build --release -p dimash-cli --manifest-path "${ROOT}/Cargo.toml"
fi

python3 - "${DIMASH_BIN}" "${RUNS}" <<'PY'
import shutil, statistics, subprocess, sys, time

dimash_bin = sys.argv[1]
runs = int(sys.argv[2])

candidates = [
    ("dimash", [dimash_bin, "--no-config", "-c"]),
]
for name, flags in [
    ("sh", ["-c"]),
    ("bash", ["--norc", "--noprofile", "-c"]),
    ("zsh", ["-f", "-c"]),
    ("fish", ["--no-config", "-c"]),
]:
    path = shutil.which(name)
    if path:
        candidates.append((name, [path, *flags]))

branch_cmd = {
    "dimash": "let x = 42; if $x == 42 { true } else { false }",
    "sh": "x=42; if [ $x -eq 42 ]; then true; else false; fi",
    "bash": "x=42; if [ $x -eq 42 ]; then true; else false; fi",
    "zsh": "x=42; if (( x == 42 )); then true; else false; fi",
    "fish": "set x 42; if test $x -eq 42; true; else; false; end",
}

heavy_script_cmd = {
    "dimash": "; ".join([f"let v{i} = {i}; if $v{i} == {i} {{ true }} else {{ false }}" for i in range(40)]),
    "sh": "; ".join([f"v{i}={i}; if [ $v{i} -eq {i} ]; then true; else false; fi" for i in range(40)]),
    "bash": "; ".join([f"v{i}={i}; if [ $v{i} -eq {i} ]; then true; else false; fi" for i in range(40)]),
    "zsh": "; ".join([f"v{i}={i}; if (( v{i} == {i} )); then true; else false; fi" for i in range(40)]),
    "fish": "; ".join([f"set v{i} {i}; if test $v{i} -eq {i}; true; else; false; end" for i in range(40)]),
}

scenarios = [
    ("cold_start", lambda n: "true", 0),
    ("warm_start", lambda n: "true", 10),
    ("echo_pipeline", lambda n: "printf 'hello world\\n' | wc -c", 3),
    ("branch_and_var", lambda n: branch_cmd.get(n), 3),
    ("heavy_pipeline", lambda n: "seq 1 50000 | grep -c 999", 2),
    ("heavy_script", lambda n: heavy_script_cmd.get(n), 2),
]

def bench_ms(cmd, warmup):
    for _ in range(warmup):
        subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
    times = []
    for _ in range(runs):
        t0 = time.perf_counter()
        res = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=10, check=False)
        elapsed = (time.perf_counter() - t0) * 1000.0
        if res.returncode != 0:
            return None
        times.append(elapsed)
    times.sort()
    p95 = times[min(len(times) - 1, int(len(times) * 0.95))]
    return statistics.median(times), p95

print(f"Benchmarks ({runs} runs each, lower is better):\n")
for scen, fn, warmup in scenarios:
    print(f"### {scen}")
    print("| shell | median (ms) | p95 (ms) |")
    print("|-------|------------:|---------:|")
    for name, prefix in candidates:
        code = fn(name)
        if not code:
            continue
        result = bench_ms([*prefix, code], warmup)
        if result is None:
            print(f"| `{name}` | error | error |")
        else:
            med, p95 = result
            print(f"| `{name}` | {med:.2f} | {p95:.2f} |")
    print()

proc = subprocess.Popen(
    [dimash_bin, "--no-config", "-c", "sleep 0.2"],
    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
)
time.sleep(0.05)
rss_kb = None
try:
    with open(f"/proc/{proc.pid}/status", "r", encoding="utf-8") as fh:
        for line in fh:
            if line.startswith("VmRSS:"):
                rss_kb = int(line.split()[1])
                break
except FileNotFoundError:
    pass
proc.wait()
if rss_kb is not None:
    print(f"dimash VmRSS (approx): {rss_kb / 1024:.2f} MB ({rss_kb} kB)")
PY
