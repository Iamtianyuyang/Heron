use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use heron_app::{open_project, AppError, ExperimentRunView};
use heron_exec::EnvironmentState;
use serde_json::{json, Map, Value};
use tempfile::TempDir;

const FAST_RUNNER: &str = r#"
import argparse
import json
import sys
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--config", required=True)
parser.add_argument("--output", required=True)
args = parser.parse_args()
config = json.loads(Path(args.config).read_text(encoding="utf-8"))
value = int(config["parameters"]["value"])
output = Path(args.output)
(output / "artifacts").mkdir(parents=True, exist_ok=True)
with (output / "events.jsonl").open("w", encoding="utf-8") as events:
    events.write(json.dumps({"seq": 0, "ts": 1.0, "type": "progress", "progress": 0.25, "message": "starting"}) + "\n")
    events.write(json.dumps({"seq": 1, "ts": 2.0, "type": "progress", "progress": 1.0, "message": "complete"}) + "\n")
(output / "artifacts" / "data.json").write_bytes((json.dumps({"value": value}) + "\n").encode("utf-8"))
(output / "result.json").write_text(
    json.dumps({"metrics": {"answer": value * 3}, "artifacts": [{"name": "data", "path": "artifacts/data.json"}]}),
    encoding="utf-8",
)
print("experiment stdout")
print("experiment stderr", file=sys.stderr)
"#;

const SLOW_RUNNER: &str = r#"
import argparse
import json
import sys
import time
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--config", required=True)
parser.add_argument("--output", required=True)
args = parser.parse_args()
output = Path(args.output)
with (output / "events.jsonl").open("w", encoding="utf-8") as events:
    for index in range(2000):
        events.write(json.dumps({"seq": index, "ts": float(index), "type": "progress", "progress": min(1.0, index / 2000), "message": f"tick {index}"}) + "\n")
        events.flush()
        time.sleep(0.05)
print("slow runner done")
"#;

const FAIL_RUNNER: &str = r#"
import sys
print("runner failure marker", file=sys.stderr)
sys.exit(7)
"#;

fn python_for_tests() -> PathBuf {
    let mut candidates = Vec::new();
    for key in ["HERON_TEST_PYTHON", "HERON_PYTHON"] {
        if let Some(value) = std::env::var_os(key) {
            candidates.push(PathBuf::from(value));
        }
    }
    if let Some(found) = heron_exec::find_python_on_path() {
        candidates.push(found);
    }
    for name in ["python3", "python"] {
        candidates.push(PathBuf::from(name));
    }
    if let Ok(output) = Command::new("uv").args(["python", "find"]).output() {
        if output.status.success() {
            let found = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !found.is_empty() {
                candidates.push(PathBuf::from(found));
            }
        }
    }
    for candidate in candidates {
        if python_works(&candidate) {
            return candidate;
        }
    }
    panic!("real Python 3.9+ is required for experiment tests; set HERON_TEST_PYTHON");
}

fn python_works(path: &Path) -> bool {
    Command::new(path)
        .args([
            "-c",
            "import sys; raise SystemExit(0 if sys.version_info >= (3, 9) else 1)",
        ])
        .output()
        .is_ok_and(|output| output.status.success())
}

fn project_manifest() -> String {
    r#"schema_version: "0.1"
id: test-suite
name: Test suite
version: "0.1.0"
runner:
  kind: python
  entry: experiments/runner.py
  timeout_seconds: 10
parameters:
  value:
    type: integer
    default: 7
    minimum: 1
    maximum: 100
  mode:
    type: enum
    default: fast
    options: [fast, slow, fail]
outputs:
  - { name: data, format: json }
validation:
  checks:
    - { metric: answer, op: eq, value: 21 }
"#
    .to_string()
}

fn setup_project(label: &str, runner: &str) -> (TempDir, PathBuf, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("project");
    let data = temp.path().join("data");
    fs::create_dir_all(project.join("experiments")).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(
        project.join("experiments/experiment.yaml"),
        project_manifest(),
    )
    .unwrap();
    fs::write(project.join("experiments/runner.py"), runner).unwrap();
    let _ = label;
    (temp, project, data)
}

