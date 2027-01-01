//! Heron 三层架构检查器。
//!
//! 单一事实来源是 `architecture/layers.tsv`（位置 → 层）和
//! `architecture/files.tsv`（每个文件的职责判定）。本工具做四件事：
//!
//! 1. 覆盖率：每个源码文件都必须恰好命中一条位置规则。
//! 2. 归位差距：文件的职责层与它所在位置的层不一致 → 待搬迁清单。
//! 3. 上行依赖：低层文件不得引用高层模块（`crate::…` 解析到真实文件后比较层）。
//! 4. crate 依赖：crate 之间的依赖方向不得向上。
//!
//! 只用 std，不引入第三方依赖，任何机器上 `cargo run` 即可执行。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::ExitCode;

mod inventory;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Layer {
    Infrastructure,
    Application,
    Presentation,
}

impl Layer {
    fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "infrastructure" => Some(Self::Infrastructure),
            "application" => Some(Self::Application),
            "presentation" => Some(Self::Presentation),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Infrastructure => "infrastructure",
            Self::Application => "application",
            Self::Presentation => "presentation",
        }
    }

    /// 数字越大越高。低层不得引用高层。
    fn rank(self) -> u8 {
        match self {
            Self::Infrastructure => 1,
            Self::Application => 2,
            Self::Presentation => 3,
        }
    }
}

struct Rule {
    prefix: String,
    layer: Layer,
    zone: String,
}

struct Verdict {
    layer: Layer,
    zone: String,
    origin: String,
}

struct Report {
    hard: Vec<String>,
    backlog: Vec<String>,
    warnings: Vec<String>,
}

impl Report {
    fn new() -> Self {
        Self {
            hard: Vec::new(),
            backlog: Vec::new(),
            warnings: Vec::new(),
        }
    }
}

pub(crate) fn read_text(path: &Path) -> String {
    match fs::read(path) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(_) => String::new(),
    }
}

pub(crate) fn normalise(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let mut out = String::new();
    for part in relative.components() {
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(&part.as_os_str().to_string_lossy());
    }
    out
}

/// 读一张 `layer<TAB>prefix<TAB>zone` 表。前缀越长越优先，便于「大类规则 + 单条例外」共存。
fn load_table(root: &Path, relative: &str, report: &mut Report) -> Vec<Rule> {
    let text = read_text(&root.join(relative));
    let mut rules = Vec::new();
    let mut seen = BTreeSet::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim_end();
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 3 {
            report.hard.push(format!(
                "{relative}:{}: 需要 layer/prefix/zone 三列，实际 {} 列",
                index + 1,
                fields.len()
            ));
            continue;
        }
        let Some(layer) = Layer::parse(fields[0]) else {
            report.hard.push(format!(
                "{relative}:{}: 未知层 `{}`",
                index + 1,
                fields[0].trim()
            ));
            continue;
        };
        let prefix = fields[1].trim().to_string();
        if !seen.insert(prefix.clone()) {
            report
                .hard
                .push(format!("{relative}:{}: 前缀 `{}` 重复", index + 1, prefix));
            continue;
        }
        rules.push(Rule {
            prefix,
            layer,
            zone: fields[2].trim().to_string(),
        });
    }
    rules.sort_by(|a, b| b.prefix.len().cmp(&a.prefix.len()));
    rules
}

fn load_rules(root: &Path, report: &mut Report) -> Vec<Rule> {
    load_table(root, "architecture/layers.tsv", report)
}

/// 先按目录/文件前缀（最长优先）匹配；前缀都不中时，才用 `*/xxx.rs` 这类后缀规则。
fn longest_match<'a>(rules: &'a [Rule], path: &str) -> Option<&'a Rule> {
    let prefix = rules
        .iter()
        .find(|rule| !rule.prefix.starts_with('*') && path.starts_with(&rule.prefix));
    prefix.or_else(|| {
        rules
            .iter()
            .find(|rule| match rule.prefix.strip_prefix('*') {
                Some(suffix) => !suffix.is_empty() && path.ends_with(suffix),
                None => false,
            })
    })
}

