//! 性能基线：在同一个可重复 fixture 上量四个动作的真实耗时。
//!
//! 用法（Git Bash，在仓库根）：
//!     bash tools/perf/make_fixture.sh /tmp/heron-perf-fixture docs/build/heron-architecture-zh.pdf
//!     cargo run -q --release --manifest-path tools/perf-check/Cargo.toml -- /tmp/heron-perf-fixture 3
//!
//! 每个动作跑 `runs` 次（默认 3），打印每次耗时与中位数。测量口径与局限见 docs/perf.md。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use heron_app::search::search_project;
use heron_app::session::open_project;
use heron_editor::EditorDocument;
use heron_pdf::{PdfDocument, RenderOptions};

fn main() {
    let mut args = std::env::args().skip(1);
    let fixture = match args.next() {
        Some(path) => PathBuf::from(path),
        None => {
            eprintln!("用法: perf-check <fixture 目录> [轮数]");
            std::process::exit(2);
        }
    };
    let runs: usize = args
        .next()
        .and_then(|value| value.parse().ok())
        .filter(|value| *value > 0)
        .unwrap_or(3);

    if !fixture.is_dir() {
        eprintln!("错误：fixture 目录不存在：{}", fixture.display());
        std::process::exit(2);
    }

    println!("fixture: {}", fixture.display());
    println!("轮数: {runs}（每轮都是冷启动，数据目录每轮重建）\n");

    let mut rows: Vec<(&str, Vec<Duration>)> = Vec::new();

    rows.push(("打开项目（会话 + 注册表 + 索引）", measure(runs, || {
        let data_dir = fresh_data_dir("open");
        open_project(&fixture, &data_dir)
            .map(|_| ())
            .map_err(|error| error.to_string())
    })));

    rows.push(("全文搜索（含结果集上限 200）", measure(runs, || {
        search_project(&fixture, "收敛速度", Some(200))
            .map(|hits| {
                if hits.is_empty() {
                    panic!("fixture 里没有命中，搜索计时无效");
                }
            })
            .map_err(|error| error.to_string())
    })));

    let code_file = largest_file(&fixture.join("code"), "rs").expect("fixture 里没有 code/*.rs");
    rows.push(("代码文件加载", measure(runs, || {
        EditorDocument::open(&code_file).map(|_| ()).map_err(|error| error.to_string())
    })));

    let pdf_path = fixture.join("papers").join("paper.pdf");
    if pdf_path.is_file() {
        rows.push(("PDF 打开并渲染第 1 页", measure(runs, || {
            PdfDocument::open_with_limit(&pdf_path, 64 * 1024 * 1024)
                .and_then(|pdf| pdf.render_page(0, RenderOptions::default()))
                .map(|_| ())
                .map_err(|error| error.to_string())
        })));
    } else {
        println!("（fixture 里没有 papers/paper.pdf，跳过 PDF 计时）");
    }

    println!("\n动作                                    中位数      各轮");
    for (label, samples) in &rows {
        let mut sorted = samples.clone();
        sorted.sort();
        let median = sorted[sorted.len() / 2];
        let list = samples
            .iter()
            .map(|sample| format!("{:.1}", millis(*sample)))
            .collect::<Vec<_>>()
            .join(" / ");
        println!("{label:<38} {:>8.1} ms  {list} ms", millis(median));
    }

    let total: Duration = rows
        .iter()
        .filter_map(|(_, samples)| {
            let mut sorted = samples.clone();
            sorted.sort();
            sorted.get(sorted.len() / 2).copied()
        })
        .sum();
    println!("\n四项中位数合计: {:.1} ms", millis(total));
}

fn millis(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn measure(runs: usize, mut action: impl FnMut() -> Result<(), String>) -> Vec<Duration> {
    let mut samples = Vec::with_capacity(runs);
    for _ in 0..runs {
        let started = Instant::now();
        if let Err(error) = action() {
            eprintln!("测量失败：{error}");
            std::process::exit(1);
        }
        samples.push(started.elapsed());
        println!("  {:.1} ms", millis(*samples.last().unwrap()));
    }
    samples
}

/// 每轮都换一个空数据目录，避免上一轮的数据库缓存影响这一轮。
fn fresh_data_dir(prefix: &str) -> PathBuf {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let index = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("heron-perf-{prefix}-{}-{index}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("无法创建数据目录");
    dir
}

fn largest_file(dir: &Path, extension: &str) -> Option<PathBuf> {
    let mut best: Option<(u64, PathBuf)> = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some(extension) {
            continue;
        }
        let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
        if best.as_ref().map(|(current, _)| size > *current).unwrap_or(true) {
            best = Some((size, path));
        }
    }
    best.map(|(_, path)| path)
}