fn wait_cleanup_idle(context: &heron_app::ExperimentContext) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while context.cleanup_pending() {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for run-marker cleanup"
        );
        thread::sleep(Duration::from_millis(25));
    }
}

fn wait_terminal(context: &heron_app::ExperimentContext, run_id: &str) -> ExperimentRunView {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let run = context.get_run(run_id).unwrap();
        if !matches!(run.status.as_str(), "queued" | "running") {
            wait_cleanup_idle(context);
            return run;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for run {run_id}"
        );
        thread::sleep(Duration::from_millis(25));
    }
}

fn params(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), value.clone()))
        .collect()
}

fn file_snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(directory) = stack.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                stack.push(path);
            } else if path.file_name().and_then(|name| name.to_str()) != Some(".heron.lock") {
                let relative = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                files.insert(relative, fs::read(&path).unwrap());
            }
        }
    }
    files
}

#[test]
fn experiment_runs_end_to_end_persists_atomic_artifacts_and_restart_state() {
    let python = python_for_tests();
    let (_temp, project, data) = setup_project("fast", FAST_RUNNER);
    let before = file_snapshot(&project);
    let mut session = open_project(&project, &data).unwrap();
    let context = session.experiment_context();
    let config = context.config().unwrap().expect("experiment config");
    assert_eq!(config.experiment_id, "test-suite");
    assert_eq!(config.runner_kind, "python");
    assert_eq!(config.parameters.len(), 2);
    assert_eq!(
        config
            .parameters
            .iter()
            .find(|parameter| parameter.name == "value")
            .and_then(|parameter| parameter.default.clone()),
        Some(json!(7))
    );

    let environment = context
        .evaluate_environment(Some(&python), Duration::from_secs(10))
        .unwrap();
    assert_eq!(environment.state, EnvironmentState::Ready);
    assert_eq!(
        environment
            .interpreter
            .as_ref()
            .map(|value| value.path.as_str()),
        Some(python.to_string_lossy().as_ref())
    );

    let started = context
        .start_experiment(
            params(&[("value", json!(7)), ("mode", json!("fast"))]),
            Some(&python),
        )
        .unwrap();
    assert_eq!(started.status, "queued");
    let finished = wait_terminal(&context, &started.id);
    assert_eq!(finished.status, "succeeded", "{finished:?}");
    assert_eq!(finished.validation_status, "passed");
    assert_eq!(finished.exit_code, Some(0));
    assert!(finished.failure.is_none());
    assert_eq!(finished.parameters["value"], json!(7));
    assert_eq!(finished.parameters["mode"], json!("fast"));
    assert_eq!(finished.environment["state"], Value::String("ready".into()));

    let events = context.events(&started.id, 0).unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].seq, 0);
    assert_eq!(events[0].message.as_deref(), Some("starting"));
    assert_eq!(events[1].seq, 1);
    assert_eq!(events[1].progress, Some(1.0));
    assert_eq!(context.events(&started.id, 1).unwrap().len(), 1);

    let metrics = context.metrics(&started.id).unwrap();
    assert_eq!(
        metrics,
        vec![heron_app::ExperimentMetricView {
            name: "answer".into(),
            value: "21".into()
        }]
    );
    let artifacts = context.artifacts(&started.id).unwrap();
    assert_eq!(artifacts.len(), 1);
    assert_eq!(artifacts[0].name, "data");
    let artifact = context.read_artifact(&started.id, "data").unwrap();
    assert_eq!(artifact.bytes, b"{\"value\": 7}\n");
    assert_eq!(artifacts[0].size, artifact.bytes.len() as u64);
    assert_eq!(artifact.sha256, artifacts[0].sha256);
    assert_eq!(
        context.log(&started.id, "stdout").unwrap().trim(),
        "experiment stdout"
    );
    assert_eq!(
        context.log(&started.id, "stderr").unwrap().trim(),
        "experiment stderr"
    );

    wait_cleanup_idle(&context);
    assert_eq!(context.active_run().unwrap(), None);
    let markers = data.join("run-markers");
    if markers.exists() {
        assert_eq!(fs::read_dir(&markers).unwrap().count(), 0);
    }
    assert_eq!(before, file_snapshot(&project));
    assert!(!project.join("theory/links.yaml").exists());
    session.close().unwrap();

    let mut reopened = open_project(&project, &data).unwrap();
    let reopened_context = reopened.experiment_context();
    let runs = reopened_context.list_runs().unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].id, started.id);
    assert_eq!(runs[0].status, "succeeded");
    assert_eq!(reopened_context.artifacts(&started.id).unwrap().len(), 1);
    assert_eq!(reopened_context.events(&started.id, 0).unwrap().len(), 2);
    assert_eq!(reopened_context.active_run().unwrap(), None);
    reopened.close().unwrap();
}

