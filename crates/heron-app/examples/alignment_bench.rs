use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use heron_app::suggest_code_candidates;
use serde_json::{json, Value};

fn head(symbol: &str) -> &str {
    symbol.split('.').next().unwrap_or("")
}

fn parse_config_arg() -> Result<PathBuf, String> {
    let mut args = env::args().skip(1);
    let mut config = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => {
                let value = args
                    .next()
                    .ok_or_else(|| "--config requires a path".to_string())?;
                config = Some(PathBuf::from(value));
            }
            other if config.is_none() => config = Some(PathBuf::from(other)),
            other => return Err(format!("unexpected argument: {other}")),
        }
    }
    config.ok_or_else(|| "usage: alignment_bench [--config] <config.json>".to_string())
}

fn annotation_expected(annotation: &Value) -> Result<(String, Vec<String>), String> {
    let row = annotation
        .as_array()
        .ok_or_else(|| "annotation must be [quote, expected symbols]".to_string())?;
    if row.len() != 2 {
        return Err("annotation must contain exactly two entries".to_string());
    }
    let quote = row[0]
        .as_str()
        .ok_or_else(|| "annotation quote must be a string".to_string())?
        .to_string();
    let expected = row[1]
        .as_array()
        .ok_or_else(|| "annotation expected symbols must be an array".to_string())?
        .iter()
        .map(|value| {
            value
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| "expected symbol must be a string".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    if expected.is_empty() {
        return Err("annotation expected symbols must not be empty".to_string());
    }
    Ok((quote, expected))
}

fn read_pair_files(project: &Path, files: &Value) -> Result<Vec<(String, String)>, String> {
    let paths = files
        .as_array()
        .ok_or_else(|| "pair files must be an array".to_string())?;
    paths
        .iter()
        .map(|value| {
            let relative = value
                .as_str()
                .ok_or_else(|| "pair file path must be a string".to_string())?;
            let source = fs::read_to_string(project.join(relative)).map_err(|error| {
                format!("cannot read {}: {error}", project.join(relative).display())
            })?;
            Ok((relative.to_string(), source))
        })
        .collect()
}

fn run() -> Result<Value, String> {
    let config_path = parse_config_arg()?;
    let config_path = if config_path.is_absolute() {
        config_path
    } else {
        env::current_dir()
            .map_err(|error| format!("cannot resolve current directory: {error}"))?
            .join(config_path)
    };
    let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let config: Vec<Value> = serde_json::from_str(
        &fs::read_to_string(&config_path)
            .map_err(|error| format!("cannot read {}: {error}", config_path.display()))?,
    )
    .map_err(|error| format!("invalid config JSON: {error}"))?;
    if config.is_empty() {
        return Err("config must contain at least one pair".to_string());
    }

    let mut pairs = Vec::with_capacity(config.len());
    for pair in config {
        let name = pair["name"]
            .as_str()
            .ok_or_else(|| "pair name must be a string".to_string())?;
        let project_text = pair["project"]
            .as_str()
            .ok_or_else(|| format!("pair {name} is missing project"))?;
        let project = {
            let path = PathBuf::from(project_text);
            if path.is_absolute() {
                path
            } else {
                repository.join(path)
            }
        };
        if !project.exists() {
            pairs.push(json!({
                "name": name,
                "project": project_text,
                "status": "skipped",
                "reason": format!("missing project directory: {project_text}"),
                "measured": null,
                "annotations": []
            }));
            continue;
        }
        let sources = read_pair_files(&project, &pair["files"])?;
        let files = sources
            .iter()
            .map(|(path, source)| (path.as_str(), source.as_str()))
            .collect::<Vec<_>>();
        let annotations = pair["annotations"]
            .as_array()
            .ok_or_else(|| format!("pair {name} annotations must be an array"))?;
        let mut rows = Vec::with_capacity(annotations.len());
        let mut recall1 = 0usize;
        let mut recall3 = 0usize;
        for annotation in annotations {
            let (quote, expected) = annotation_expected(annotation)?;
            let expected_heads = expected
                .iter()
                .map(|symbol| head(symbol).to_string())
                .collect::<HashSet<_>>();
            let candidates = suggest_code_candidates(&quote, &files, 3);
            let hit_at1 = candidates
                .first()
                .is_some_and(|candidate| expected_heads.contains(&candidate.symbol));
            let hit_at3 = candidates
                .iter()
                .any(|candidate| expected_heads.contains(&candidate.symbol));
            if hit_at1 {
                recall1 += 1;
            }
            if hit_at3 {
                recall3 += 1;
            }
            rows.push(json!({
                "quote": quote,
                "expected": expected,
                "candidates": candidates.iter().map(|candidate| json!({
                    "symbol": candidate.symbol,
                    "path": candidate.path,
                    "start": candidate.start,
                    "end": candidate.end,
                    "score": candidate.score,
                    "isMethod": candidate.is_method,
                    "reason": candidate.reason
                })).collect::<Vec<_>>(),
                "hitAt1": hit_at1,
                "hitAt3": hit_at3
            }));
        }
        pairs.push(json!({
            "name": name,
            "project": project_text,
            "status": "measured",
            "measured": {
                "recall1": recall1,
                "recall3": recall3,
                "total": rows.len()
            },
            "annotations": rows
        }));
    }

    Ok(json!({
        "format": "heron-alignment-native-v1",
        "engine": "rust-heron-app-suggest_code_candidates",
        "pairs": pairs
    }))
}

fn main() -> ExitCode {
    match run() {
        Ok(report) => match serde_json::to_string_pretty(&report) {
            Ok(text) => {
                println!("{text}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("cannot serialize report: {error}");
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
