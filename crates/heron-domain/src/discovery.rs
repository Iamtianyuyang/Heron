use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::manifest::ModuleManifest;

#[derive(Debug, Clone)]
pub struct DiscoveredModule {
    pub root: PathBuf,
    pub manifest: ModuleManifest,
}

#[derive(Debug, Clone)]
pub struct ModuleLoadError {
    pub path: PathBuf,
    pub message: String,
}

#[derive(Debug, Default)]
pub struct DiscoveryReport {
    pub modules: Vec<DiscoveredModule>,
    pub errors: Vec<ModuleLoadError>,
}

pub fn discover_modules(root: &Path) -> std::io::Result<DiscoveryReport> {
    let root = root.canonicalize()?;
    let mut report = DiscoveryReport::default();
    let mut ids: HashMap<String, Vec<DiscoveredModule>> = HashMap::new();

    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let dir = entry.path();
        if !dir.join("module.yaml").is_file() {
            continue;
        }

        let canonical_dir = match dir.canonicalize() {
            Ok(path) => path,
            Err(error) => {
                report.errors.push(ModuleLoadError {
                    path: dir,
                    message: format!("cannot resolve directory: {error}"),
                });
                continue;
            }
        };
        if !canonical_dir.starts_with(&root) {
            report.errors.push(ModuleLoadError {
                path: canonical_dir,
                message: "module directory escapes the modules root".to_string(),
            });
            continue;
        }

        match load_manifest(&canonical_dir) {
            Ok(manifest) => {
                ids.entry(manifest.id.clone())
                    .or_default()
                    .push(DiscoveredModule {
                        root: canonical_dir,
                        manifest,
                    });
            }
            Err(message) => report.errors.push(ModuleLoadError {
                path: canonical_dir,
                message,
            }),
        }
    }

    for (id, modules) in ids {
        if modules.len() == 1 {
            report.modules.extend(modules);
        } else {
            for module in modules {
                report.errors.push(ModuleLoadError {
                    path: module.root,
                    message: format!("duplicate module id `{id}`"),
                });
            }
        }
    }
    report
        .modules
        .sort_by(|left, right| left.manifest.id.cmp(&right.manifest.id));
    report
        .errors
        .sort_by(|left, right| left.path.cmp(&right.path));
    Ok(report)
}