#[test]
fn rejects_invalid_inputs_second_active_run_and_blocks_close_until_canceled() {
    let python = python_for_tests();
    let (_temp, project, data) = setup_project("slow", SLOW_RUNNER);
    let mut session = open_project(&project, &data).unwrap();
    let context = session.experiment_context();

    let invalid = context
        .start_experiment(params(&[("unknown", json!(1))]), Some(&python))
        .unwrap_err();
    assert!(matches!(invalid, AppError::Validation(_)));
    assert!(
        invalid.to_string().contains("unknown parameter"),
        "{invalid}"
    );

    let missing_python = Path::new("C:/definitely-missing-heron-python/python.exe");
    let invalid_environment = context
        .start_experiment(params(&[("mode", json!("slow"))]), Some(missing_python))
        .unwrap_err();
    assert!(matches!(invalid_environment, AppError::Validation(_)));
    assert!(invalid_environment.to_string().contains("运行环境未就绪"));

    let started = context
        .start_experiment(params(&[("mode", json!("slow"))]), Some(&python))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let run = context.get_run(&started.id).unwrap();
        if run.status == "running" {
            break;
        }
        assert!(Instant::now() < deadline, "run never reached running");
        thread::sleep(Duration::from_millis(20));
    }
    let second = context
        .start_experiment(params(&[("mode", json!("slow"))]), Some(&python))
        .unwrap_err();
    assert!(matches!(second, AppError::Validation(_)));
    assert!(second.to_string().contains("实验"), "{second}");

    let close_error = session.close().unwrap_err();
    assert!(matches!(close_error, AppError::Validation(_)));
    let locked = match open_project(&project, &data) {
        Err(error) => error,
        Ok(mut unexpected) => {
            let _ = unexpected.close();
            panic!("project reopened while an experiment was active");
        }
    };
    assert!(matches!(locked, AppError::Locked(_)), "{locked}");

    context.cancel(&started.id).unwrap();
    let finished = wait_terminal(&context, &started.id);
    assert_eq!(finished.status, "canceled", "{finished:?}");
    assert_eq!(finished.validation_status, "not_run");
    assert!(context.artifacts(&started.id).unwrap().is_empty());
    session.close().unwrap();
    let mut reopened = open_project(&project, &data).unwrap();
    assert_eq!(
        reopened
            .experiment_context()
            .get_run(&started.id)
            .unwrap()
            .status,
        "canceled"
    );
    reopened.close().unwrap();
}

