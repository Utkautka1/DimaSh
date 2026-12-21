//! Бенчмарк p95 отклика подсветки синтаксиса (`Highlighter`), проверки рисков
//! `GuardEngine` и дифференциальной перерисовки (`DiffRenderer`).
//!
//! Целевой порог из `TZ.md` и `TODO.md` — `p95 <= 2 мс` (2000 мкс).
//! Запуск с выводом статистики:
//! `cargo test --release -p dimash-line --test bench_render_highlight -- --nocapture`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::hint::black_box;
use std::time::{Duration, Instant};

use dimash_context::{GuardEngine, GuardMode};
use dimash_line::{ColorTheme, DiffRenderer, Highlighter};

/// Максимально допустимый p95-отклик подсветки и перерисовки строки (NFR).
const P95_BUDGET: Duration = Duration::from_micros(2_000);

/// Число прогревочных прогонов до начала замера.
const WARMUP_ITERS: usize = 50;

/// Число измеряемых итераций для устойчивой оценки перцентиля p95.
const SAMPLE_ITERS: usize = 1_000;

/// Набор реалистичных команд для имитации интерактивного ввода.
const SAMPLES: &[&str] = &[
    "echo \"привет мир\" | grep мир | head -n 5 # комментарий",
    "let msg = \"value\"; if true { ls -la /tmp && echo $msg }",
    "dd if=/dev/zero of=/dev/sda bs=4M",
    "echo $(rm -rf /) && cargo test --workspace",
];

/// Выполняет один цикл подсветки, ANSI-рендера и дифференциальной перерисовки.
fn run_frame(
    highlighter: &Highlighter,
    guard: &GuardEngine,
    renderer: &mut DiffRenderer,
    input: &str,
) -> usize {
    let spans = highlighter.highlight(input, Some(guard), true, is_known_cmd);
    let ansi = highlighter.render_ansi(input, &spans);
    let cursor = input.chars().count();
    let patch = renderer.render_diff(&ansi, cursor);
    black_box(patch.len())
}

/// Упрощённый предикат известных команд без обращений к файловой системе.
fn is_known_cmd(cmd: &str) -> bool {
    matches!(cmd, "echo" | "grep" | "head" | "ls" | "cargo" | "dd" | "rm")
}

/// Вычисляет перцентиль по отсортированному списку длительностей.
fn percentile(sorted: &[Duration], pct: usize) -> Duration {
    let idx = (sorted.len().saturating_sub(1) * pct) / 100;
    sorted[idx]
}

#[test]
fn highlight_and_diff_render_p95_under_2ms() {
    let highlighter = Highlighter::new(ColorTheme::default());
    let guard = GuardEngine::new(GuardMode::Warn);
    let mut renderer = DiffRenderer::new();

    for i in 0..WARMUP_ITERS {
        let input = SAMPLES[i % SAMPLES.len()];
        black_box(run_frame(&highlighter, &guard, &mut renderer, input));
    }

    let mut samples = Vec::with_capacity(SAMPLE_ITERS);
    for i in 0..SAMPLE_ITERS {
        let input = SAMPLES[i % SAMPLES.len()];
        let start = Instant::now();
        let len = run_frame(&highlighter, &guard, &mut renderer, input);
        let elapsed = start.elapsed();
        black_box(len);
        samples.push(elapsed);
    }

    samples.sort_unstable();
    let min = percentile(&samples, 0);
    let p50 = percentile(&samples, 50);
    let p95 = percentile(&samples, 95);
    let p99 = percentile(&samples, 99);
    let max = percentile(&samples, 100);

    eprintln!(
        "highlight+guard+diff ({SAMPLE_ITERS} iters): min={min:?} p50={p50:?} p95={p95:?} p99={p99:?} max={max:?}"
    );
    assert!(
        p95 <= P95_BUDGET,
        "p95 отклика подсветки + перерисовки ({p95:?}) превысил бюджет {P95_BUDGET:?}"
    );
}