fn load_manifest(dir: &Path) -> Result<ModuleManifest, String> {
    let manifest_path = dir
        .join("module.yaml")
        .canonicalize()
        .map_err(|error| format!("cannot resolve module.yaml: {error}"))?;
    if !manifest_path.starts_with(dir) {
        return Err("module.yaml escapes the module directory".to_string());
    }
    let raw = fs::read_to_string(manifest_path)
        .map_err(|error| format!("cannot read module.yaml: {error}"))?;
    let manifest: ModuleManifest =
        serde_norway::from_str(&raw).map_err(|error| format!("invalid module.yaml: {error}"))?;

    let issues = manifest.validate();
    if !issues.is_empty() {
        return Err(issues
            .iter()
            .map(|issue| format!("{}: {}", issue.field, issue.message))
            .collect::<Vec<_>>()
            .join("; "));
    }

    for (field, relative) in manifest.required_relative_paths() {
        let path = dir.join(relative);
        let canonical = path
            .canonicalize()
            .map_err(|_| format!("{field}: file `{relative}` not found"))?;
        if !canonical.starts_with(dir) {
            return Err(format!(
                "{field}: `{relative}` escapes the module directory"
            ));
        }
        if !canonical.is_file() {
            return Err(format!("{field}: `{relative}` is not a file"));
        }
    }

    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
schema_version: "0.1"
id: test.module
name: Test Module
version: "0.0.1"
science:
  theory: theory.md
runner:
  kind: python
  entry: runner.py
"#;

    fn write_module(root: &Path, directory: &str, manifest: &str) {
        let dir = root.join(directory);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("module.yaml"), manifest).unwrap();
        fs::write(dir.join("theory.md"), "# Theory").unwrap();
        fs::write(dir.join("runner.py"), "").unwrap();
    }

    #[test]
    fn validates_runner_config_against_manifest() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules");
        let report = discover_modules(&root).unwrap();
        let manifest = &report
            .modules
            .iter()
            .find(|module| module.manifest.id == "generative.ddpm.2d")
            .unwrap()
            .manifest;
        let config: crate::protocol::RunConfig = serde_json::from_value(serde_json::json!({
            "schema_version": "0.1",
            "parameters": {"n_samples": 3}
        }))
        .unwrap();
        assert!(manifest.validate_run_config(&config).is_err());
        let config: crate::protocol::RunConfig = serde_json::from_value(serde_json::json!({
            "schema_version": "0.1",
            "parameters": {}
        }))
        .unwrap();
        let validated = manifest.validate_run_config(&config).unwrap();
        assert_eq!(validated.parameters["n_samples"], 800);
        let bad = crate::protocol::RunConfig {
            schema_version: "9".into(),
            parameters: Default::default(),
        };
        assert!(manifest.validate_run_config(&bad).is_err());
    }

    #[test]
    fn discovers_diffusion_example() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules");
        let report = discover_modules(&root).unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let module = report
            .modules
            .iter()
            .find(|module| module.manifest.id == "generative.ddpm.2d")
            .unwrap();
        assert!(module
            .manifest
            .validate_parameters(&serde_json::Map::new())
            .is_ok());
    }

    #[test]
    fn discovers_valid_module() {
        let temp = tempfile::tempdir().unwrap();
        write_module(temp.path(), "demo", MINIMAL);
        let report = discover_modules(temp.path()).unwrap();
        assert_eq!(report.errors.len(), 0, "{:?}", report.errors);
        assert_eq!(report.modules.len(), 1);
        assert_eq!(report.modules[0].manifest.id, "test.module");
        assert_eq!(report.modules[0].manifest.runner.timeout_seconds(), 600);
    }

    #[test]
    fn rejects_duplicate_ids() {
        let temp = tempfile::tempdir().unwrap();
        write_module(temp.path(), "one", MINIMAL);
        write_module(temp.path(), "two", MINIMAL);
        let report = discover_modules(temp.path()).unwrap();
        assert_eq!(report.modules.len(), 0);
        assert_eq!(report.errors.len(), 2);
        assert!(report
            .errors
            .iter()
            .all(|error| error.message.contains("duplicate module id")));
    }

    #[test]
    fn validates_input_values_and_applies_defaults() {
        let yaml = format!("{MINIMAL}\nparameters:\n  nx: {{ type: integer, minimum: 16, default: 32 }}\n  mode: {{ type: enum, options: [a, b], required: true }}\n");
        let manifest: ModuleManifest = serde_norway::from_str(&yaml).unwrap();
        assert!(manifest.validate().is_empty());
        let valid = serde_json::json!({"mode":"a"}).as_object().unwrap().clone();
        assert_eq!(manifest.validate_parameters(&valid).unwrap()["nx"], 32);
        let invalid = serde_json::json!({"nx":3, "mode":"c", "extra":true})
            .as_object()
            .unwrap()
            .clone();
        let issues = manifest.validate_parameters(&invalid).unwrap_err();
        assert_eq!(issues.len(), 3);
        assert!(manifest
            .validate_parameters(&serde_json::Map::new())
            .is_err());
    }

    #[test]
    fn rejects_unknown_schema_version() {
        let temp = tempfile::tempdir().unwrap();
        write_module(
            temp.path(),
            "newer",
            &MINIMAL.replace("schema_version: \"0.1\"", "schema_version: \"0.9\""),
        );
        let report = discover_modules(temp.path()).unwrap();
        assert!(report.modules.is_empty());
        assert!(report.errors[0].message.contains("schema_version"));
    }

    #[test]
    fn rejects_missing_required_field() {
        let temp = tempfile::tempdir().unwrap();
        write_module(
            temp.path(),
            "missing",
            &MINIMAL.replace("name: Test Module\n", ""),
        );
        let report = discover_modules(temp.path()).unwrap();
        assert!(report.modules.is_empty());
        assert!(report.errors[0].message.contains("name"));
    }

    #[test]
    fn rejects_invalid_executable_timeout_and_numeric_range() {
        let temp = tempfile::tempdir().unwrap();
        let yaml = MINIMAL.replace(
            "kind: python\n  entry: runner.py",
            "kind: executable\n  path: runner.py\n  timeout_seconds: 0",
        );
        let yaml = format!(
            "{yaml}\nparameters:\n  dx: {{ type: number, minimum: 10, exclusive_maximum: 5 }}\n"
        );
        write_module(temp.path(), "invalid", &yaml);
        let report = discover_modules(temp.path()).unwrap();
        assert!(report.modules.is_empty());
        assert!(report.errors[0].message.contains("runner.timeout_seconds"));
        assert!(report.errors[0].message.contains("parameters.dx"));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_manifest_symlink_outside_module() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("module");
        fs::create_dir(&dir).unwrap();
        fs::write(temp.path().join("external.yaml"), MINIMAL).unwrap();
        symlink(temp.path().join("external.yaml"), dir.join("module.yaml")).unwrap();
        let report = discover_modules(temp.path()).unwrap();
        assert!(report.modules.is_empty());
        assert!(report.errors[0].message.contains("escapes"));
    }

    #[test]
    fn rejects_missing_runner_file() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("broken");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("module.yaml"), MINIMAL).unwrap();
        fs::write(dir.join("theory.md"), "# Theory").unwrap();
        let report = discover_modules(temp.path()).unwrap();
        assert_eq!(report.modules.len(), 0);
        assert!(report.errors[0].message.contains("runner.entry"));
    }

    #[test]
    fn rejects_escaping_theory_path() {
        let temp = tempfile::tempdir().unwrap();
        write_module(
            temp.path(),
            "escape",
            &MINIMAL.replace("theory: theory.md", "theory: ../theory.md"),
        );
        let report = discover_modules(temp.path()).unwrap();
        assert_eq!(report.modules.len(), 0);
        assert!(report.errors[0].message.contains("science.theory"));
    }
}