#[test]
fn runner_failure_and_project_isolation_are_explicit() {
    let python = python_for_tests();
    let (_temp, project_a, data) = setup_project("a", FAIL_RUNNER);
    let (_temp_b, project_b, _) = setup_project("b", FAST_RUNNER);
    let mut session_a = open_project(&project_a, &data).unwrap();
    let context_a = session_a.experiment_context();
    let started = context_a
        .start_experiment(params(&[("mode", json!("fail"))]), Some(&python))
        .unwrap();
    let failed = wait_terminal(&context_a, &started.id);
    assert_eq!(failed.status, "failed");
    assert_eq!(failed.exit_code, Some(7));
    assert_eq!(failed.validation_status, "not_run");
    assert!(failed.error.is_some());
    assert!(context_a.artifacts(&started.id).unwrap().is_empty());
    assert!(context_a
        .log(&started.id, "stderr")
        .unwrap()
        .contains("runner failure marker"));

    let mut session_b = open_project(&project_b, &data).unwrap();
    let context_b = session_b.experiment_context();
    assert!(context_b.list_runs().unwrap().is_empty());
    assert!(context_b.get_run(&started.id).is_err());
    assert!(context_b.events(&started.id, 0).is_err());
    assert!(context_b.artifacts(&started.id).is_err());
    assert!(context_b.cancel(&started.id).is_err());
    let started_b = context_b
        .start_experiment(params(&[("mode", json!("fast"))]), Some(&python))
        .unwrap();
    let finished_b = wait_terminal(&context_b, &started_b.id);
    assert_eq!(finished_b.status, "succeeded", "{finished_b:?}");
    assert_eq!(context_a.list_runs().unwrap().len(), 1);
    session_a.close().unwrap();
    session_b.close().unwrap();
}

const FILE_RUNNER: &str = r#"
import argparse
import csv
import json
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--config", required=True)
parser.add_argument("--output", required=True)
args = parser.parse_args()
config = json.loads(Path(args.config).read_text(encoding="utf-8"))
output = Path(args.output)
source = output / config["parameters"]["dataset"]
with source.open(encoding="utf-8", newline="") as handle:
    rows = list(csv.DictReader(handle))
(output / "artifacts").mkdir(parents=True, exist_ok=True)
(output / "artifacts" / "summary.json").write_bytes(
    (json.dumps({"rows": len(rows)}) + "\n").encode("utf-8")
)
(output / "result.json").write_text(
    json.dumps({
        "metrics": {"rows": len(rows)},
        "artifacts": [{"name": "summary", "path": "artifacts/summary.json"}],
    }),
    encoding="utf-8",
)
"#;

const FILE_MANIFEST: &str = r#"schema_version: "0.1"
id: file-suite
name: File suite
version: "0.1.0"
runner:
  kind: python
  entry: experiments/runner.py
  timeout_seconds: 10
parameters:
  dataset:
    type: file
    format: csv
outputs:
  - { name: summary, format: json }
validation:
  checks:
    - { metric: rows, op: eq, value: 2 }
"#;

#[test]
fn file_parameter_selection_stages_hashed_input_and_runs() {
    let python = python_for_tests();
    let (_temp, project, data) = setup_project("file", FILE_RUNNER);
    fs::write(project.join("experiments/experiment.yaml"), FILE_MANIFEST).unwrap();
    let source = project.parent().unwrap().join("sample.csv");
    let bytes = b"name,value\na,1\nb,2\n";
    fs::write(&source, bytes).unwrap();
    let wrong = project.parent().unwrap().join("sample.txt");
    fs::write(&wrong, b"not csv").unwrap();

    let mut session = open_project(&project, &data).unwrap();
    let context = session.experiment_context();
    let wrong_error = context.stage_file_parameter("dataset", &wrong).unwrap_err();
    assert!(matches!(wrong_error, AppError::Validation(_)));
    assert!(
        wrong_error.to_string().contains("文件格式"),
        "{wrong_error}"
    );
    let missing_error = context
        .stage_file_parameter("dataset", &project.parent().unwrap().join("missing.csv"))
        .unwrap_err();
    assert!(
        missing_error.to_string().contains("missing.csv"),
        "{missing_error}"
    );
    let not_file_error = context
        .stage_file_parameter("dataset", &project)
        .unwrap_err();
    assert!(
        not_file_error.to_string().contains("请选择文件"),
        "{not_file_error}"
    );
    let unknown_error = context.stage_file_parameter("other", &source).unwrap_err();
    assert!(
        unknown_error.to_string().contains("未知文件参数"),
        "{unknown_error}"
    );

    let selection = context.stage_file_parameter("dataset", &source).unwrap();
    let expected_sha = heron_store::sha256_hex(bytes);
    assert_eq!(selection.sha256, expected_sha);
    assert_eq!(selection.file_name, "sample.csv");
    assert_eq!(selection.size, bytes.len() as u64);
    assert_eq!(selection.value, format!("{expected_sha}/sample.csv"));
    assert_eq!(
        fs::read(data.join("inputs").join(&expected_sha).join("sample.csv")).unwrap(),
        bytes
    );
    assert_eq!(fs::read(&source).unwrap(), bytes);

    let missing_param = context
        .start_experiment(params(&[]), Some(&python))
        .unwrap_err();
    assert!(
        missing_param.to_string().contains("required parameter"),
        "{missing_param}"
    );
    assert!(context.list_runs().unwrap().is_empty());

    let started = context
        .start_experiment(
            params(&[("dataset", json!(selection.value))]),
            Some(&python),
        )
        .unwrap();
    let finished = wait_terminal(&context, &started.id);
    assert_eq!(finished.status, "succeeded", "{finished:?}");
    assert_eq!(finished.validation_status, "passed");
    assert_eq!(
        finished.parameters["dataset"],
        json!("inputs/dataset-sample.csv")
    );
    let run_dir = PathBuf::from(&finished.run_dir);
    assert_eq!(
        fs::read(run_dir.join("inputs/dataset-sample.csv")).unwrap(),
        bytes
    );
    let provenance: Value =
        serde_json::from_slice(&fs::read(run_dir.join("provenance.json")).unwrap()).unwrap();
    assert_eq!(provenance["input_hash"], json!(finished.input_hash));
    assert_eq!(provenance["input_files"][0]["parameter"], json!("dataset"));
    assert_eq!(provenance["input_files"][0]["sha256"], json!(expected_sha));
    assert_eq!(
        provenance["input_files"][0]["path"],
        json!("inputs/dataset-sample.csv")
    );
    let artifact = context.read_artifact(&started.id, "summary").unwrap();
    assert_eq!(artifact.bytes, b"{\"rows\": 2}\n");
    session.close().unwrap();
}