/// 职责判定：先看单文件例外（overrides.tsv），再看目录（zones.tsv），最后退回位置规则。
/// `files.tsv` 只是这张判定的生成物，不再作为输入。
fn load_verdicts(
    root: &Path,
    rules: &[Rule],
    files: &[String],
    report: &mut Report,
) -> BTreeMap<String, Verdict> {
    let zones = load_table(root, "architecture/zones.tsv", report);
    let overrides = load_table(root, "architecture/overrides.tsv", report);
    let mut verdicts = BTreeMap::new();
    for path in files {
        let (layer, zone, origin) = if let Some(rule) = longest_match(&overrides, path) {
            (rule.layer, rule.zone.clone(), "override".to_string())
        } else if let Some(rule) = longest_match(&zones, path) {
            (rule.layer, rule.zone.clone(), "zone".to_string())
        } else if let Some(rule) = longest_match(rules, path) {
            (rule.layer, rule.zone.clone(), "location".to_string())
        } else {
            report.hard.push(format!("职责表未覆盖: {path}"));
            continue;
        };
        verdicts.insert(
            path.clone(),
            Verdict {
                layer,
                zone,
                origin,
            },
        );
    }
    verdicts
}

fn source_extensions() -> [&'static str; 2] {
    ["rs", "go"]
}

fn walk_sources(root: &Path, out: &mut Vec<String>) {
    let mut pending: Vec<std::path::PathBuf> = Vec::new();
    for top in ["crates", "services"] {
        let path = root.join(top);
        if path.is_dir() {
            pending.push(path);
        }
    }
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if matches!(name.as_str(), "target" | ".git" | "node_modules") {
                    continue;
                }
                pending.push(path);
                continue;
            }
            let is_source = path
                .extension()
                .map(|ext| source_extensions().contains(&ext.to_string_lossy().as_ref()))
                .unwrap_or(false);
            if is_source {
                out.push(normalise(root, &path));
            }
        }
    }
    out.sort();
}

fn rule_for<'a>(path: &str, rules: &'a [Rule]) -> Option<&'a Rule> {
    rules
        .iter()
        .find(|rule| path == rule.prefix || path.starts_with(&rule.prefix))
}

fn layer_of(path: &str, rules: &[Rule]) -> Option<Layer> {
    rule_for(path, rules).map(|rule| rule.layer)
}

/// `crates/heron-gpui/src/app/pdf/schedule.rs` → `app::pdf::schedule`
fn module_path(path: &str) -> Option<(String, String)> {
    let rest = path.strip_prefix("crates/")?;
    let (krate, tail) = rest.split_once('/')?;
    let tail = tail.strip_prefix("src/").unwrap_or(tail);
    let tail = tail.strip_suffix(".rs")?;
    if tail.starts_with("tests/") || tail.starts_with("benches/") || tail.starts_with("examples/") {
        return Some((krate.to_string(), String::new()));
    }
    let segments: Vec<&str> = tail.split('/').collect();
    let trimmed = match segments.last().copied().unwrap_or("") {
        "mod" | "lib" | "main" => segments[..segments.len() - 1].to_vec(),
        _ => segments,
    };
    Some((krate.to_string(), trimmed.join("::")))
}

fn check_upward_imports(
    root: &Path,
    files: &[String],
    verdicts: &BTreeMap<String, Verdict>,
    report: &mut Report,
) {
    let mut modules: BTreeMap<(String, String), (String, Layer)> = BTreeMap::new();
    let mut layers: BTreeMap<String, Layer> = BTreeMap::new();
    for path in files {
        let Some(verdict) = verdicts.get(path) else {
            continue;
        };
        let layer = verdict.layer;
        layers.insert(path.clone(), layer);
        if let Some((krate, module)) = module_path(path) {
            modules.insert((krate, module), (path.clone(), layer));
        }
    }

    for path in files {
        let Some(own) = layers.get(path).copied() else {
            continue;
        };
        let Some((krate, _)) = module_path(path) else {
            continue;
        };
        let text = read_text(&root.join(path));
        for (line_no, line) in text.lines().enumerate() {
            for reference in split_crate_paths(line) {
                let mut segments: Vec<&str> = reference.split("::").collect();
                loop {
                    let candidate = segments.join("::");
                    if let Some((target_path, target_layer)) =
                        modules.get(&(krate.clone(), candidate.clone()))
                    {
                        if target_layer.rank() > own.rank() {
                            report.hard.push(format!(
                                "上行依赖 {}:{}: {} 层引用 {} 层 `{}`（{}）",
                                path,
                                line_no + 1,
                                own.as_str(),
                                target_layer.as_str(),
                                candidate,
                                target_path
                            ));
                        }
                        break;
                    }
                    if segments.pop().is_none() || segments.is_empty() {
                        break;
                    }
                }
            }
        }
    }
}

