//! 模块边界偏差清单（`--inventory`）。
//!
//! 对应 `AGENTS.md` 的「模块边界」四条原则里可机械检查的部分：
//!
//! 1. 文件体量：列出所有源码文件的行数，按 600 / 800 / 1000 分档。
//! 2. 单一公开入口：其他 crate 引用本 crate 时，只能落在 `lib.rs` 用
//!    `pub use` 重导出的名字或根级 `pub fn|struct|enum|trait|const|static|type` 上。
//!    `pub mod` 暴露的模块路径属于实现细节，越过它即深层导入。
//! 3. 有向无环依赖：从各 `Cargo.toml` 的依赖声明建 crate 图，报出环。
//! 4. 单一入口（模块级）：`src/` 下没有任何 `mod` 声明的文件是孤儿，
//!    说明它不在模块树里。
//!
//! 默认只写报告；加 `--strict` 时按门禁判失败。

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use crate::read_text;

pub fn run(root: &Path, sources: &[String], strict: bool) -> ExitCode {
    let mut files: Vec<String> = sources.to_vec();
    collect_tool_sources(root, &mut files);
    files.sort();
    files.dedup();

    let sizes = measure(root, &files);
    let crates = crate_names(root);
    let surface: BTreeMap<String, BTreeSet<String>> = crates
        .iter()
        .map(|(name, dir)| (name.clone(), public_surface(&root.join(dir))))
        .collect();
    if std::env::var("LC_DEBUG").is_ok() {
        for (name, set) in &surface {
            eprintln!("{name}: {set:?}");
        }
    }
    let deep = deep_imports(root, &files, &surface);
    let cycles = crate_cycles(root);
    let orphans = orphan_modules(root, &files);

    let over_600 = sizes.iter().filter(|entry| entry.1 > 600).count();
    let over_800 = sizes.iter().filter(|entry| entry.1 > 800).count();
    let over_1000 = sizes.iter().filter(|entry| entry.1 > 1000).count();

    let mut out = String::new();
    out.push_str("# 模块边界偏差清单（由 tools/layers-check --inventory 生成，勿手改）\n");
    out.push_str("# 文件体量：path <TAB> 行数 <TAB> 档位\n");
    for (path, lines) in &sizes {
        let band = if *lines > 1000 {
            "over-1000"
        } else if *lines > 800 {
            "801-1000"
        } else if *lines > 600 {
            "601-800"
        } else if *lines >= 400 {
            "400-600"
        } else {
            "under-400"
        };
        out.push_str(&format!("{path}\t{lines}\t{band}\n"));
    }
    out.push_str(
        "\n# 跨 crate 深层导入：path <TAB> 行号 <TAB> 被引用的 crate <TAB> 首段 <TAB> 完整引用\n",
    );
    for item in &deep {
        out.push_str(item);
        out.push('\n');
    }
    out.push_str("\n# crate 依赖环\n");
    if cycles.is_empty() {
        out.push_str("（无环）\n");
    }
    for cycle in &cycles {
        out.push_str(cycle);
        out.push('\n');
    }
    out.push_str("\n# 未被任何 mod 声明的文件\n");
    if orphans.is_empty() {
        out.push_str("（无）\n");
    }
    for path in &orphans {
        out.push_str(path);
        out.push('\n');
    }

    let path = root.join("architecture/modules.tsv");
    if let Err(error) = fs::write(&path, out) {
        eprintln!("写 {} 失败: {error}", path.display());
        return ExitCode::from(2);
    }

    println!("模块边界偏差清单");
    println!("  源码文件 {} 个", sizes.len());
    println!("  >600 行 {over_600} 个 · >800 行 {over_800} 个 · >1000 行 {over_1000} 个");
    println!("  跨 crate 深层导入 {} 条", deep.len());
    println!("  crate 依赖环 {} 个", cycles.len());
    println!("  未声明文件 {} 个", orphans.len());
    println!("\n已写入 {}", path.display());

    if !strict {
        return ExitCode::SUCCESS;
    }
    let mut failed = false;
    if over_800 > 0 {
        println!("\n失败：{over_800} 个文件超过 800 行");
        failed = true;
    }
    if !deep.is_empty() {
        println!("\n失败：{} 条跨 crate 深层导入", deep.len());
        failed = true;
    }
    if !cycles.is_empty() {
        println!("\n失败：{} 个 crate 依赖环", cycles.len());
        failed = true;
    }
    if !orphans.is_empty() {
        println!("\n失败：{} 个未声明文件", orphans.len());
        failed = true;
    }
    if failed {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

pub(crate) fn collect_tool_sources(root: &Path, out: &mut Vec<String>) {
    let tools = root.join("tools");
    let Ok(entries) = fs::read_dir(tools) else {
        return;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let mut pending = vec![dir];
        while let Some(current) = pending.pop() {
            let Ok(entries) = fs::read_dir(&current) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if path.is_dir() {
                    if name == "target" || name == "node_modules" {
                        continue;
                    }
                    pending.push(path);
                    continue;
                }
                if path.extension().map(|e| e == "rs").unwrap_or(false) {
                    out.push(crate::normalise(root, &path));
                }
            }
        }
    }
}

fn measure(root: &Path, files: &[String]) -> Vec<(String, usize)> {
    let mut sizes: Vec<(String, usize)> = files
        .iter()
        .map(|path| {
            let text = read_text(&root.join(path));
            let lines = text.lines().count();
            (path.clone(), lines)
        })
        .collect();
    sizes.sort_by_key(|a| (std::cmp::Reverse(a.1), a.0.clone()));
    sizes
}

/// 目录名 → (包名, 相对目录)。包名里的 `-` 换成 `_`，与 `use` 写法一致。
fn crate_names(root: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(root.join("crates")) else {
        return out;
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().into_owned();
        let manifest = read_text(&dir.join("Cargo.toml"));
        let declared = manifest
            .lines()
            .find_map(|line| {
                line.strip_prefix("name = \"")
                    .and_then(|rest| rest.split('"').next())
                    .map(|value| value.to_string())
            })
            .unwrap_or_else(|| dir_name.clone());
        out.push((declared.replace('-', "_"), format!("crates/{dir_name}")));
    }
    out.sort();
    out
}

/// `lib.rs` 里对外可见的首段：`pub mod a;` 暴露 `a`，`pub use a::B;`
/// 暴露的是 `B`——所以深层导入只允许落在 `pub mod` 名或重导出的名字上。
pub(crate) fn public_surface(crate_dir: &Path) -> BTreeSet<String> {
    let mut surface = BTreeSet::new();
    let mut roots = vec![crate_dir.join("src/lib.rs"), crate_dir.join("src/main.rs")];
    roots.retain(|path| path.is_file());
    for file in roots {
        let text = read_text(&file);
        for line in declaration_lines(&text) {
            if line.starts_with("pub mod ") {
                // 模块路径是实现细节：只有在 lib.rs 里被 pub use 重导出才算公开面
                continue;
            }
            if let Some(rest) = line.strip_prefix("pub use ") {
                collect_use_names(rest, &mut surface);
                continue;
            }
            let Some(rest) = line.strip_prefix("pub ") else {
                continue;
            };
            for keyword in [
                "fn ", "struct ", "enum ", "trait ", "const ", "static ", "type ",
            ] {
                if let Some(body) = rest.strip_prefix(keyword) {
                    let name = first_identifier(body);
                    if !name.is_empty() {
                        surface.insert(name);
                    }
                }
            }
        }
    }
    surface
}

/// 逐行取「声明起始行」：跳过注释与属性（含跨行属性），并把 `pub use a::{`
/// 这种跨行花括号组接成一条。这样 `pub fn` 不会被函数体里的分号带偏。
fn declaration_lines(text: &str) -> Vec<String> {
    let mut cleaned: Vec<String> = Vec::new();
    let mut open = 0i32;
    for raw in text.lines() {
        let trimmed = raw.trim();
        if open > 0 {
            open += bracket_delta(trimmed);
            if open < 0 {
                open = 0;
            }
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if trimmed.starts_with("#[") || trimmed.starts_with("#!") {
            open = bracket_delta(trimmed);
            if open < 0 {
                open = 0;
            }
            continue;
        }
        cleaned.push(trimmed.to_string());
    }

    let mut out = Vec::new();
    let mut index = 0usize;
    while index < cleaned.len() {
        let line = &cleaned[index];
        let wrapped =
            (line.starts_with("pub use ") || line.starts_with("pub mod ")) && !line.ends_with(';');
        if wrapped {
            let mut statement = line.clone();
            while !statement.ends_with(';') && index + 1 < cleaned.len() {
                index += 1;
                statement.push(' ');
                statement.push_str(&cleaned[index]);
            }
            out.push(statement);
        } else {
            out.push(line.clone());
        }
        index += 1;
    }
    out
}

/// 方括号的开销，用来判断属性是否还跨着行。
fn bracket_delta(text: &str) -> i32 {
    let mut delta = 0i32;
    for ch in text.chars() {
        match ch {
            '[' => delta += 1,
            ']' => delta -= 1,
            _ => {}
        }
    }
    delta
}

/// 把 `pub use` 右侧的路径展开成「根上能直接写出来的名字」。
fn collect_use_names(rest: &str, out: &mut BTreeSet<String>) {
    let rest = rest.trim().trim_end_matches(';').trim();
    if let Some(open) = rest.find('{') {
        let Some(close) = rest.rfind('}') else {
            return;
        };
        let inner = &rest[open + 1..close];
        for member in split_top_level(inner) {
            collect_use_names(member, out);
        }
        return;
    }
    let rest = rest.rsplit(" as ").next().unwrap_or(rest).trim();
    let last = rest.rsplit("::").next().unwrap_or(rest).trim();
    let name = first_identifier(last);
    if name.is_empty() || name == "self" {
        // `use a::b::{self};` 暴露的是 `b`
        let parent = rest.rsplit_once("::").map(|(head, _)| head).unwrap_or("");
        let parent = parent.rsplit("::").next().unwrap_or(parent);
        let parent = first_identifier(parent);
        if !parent.is_empty() {
            out.insert(parent);
        }
        return;
    }
    out.insert(name);
}

fn split_top_level(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (index, ch) in text.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(text[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    let tail = text[start..].trim();
    if !tail.is_empty() {
        out.push(tail);
    }
    out.retain(|item| !item.is_empty());
    out
}

fn first_identifier(text: &str) -> String {
    text.chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect()
}

pub(crate) fn deep_imports(
    root: &Path,
    files: &[String],
    surface: &BTreeMap<String, BTreeSet<String>>,
) -> Vec<String> {
    let mut out = Vec::new();
    for path in files {
        let Some(own) = path
            .strip_prefix("crates/")
            .and_then(|rest| rest.split_once('/'))
        else {
            continue;
        };
        let own = own.0.replace('-', "_");
        let text = read_text(&root.join(path));
        for (krate, allowed) in surface {
            if *krate == own {
                continue;
            }
            let needle = format!("{krate}::");
            let mut cursor = 0;
            while let Some(found) = text[cursor..].find(&needle) {
                let start = cursor + found;
                cursor = start + needle.len();
                let boundary_ok = start == 0
                    || !text[..start]
                        .chars()
                        .last()
                        .map(|c| c.is_alphanumeric() || c == '_')
                        .unwrap_or(false);
                if !boundary_ok {
                    continue;
                }
                if text[..start]
                    .rsplit('\n')
                    .next()
                    .unwrap_or("")
                    .trim_start()
                    .starts_with("//")
                {
                    continue;
                }
                let tail = &text[start + needle.len()..];
                let mut segments = Vec::new();
                parse_use_tree(tail, 0, &mut segments);
                for segment in segments {
                    if allowed.contains(&segment) {
                        continue;
                    }
                    let nested = following_segment(tail, &segment);
                    let full = if nested.is_empty() {
                        format!("{krate}::{segment}")
                    } else {
                        format!("{krate}::{segment}::{nested}")
                    };
                    out.push(format!(
                        "{path}\t{}\t{krate}\t{segment}\t{full}",
                        line_number(&text, start)
                    ));
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// 解析 `crate::` 之后的一段 use 路径，收集其中每个「首段」名字。
///
/// 花括号组里的条目与它所在层级同级，所以
/// `use heron_domain::{links::LinksFile, links_yaml};` 里的 `links` 也算首段。
fn parse_use_tree(text: &str, depth: usize, out: &mut Vec<String>) -> usize {
    let bytes = text.as_bytes();
    let mut index = skip_spaces(bytes, 0);
    if index >= bytes.len() {
        return index;
    }
    if bytes[index] == b'{' {
        index += 1;
        loop {
            index = skip_spaces(bytes, index);
            if index >= bytes.len() {
                return index;
            }
            if bytes[index] == b'}' {
                return index + 1;
            }
            let consumed = parse_use_tree(&text[index..], depth, out);
            if consumed == 0 {
                return index + 1;
            }
            index += consumed;
            index = skip_spaces(bytes, index);
            if index < bytes.len() && bytes[index] == b',' {
                index += 1;
            }
        }
    }
    if bytes[index] == b'*' {
        return index + 1;
    }
    let (segment, end) = take_identifier(text, index);
    if end == index {
        return index;
    }
    index = end;
    if depth == 0 && segment != "self" {
        out.push(segment);
    }
    let after = skip_spaces(bytes, index);
    if after + 1 < bytes.len() && &text[after..after + 2] == "::" {
        index = after + 2;
        index += parse_use_tree(&text[index..], depth + 1, out);
    } else {
        // 「x as y」「x as _」：别名不是路径，跳过
        let (word, word_end) = take_identifier(text, after);
        if word == "as" {
            let alias_start = skip_spaces(bytes, word_end);
            let (_, alias_end) = take_identifier(text, alias_start);
            index = if alias_end == alias_start {
                alias_start + 1
            } else {
                alias_end
            };
        }
    }
    index
}

fn skip_spaces(bytes: &[u8], mut index: usize) -> usize {
    while index < bytes.len() && (bytes[index] as char).is_whitespace() {
        index += 1;
    }
    index
}

fn take_identifier(text: &str, index: usize) -> (String, usize) {
    let bytes = text.as_bytes();
    let mut end = index;
    while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
        end += 1;
    }
    (text[index..end].to_string(), end)
}

/// 违规报告里显示 `crate::segment::nested` 用。
fn following_segment(tail: &str, segment: &str) -> String {
    let Some(position) = tail.find(segment) else {
        return String::new();
    };
    let rest = &tail[position + segment.len()..];
    let rest = rest.trim_start_matches(|c: char| c == ':' || c.is_whitespace());
    if rest.starts_with('{') {
        return String::new();
    }
    let (word, end) = take_identifier(rest, 0);
    if word == "as" {
        let alias = first_identifier(rest[end..].trim_start());
        return if alias == "_" { String::new() } else { alias };
    }
    word
}

fn line_number(text: &str, offset: usize) -> usize {
    text[..offset].bytes().filter(|byte| *byte == b'\n').count() + 1
}

fn crate_cycles(root: &Path) -> Vec<String> {
    let mut graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let Ok(entries) = fs::read_dir(root.join("crates")) else {
        return Vec::new();
    };
    for entry in entries.flatten() {
        let dir = entry.path();
        if !dir.is_dir() {
            continue;
        }
        let manifest = read_text(&dir.join("Cargo.toml"));
        let declared = manifest
            .lines()
            .find_map(|line| {
                line.strip_prefix("name = \"")
                    .and_then(|rest| rest.split('"').next())
                    .map(|value| value.to_string())
            })
            .unwrap_or_else(|| entry.file_name().to_string_lossy().into_owned());
        let own = declared.replace('-', "_");
        let mut deps = BTreeSet::new();
        for line in manifest.lines() {
            let line = line.trim_end();
            if line.starts_with('[') {
                continue;
            }
            let Some((key, _)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim().trim_matches('"');
            let base = key.split('.').next().unwrap_or(key);
            let name = base.replace('-', "_");
            if (name.starts_with("heron_") || name == "test_support") && name != own {
                deps.insert(name);
            }
        }
        graph.insert(own, deps);
    }

    let mut cycles = Vec::new();
    let mut colour: BTreeMap<String, u8> = BTreeMap::new();
    let mut stack: Vec<String> = Vec::new();
    for node in graph.keys() {
        visit(node, &graph, &mut colour, &mut stack, &mut cycles);
    }
    cycles.sort();
    cycles.dedup();
    cycles
}

fn visit(
    node: &str,
    graph: &BTreeMap<String, BTreeSet<String>>,
    colour: &mut BTreeMap<String, u8>,
    stack: &mut Vec<String>,
    cycles: &mut Vec<String>,
) {
    match colour.get(node).copied().unwrap_or(0) {
        1 => {
            if let Some(position) = stack.iter().position(|item| item == node) {
                let mut cycle: Vec<String> = stack[position..].to_vec();
                cycle.push(node.to_string());
                cycles.push(cycle.join(" → "));
            }
            return;
        }
        2 => return,
        _ => {}
    }
    colour.insert(node.to_string(), 1);
    stack.push(node.to_string());
    if let Some(deps) = graph.get(node) {
        for dep in deps {
            if graph.contains_key(dep) {
                visit(dep, graph, colour, stack, cycles);
            }
        }
    }
    stack.pop();
    colour.insert(node.to_string(), 2);
}

/// `src/` 下的文件如果在同一个 crate 里没有任何 `mod <名字>;` 声明，
/// 说明它不在模块树上——只能被 `#[path]` 或 include 拉进来。
fn orphan_modules(root: &Path, files: &[String]) -> Vec<String> {
    let mut declared: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for path in files {
        let Some(rest) = path.strip_prefix("crates/") else {
            continue;
        };
        let Some((krate, _)) = rest.split_once('/') else {
            continue;
        };
        let text = read_text(&root.join(path));
        for line in text.lines() {
            let line = line.trim_start();
            let line = line
                .strip_prefix("pub(crate) ")
                .or_else(|| line.strip_prefix("pub(super) "))
                .or_else(|| line.strip_prefix("pub "))
                .unwrap_or(line);
            if let Some(rest) = line.strip_prefix("mod ") {
                let name = first_identifier(rest);
                if !name.is_empty() {
                    declared.entry(krate.to_string()).or_default().insert(name);
                }
            }
        }
    }

    let mut orphans = Vec::new();
    for path in files {
        let Some(rest) = path.strip_prefix("crates/") else {
            continue;
        };
        let Some((krate, tail)) = rest.split_once("/src/") else {
            continue;
        };
        let stem = tail
            .trim_end_matches(".rs")
            .rsplit('/')
            .next()
            .unwrap_or("");
        if matches!(stem, "lib" | "main" | "mod") {
            continue;
        }
        let known = declared.get(krate).cloned().unwrap_or_default();
        if !known.contains(stem) {
            orphans.push(path.clone());
        }
    }
    orphans
}
