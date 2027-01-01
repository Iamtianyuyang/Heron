use std::fs;
use std::process::ExitCode;

use crate::inventory;
use crate::{
    check_file_sizes, check_upward_imports, load_rules, load_verdicts, walk_sources, Report,
    FILE_SIZE_LIMIT,
};

/// 自检：在临时目录里造一棵小树，验证「反向依赖一定会被报出来」。
pub fn run() -> ExitCode {
    let dir = std::env::temp_dir().join(format!("layers-check-selftest-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let put = |rel: &str, text: &str| {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("建自检目录");
        }
        fs::write(&path, text).expect("写自检文件");
    };
    put(
        "crates/demo/src/lib.rs",
        "pub mod app;\npub mod infra;\npub mod view;\n",
    );
    put("crates/demo/src/app.rs", "pub struct Thing;\n");
    put(
        "crates/demo/src/infra.rs",
        "use crate::app::Thing;\n\npub fn leak(_: Thing) {}\n",
    );
    put(
        "crates/demo/src/view.rs",
        "use crate::app::Thing;\n\npub fn show(_: &Thing) {}\n",
    );
    put(
        "architecture/layers.tsv",
        "infrastructure\tcrates/demo/\tdemo\t自检用",
    );
    put(
        "architecture/zones.tsv",
        "application\tcrates/demo/src/app.rs\tdemo-app\t\ninfrastructure\tcrates/demo/src/infra.rs\tdemo-infra\t\npresentation\tcrates/demo/src/view.rs\tdemo-view\t",
    );
    let mut oversized = String::new();
    for index in 0..=FILE_SIZE_LIMIT {
        oversized.push_str(&format!("// 第 {index} 行\n"));
    }
    put("crates/demo/src/oversized.rs", &oversized);

    let mut report = Report::new();
    let rules = load_rules(&dir, &mut report);
    let mut files = Vec::new();
    walk_sources(&dir, &mut files);
    let verdicts = load_verdicts(&dir, &rules, &files, &mut report);
    check_upward_imports(&dir, &files, &verdicts, &mut report);
    check_file_sizes(&dir, &files, &mut report);
    let _ = fs::remove_dir_all(&dir);

    let upward: Vec<&String> = report
        .hard
        .iter()
        .filter(|m| m.starts_with("上行依赖"))
        .collect();
    let too_long: Vec<&String> = report
        .hard
        .iter()
        .filter(|m| m.starts_with("文件超过"))
        .collect();
    let size_ok = too_long.len() == 1 && too_long[0].contains("oversized.rs");
    println!(
        "自检：{} 处超长文件被报出（应为 1 处，指向 oversized.rs）",
        too_long.len()
    );
    for item in &too_long {
        println!("  - {item}");
    }
    // 深层导入自检：直写、花括号组、别名三种写法都要被抓到
    let deep_dir = std::env::temp_dir().join(format!("layers-check-deep-{}", std::process::id()));
    let _ = fs::remove_dir_all(&deep_dir);
    let put_deep = |rel: &str, text: &str| {
        let path = deep_dir.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("建自检目录");
        }
        fs::write(&path, text).expect("写自检文件");
    };
    put_deep(
        "crates/alpha/src/lib.rs",
        "pub mod inner;\npub use inner::run;\n",
    );
    put_deep(
        "crates/alpha/src/inner.rs",
        "pub fn run() {}\npub struct Hidden;\n",
    );
    put_deep("crates/beta/src/lib.rs", "pub fn run() {}\n");
    put_deep(
        "crates/beta/src/bad.rs",
        "use alpha::inner::run;\nuse alpha::{inner::run as again};\nuse alpha::{inner as _, inner::Hidden};\n",
    );
    let mut deep_files = Vec::new();
    walk_sources(&deep_dir, &mut deep_files);
    let mut deep_surface = std::collections::BTreeMap::new();
    deep_surface.insert(
        "alpha".to_string(),
        inventory::public_surface(&deep_dir.join("crates/alpha")),
    );
    deep_surface.insert(
        "beta".to_string(),
        inventory::public_surface(&deep_dir.join("crates/beta")),
    );
    let deep = inventory::deep_imports(&deep_dir, &deep_files, &deep_surface);
    let _ = fs::remove_dir_all(&deep_dir);
    let deep_ok = deep.len() == 3 && deep.iter().all(|line| line.contains("bad.rs"));
    println!(
        "自检：{} 条深层导入被报出（应为 3 条，全部指向 bad.rs）",
        deep.len()
    );
    for item in &deep {
        println!("  - {item}");
    }
    let ok = upward.len() == 1 && upward[0].contains("infra.rs") && size_ok && deep_ok;
    println!(
        "自检：{} 处反向依赖被报出（应为 1 处，指向 infra.rs）",
        upward.len()
    );
    for item in &upward {
        println!("  - {item}");
    }
    if ok {
        println!("自检结果: 通过");
        ExitCode::SUCCESS
    } else {
        println!("自检结果: 失败");
        ExitCode::FAILURE
    }
}