/// 抽取一行里所有 `crate::a::b` 形式的引用（忽略 `crate::{…}` 展开）。
fn split_crate_paths(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut index = 0;
    while let Some(found) = line[index..].find("crate::") {
        let start = index + found + "crate::".len();
        let mut end = start;
        while end < bytes.len() {
            let ch = bytes[end] as char;
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == ':' {
                end += 1;
            } else {
                break;
            }
        }
        let candidate = line[start..end].trim_end_matches(':');
        if !candidate.is_empty() {
            out.push(candidate.to_string());
        }
        index = end.max(start);
        if index >= line.len() {
            break;
        }
    }
    out
}

fn check_crate_dependencies(root: &Path, rules: &[Rule], report: &mut Report) {
    let Ok(entries) = fs::read_dir(root.join("crates")) else {
        return;
    };
    let crate_dirs: BTreeMap<String, String> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let manifest = read_text(&entry.path().join("Cargo.toml"));
            let declared = manifest
                .lines()
                .find_map(|line| {
                    line.strip_prefix("name = \"")
                        .and_then(|rest| rest.split('"').next())
                        .map(|value| value.to_string())
                })
                .unwrap_or_else(|| name.clone());
            (declared, format!("crates/{name}/"))
        })
        .collect();

    for (name, prefix) in &crate_dirs {
        let Some(own) = layer_of(prefix, rules) else {
            continue;
        };
        let manifest = read_text(&root.join("Cargo.toml"));
        let _ = manifest;
        let manifest = read_text(&root.join(prefix).join("Cargo.toml"));
        let mut section = String::new();
        for line in manifest.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                section = trimmed.trim_matches(['[', ']']).to_string();
                continue;
            }
            if !section.ends_with("dependencies") {
                continue;
            }
            let Some((dep, _)) = trimmed.split_once('=') else {
                continue;
            };
            let dep = dep.trim();
            if !dep.starts_with("heron-") {
                continue;
            }
            let Some(dep_prefix) = crate_dirs.get(dep) else {
                continue;
            };
            let Some(dep_layer) = layer_of(dep_prefix, rules) else {
                continue;
            };
            if dep_layer.rank() > own.rank() {
                report.hard.push(format!(
                    "crate 依赖上行：{}（{} 层）依赖 {}（{} 层），见 {}/Cargo.toml [{}]",
                    name,
                    own.as_str(),
                    dep,
                    dep_layer.as_str(),
                    prefix.trim_end_matches('/'),
                    section
                ));
            }
        }
    }
}

/// 文件体量的两条线：超过上限直接算硬违规，超过评审线记为待评审提示。
const FILE_SIZE_LIMIT: usize = 800;
const FILE_SIZE_REVIEW: usize = 600;

/// 文件体量检查。
///
/// 依据是 AGENTS.md「模块边界」第一条：单个文件不超过 800 行，超过 600 行要在
/// `architecture/README.md` 里有拆分评审结论。这里只拦上限，评审线只列提示——
/// 它们都已经有结论，靠提示兜住新冒出来的。
fn check_file_sizes(root: &Path, files: &[String], report: &mut Report) {
    let mut oversized: Vec<(usize, &str)> = Vec::new();
    let mut review: Vec<(usize, &str)> = Vec::new();
    for path in files {
        if !path.ends_with(".rs") {
            continue;
        }
        let lines = read_text(&root.join(path)).lines().count();
        if lines > FILE_SIZE_LIMIT {
            oversized.push((lines, path.as_str()));
        } else if lines > FILE_SIZE_REVIEW {
            review.push((lines, path.as_str()));
        }
    }
    oversized.sort_by(|left, right| right.0.cmp(&left.0));
    review.sort_by(|left, right| right.0.cmp(&left.0));
    for (lines, path) in oversized {
        report.hard.push(format!(
            "文件超过 {FILE_SIZE_LIMIT} 行（{lines} 行）: {path}"
        ));
    }
    for (lines, path) in review {
        report.warnings.push(format!(
            "文件 {lines} 行超过评审线 {FILE_SIZE_REVIEW} 行，需在 architecture/README.md 有拆分评审结论: {path}"
        ));
    }
}