#[test]
fn persistent_interpreter_setting_is_used_after_restart_and_can_be_cleared() {
    let python = python_for_tests();
    let (_temp, project, data) = setup_project("persistent-python", FAST_RUNNER);
    let mut session = open_project(&project, &data).unwrap();
    let context = session.experiment_context();
    assert_eq!(context.stored_python_path().unwrap(), None);
    context.set_python_interpreter(Some(&python)).unwrap();
    assert_eq!(
        context.stored_python_path().unwrap().as_deref(),
        Some(python.as_path())
    );
    let config: Value =
        serde_json::from_slice(&fs::read(data.join("config.json")).unwrap()).unwrap();
    assert_eq!(
        config["python"],
        json!(python.to_string_lossy().to_string())
    );
    session.close().unwrap();

    let mut reopened = open_project(&project, &data).unwrap();
    let reopened_context = reopened.experiment_context();
    let environment = reopened_context
        .evaluate_environment(None, Duration::from_secs(10))
        .unwrap();
    assert_eq!(environment.state, EnvironmentState::Ready);
    let interpreter = environment.interpreter.expect("stored interpreter");
    assert_eq!(interpreter.source, heron_exec::InterpreterSource::Stored);
    assert_eq!(Path::new(&interpreter.path), python.as_path());
    let started = reopened_context
        .start_experiment(
            params(&[("value", json!(7)), ("mode", json!("fast"))]),
            None,
        )
        .unwrap();
    let finished = wait_terminal(&reopened_context, &started.id);
    assert_eq!(finished.status, "succeeded", "{finished:?}");
    assert_eq!(
        finished.environment["interpreter"]["source"],
        json!("stored")
    );
    reopened_context.set_python_interpreter(None).unwrap();
    assert_eq!(reopened_context.stored_python_path().unwrap(), None);
    let config: Value =
        serde_json::from_slice(&fs::read(data.join("config.json")).unwrap()).unwrap();
    assert!(config.get("python").is_none());
    let fallback = reopened_context
        .evaluate_environment(None, Duration::from_secs(10))
        .unwrap();
    assert!(fallback
        .interpreter
        .as_ref()
        .is_none_or(|interpreter| interpreter.source != heron_exec::InterpreterSource::Stored));
    reopened.close().unwrap();
}
