#!/usr/bin/env bash
# Честный и показательный стресс-тест dimash против sh, bash, zsh и fish.
# В отличие от коротких 1–3 мс тестов (где доминирует шум планировщика ОС),
# здесь используются тяжёлые сценарии на 100+ команд и сотни тысяч строк.
# Использование: scripts/bench-stress.sh [runs]
set -euo pipefail

RUNS="${1:-20}"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIMASH_BIN="${ROOT}/target/release/dimash"

if [[ ! -x "${DIMASH_BIN}" ]]; then
    cargo build --release -p dimash-cli --manifest-path "${ROOT}/Cargo.toml"
fi

python3 - "${DIMASH_BIN}" "${RUNS}" <<'PY'
import shutil, statistics, subprocess, sys, time

dimash_bin = sys.argv[1]
runs = int(sys.argv[2])

candidates = [("dimash", [dimash_bin, "--no-config", "-c"])]
for name, flags in [
    ("sh", ["-c"]),
    ("bash", ["--norc", "--noprofile", "-c"]),
    ("zsh", ["-f", "-c"]),
    ("fish", ["--no-config", "-c"]),
]:
    path = shutil.which(name)
    if path:
        candidates.append((name, [path, *flags]))

def make_vars(n, shell):
    if shell == "dimash":
        return "; ".join([f"let v{i} = {i}; if $v{i} == {i} {{ true }} else {{ false }}" for i in range(n)])
    if shell in ("sh", "bash"):
        return "; ".join([f"v{i}={i}; if [ $v{i} -eq {i} ]; then true; else false; fi" for i in range(n)])
    if shell == "zsh":
        return "; ".join([f"v{i}={i}; if (( v{i} == {i} )); then true; else false; fi" for i in range(n)])
    if shell == "fish":
        return "; ".join([f"set v{i} {i}; if test $v{i} -eq {i}; true; else; false; end" for i in range(n)])

def make_printf_burst(n, shell):
    return "; ".join([f"printf 'item-%d\\n' {i}" for i in range(n)])

scenarios = [
    ("printf_100 (in-process builtin)", lambda n: make_printf_burst(100, n), 2),
    ("printf_pipe_wc (single)", lambda n: "printf 'hello world\\n' | wc -c", 5),
    ("script_400_vars (400 lets + if)", lambda n: make_vars(400, n), 2),
    ("script_1000_vars (1000 lets + if)", lambda n: make_vars(1000, n), 2),
    ("pipe_200k (seq 200k | grep -c)", lambda n: "seq 1 200000 | grep -c 999", 2),
    ("pipeline_3stage (seq 50k | grep | wc -l)", lambda n: "seq 1 50000 | grep 99 | wc -l", 2),
]

def bench_ms(cmd, warmup):
    for _ in range(warmup):
        subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
    times = []
    for _ in range(runs):
        t0 = time.perf_counter_ns()
        res = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=15, check=False)
        elapsed = (time.perf_counter_ns() - t0) / 1e6
        if res.returncode != 0:
            return None
        times.append(elapsed)
    times.sort()
    p95 = times[min(len(times) - 1, int(len(times) * 0.95))]
    return statistics.median(times), times[0], p95

print(f"Stress benchmarks ({runs} runs each, lower is better):\n")
for title, fn, warmup in scenarios:
    print(f"### {title}")
    print("| shell | median (ms) | min (ms) | p95 (ms) |")
    print("|-------|------------:|---------:|---------:|")
    for name, prefix in candidates:
        code = fn(name)
        res = bench_ms([*prefix, code], warmup)
        if res is None:
            print(f"| `{name}` | error | error | error |")
        else:
            med, mn, p95 = res
            print(f"| `{name}` | {med:.2f} | {mn:.2f} | {p95:.2f} |")
    print()
PY