/// 自检：在临时目录里造一棵小树，验证「反向依赖一定会被报出来」。
fn selftest() -> ExitCode {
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
    let ok = upward.len() == 1 && upward[0].contains("infra.rs") && size_ok;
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

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let mut root = std::env::current_dir().unwrap_or_default();
    let mut classify_mode = false;
    let mut inventory_mode = false;
    let mut strict = false;
    let mut baseline_mode = false;
    let mut baseline_write = false;
    let mut limit = 40usize;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                if let Some(value) = args.next() {
                    root = std::path::PathBuf::from(value);
                }
            }
            "--classify" => classify_mode = true,
            "--inventory" => inventory_mode = true,
            "--strict" => strict = true,
            "--baseline" => baseline_mode = true,
            "--baseline-write" => baseline_write = true,
            "--selftest" => return selftest(),
            "--limit" => {
                if let Some(value) = args.next() {
                    limit = value.parse().unwrap_or(40);
                }
            }
            "--help" | "-h" => {
                println!(
                    "用法: layers-check [--root DIR] [--classify] [--strict] [--limit N]\n\
                     --classify  重新生成 architecture/files.tsv（判定依据写在第四列）\n\
                     --inventory 生成 architecture/modules.tsv（文件体量、深层导入、依赖环、孤儿文件）\n\
                     --strict    归位差距也算失败（迁移完成后在 CI 使用）\n\
                     --selftest  在临时目录造一棵小树，验证反向依赖能被报出来\n\
                     --baseline       只拦基线之外的新违规（CI 使用）\n\
                     --baseline-write 用当前违规重写 architecture/baseline.tsv"
                );
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("未知参数: {other}");
                return ExitCode::from(2);
            }
        }
    }

    let mut report = Report::new();
    let rules = load_rules(&root, &mut report);
    let mut files = Vec::new();
    walk_sources(&root, &mut files);

    if inventory_mode {
        if rules.is_empty() {
            eprintln!("未读取到任何规则，确认 --root 指向 Heron 仓库根目录");
            return ExitCode::from(2);
        }
        return inventory::run(&root, &files, strict);
    }

    if rules.is_empty() {
        eprintln!("未读取到任何规则，确认 --root 指向 Heron 仓库根目录");
        return ExitCode::from(2);
    }

    let unclassified: Vec<&String> = files
        .iter()
        .filter(|path| layer_of(path, &rules).is_none())
        .collect();
    for path in &unclassified {
        report.hard.push(format!("位置规则未覆盖: {path}"));
    }

    let verdicts = load_verdicts(&root, &rules, &files, &mut report);

    if classify_mode {
        let mut lines = Vec::new();
        for (path, verdict) in &verdicts {
            lines.push(format!(
                "{}\t{}\t{}\t{}",
                path,
                verdict.layer.as_str(),
                verdict.zone,
                verdict.origin
            ));
        }
        let header = "# 每个源码文件的职责判定（由 tools/layers-check --classify 从 zones.tsv / overrides.tsv 生成，勿手改）\n\
                      # 格式：path <TAB> layer <TAB> zone <TAB> 判定来源\n\
                      # layer 是「这个文件的代码实际在做什么」，与 architecture/layers.tsv 的位置规则对照即得归位差距。\n";
        let path = root.join("architecture/files.tsv");
        if let Err(error) = fs::write(&path, format!("{header}{}\n", lines.join("\n"))) {
            eprintln!("{}{}: {error}", "写 ", path.display());
            return ExitCode::from(2);
        }
        println!("已生成 {}（{} 个文件）", path.display(), lines.len());
        if report.hard.is_empty() {
            return ExitCode::SUCCESS;
        }
    }

    let mut backlog = Vec::new();
    for (path, verdict) in &verdicts {
        let Some(location) = layer_of(path, &rules) else {
            continue;
        };
        if location != verdict.layer {
            backlog.push(format!(
                "{}: 职责是 {} 层（{}），实际位于 {} 层",
                path,
                verdict.layer.as_str(),
                verdict.zone,
                location.as_str()
            ));
        }
    }
    report.backlog = backlog;

    check_upward_imports(&root, &files, &verdicts, &mut report);
    check_crate_dependencies(&root, &rules, &mut report);
    check_file_sizes(&root, &files, &mut report);

    println!("Heron 三层架构检查");
    println!(
        "  位置规则 {} 条 · 源码文件 {} 个 · 已判定 {} 个",
        rules.len(),
        files.len(),
        verdicts.len()
    );
    for (title, items) in [
        ("硬违规", &report.hard),
        ("归位差距", &report.backlog),
        ("提示", &report.warnings),
    ] {
        println!("\n{title}: {} 条", items.len());
        for item in items.iter().take(limit) {
            println!("  - {item}");
        }
        if items.len() > limit {
            println!("  … 其余 {} 条省略（--limit 调整）", items.len() - limit);
        }
    }

    // 基线棘轮：把「已经存在的违规」记成基线，CI 只拦新增的那部分。
    // 每修好一条就同步收窄基线；基线清空后把 CI 改成 --strict 全量失败。
    let path = root.join("architecture/baseline.tsv");
    let current: BTreeSet<String> = report.hard.iter().map(|m| normalize_violation(m)).collect();
    if baseline_write {
        let mut lines: Vec<String> = current.iter().cloned().collect();
        lines.sort();
        let text = format!(
            "# 已知三层违规基线（由 tools/layers-check --baseline-write 生成）\n\
             # 每修好一条就删掉对应行；基线清空后 CI 改用 --strict 全量拦截。\n\
             # 行号已剔除，行位移不会让基线失效。\n{}\n",
            lines.join("\n")
        );
        if let Err(error) = fs::write(&path, text) {
            eprintln!("写 {} 失败: {error}", path.display());
            return ExitCode::from(2);
        }
        println!("\n已写入基线 {} 条：{}", current.len(), path.display());
        return ExitCode::SUCCESS;
    }

    let mut added: Vec<String> = Vec::new();
    if baseline_mode {
        let baseline: BTreeSet<String> = read_text(&path)
            .lines()
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect();
        added = current.difference(&baseline).cloned().collect();
        let fixed: Vec<&String> = baseline.difference(&current).collect();
        println!(
            "\n基线对比: 基线 {} 条 · 新增 {} 条 · 已消除 {} 条",
            baseline.len(),
            added.len(),
            fixed.len()
        );
        for item in added.iter().take(limit) {
            println!("  + {item}");
        }
        for item in fixed.iter().take(limit) {
            println!("  - {item}");
        }
        if !fixed.is_empty() {
            println!("  上面这些违规已经修好，从 architecture/baseline.tsv 删掉对应行即可收窄基线");
        }
    }

    let failed = if baseline_mode {
        !added.is_empty() || (strict && !report.backlog.is_empty())
    } else {
        !report.hard.is_empty() || (strict && !report.backlog.is_empty())
    };
    if failed {
        if baseline_mode && !added.is_empty() {
            println!("\n结果: 失败（出现基线之外的新违规）");
        } else {
            println!("\n结果: 失败");
        }
        ExitCode::FAILURE
    } else {
        println!("\n结果: 通过");
        ExitCode::SUCCESS
    }
}

/// 去掉 `:123` 这样的行号，避免无关的行位移让基线整体失效。
fn normalize_violation(message: &str) -> String {
    let chars: Vec<char> = message.chars().collect();
    let mut out = String::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == ':' {
            let mut end = index + 1;
            while end < chars.len() && chars[end].is_ascii_digit() {
                end += 1;
            }
            if end > index + 1 && end < chars.len() && chars[end] == ':' {
                out.push(':');
                index = end + 1;
                continue;
            }
        }
        out.push(chars[index]);
        index += 1;
    }
    out
}
