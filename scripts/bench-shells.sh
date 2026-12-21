#!/usr/bin/env bash
# Воспроизводимый бенчмарк dimash против установленных shell (cold start, пайпы, RSS).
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
import os, shutil, statistics, subprocess, sys, time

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

scenarios = [
    ("cold_start", "true"),
    ("echo_pipeline", "printf 'hello world\\n' | wc -c"),
    ("branch_and_var", None),
]

branch_cmd = {
    "dimash": "let x = 42; if $x == 42 { true } else { false }",
    "sh": "x=42; if [ $x -eq 42 ]; then true; else false; fi",
    "bash": "x=42; if [ $x -eq 42 ]; then true; else false; fi",
    "zsh": "x=42; if (( x == 42 )); then true; else false; fi",
    "fish": "set x 42; if test $x -eq 42; true; else; false; end",
}

def bench_ms(cmd):
    times = []
    # Warm-up
    for _ in range(3):
        subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
    for _ in range(runs):
        t0 = time.perf_counter()
        res = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5, check=False)
        elapsed = (time.perf_counter() - t0) * 1000.0
        if res.returncode != 0:
            return None
        times.append(elapsed)
    times.sort()
    p95 = times[min(len(times) - 1, int(len(times) * 0.95))]
    return statistics.median(times), p95

print(f"Benchmarks ({runs} runs each, lower is better):")
print()
for scen, default_code in scenarios:
    print(f"### {scen}")
    print("| shell | median (ms) | p95 (ms) |")
    print("|-------|------------:|---------:|")
    for name, prefix in candidates:
        code = default_code if default_code is not None else branch_cmd.get(name)
        if not code:
            continue
        result = bench_ms([*prefix, code])
        if result is None:
            print(f"| `{name}` | error | error |")
        else:
            med, p95 = result
            print(f"| `{name}` | {med:.2f} | {p95:.2f} |")
    print()

# Measure idle RSS of dimash -c 'sleep 0.1'
proc = subprocess.Popen(
    [dimash_bin, "--no-config", "-c", "sleep 0.2"],
    stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL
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
