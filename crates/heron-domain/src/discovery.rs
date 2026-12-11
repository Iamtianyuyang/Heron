use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::manifest::PluginManifest;

pub const MAX_PLUGIN_MANIFEST_BYTES: u64 = 256 * 1024;

#[derive(Debug, Clone)]
pub struct DiscoveredPlugin {
    pub root: PathBuf,
    pub manifest: PluginManifest,
}

#[derive(Debug, Clone)]
pub struct PluginLoadError {
    pub path: PathBuf,
    pub message: String,
}

#[derive(Debug, Default)]
pub struct DiscoveryReport {
    pub plugins: Vec<DiscoveredPlugin>,
    pub errors: Vec<PluginLoadError>,
}

pub fn discover_plugins(root: &Path) -> std::io::Result<DiscoveryReport> {
    let root = root.canonicalize()?;
    let mut report = DiscoveryReport::default();
    let mut ids: HashMap<String, Vec<DiscoveredPlugin>> = HashMap::new();

    for entry in fs::read_dir(&root)? {
        // One unreadable entry must not hide every other plugin; report it
        // and keep scanning, as `docs/subsystems/plugins.md` promises.
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                report.errors.push(PluginLoadError {
                    path: root.clone(),
                    message: format!("cannot read directory entry: {error}"),
                });
                continue;
            }
        };
        let dir = entry.path();
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(error) => {
                report.errors.push(PluginLoadError {
                    path: dir,
                    message: format!("cannot inspect directory entry: {error}"),
                });
                continue;
            }
        };
        if !file_type.is_dir() {
            // Follow a symlink or junction so a linked plugin directory is
            // visible instead of silently skipped. `DirEntry::metadata` does
            // not traverse links, so ask `fs::metadata` for the target. The
            // containment check below still rejects a target outside the
            // plugins root.
            match fs::metadata(&dir) {
                Ok(metadata) if metadata.is_dir() => {}
                Ok(_) => continue,
                Err(error) => {
                    report.errors.push(PluginLoadError {
                        path: dir,
                        message: format!("cannot follow linked directory: {error}"),
                    });
                    continue;
                }
            }
        }
        if !dir.join("plugin.yaml").is_file() {
            continue;
        }

        let canonical_dir = match dir.canonicalize() {
            Ok(path) => path,
            Err(error) => {
                report.errors.push(PluginLoadError {
                    path: dir,
                    message: format!("cannot resolve directory: {error}"),
                });
                continue;
            }
        };
        if !canonical_dir.starts_with(&root) {
            report.errors.push(PluginLoadError {
                path: canonical_dir,
                message: "plugin directory escapes the plugins root".to_string(),
            });
            continue;
        }

        match load_manifest(&canonical_dir) {
            Ok(manifest) => {
                ids.entry(manifest.id.clone())
                    .or_default()
                    .push(DiscoveredPlugin {
                        root: canonical_dir,
                        manifest,
                    });
            }
            Err(message) => report.errors.push(PluginLoadError {
                path: canonical_dir,
                message,
            }),
        }
    }

    for (id, plugins) in ids {
        if plugins.len() == 1 {
            report.plugins.extend(plugins);
        } else {
            for plugin in plugins {
                report.errors.push(PluginLoadError {
                    path: plugin.root,
                    message: format!("duplicate plugin id `{id}`"),
                });
            }
        }
    }
    report
        .plugins
        .sort_by(|left, right| left.manifest.id.cmp(&right.manifest.id));
    report
        .errors
        .sort_by(|left, right| left.path.cmp(&right.path));
    Ok(report)
}

fn load_manifest(dir: &Path) -> Result<PluginManifest, String> {
    let manifest_path = dir
        .join("plugin.yaml")
        .canonicalize()
        .map_err(|error| format!("cannot resolve plugin.yaml: {error}"))?;
    if !manifest_path.starts_with(dir) {
        return Err("plugin.yaml escapes the plugin directory".to_string());
    }
    let file = fs::File::open(&manifest_path)
        .map_err(|error| format!("cannot read plugin.yaml: {error}"))?;
    let raw = read_manifest_text(file)?;
    crate::yaml_guard::reject_yaml_anchors(&raw, "plugin.yaml")?;
    let manifest: PluginManifest =
        serde_norway::from_str(&raw).map_err(|error| format!("invalid plugin.yaml: {error}"))?;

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
                "{field}: `{relative}` escapes the plugin directory"
            ));
        }
        if !canonical.is_file() {
            return Err(format!("{field}: `{relative}` is not a file"));
        }
    }

    Ok(manifest)
}

/// Read a plugin manifest under the size cap through the already-open handle.
///
/// The read is bounded by `take(MAX + 1)` rather than by a preceding metadata
/// check, so a file that grows or is replaced after the name is opened cannot
/// exceed the cap.
fn read_manifest_text(reader: impl Read) -> Result<String, String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_PLUGIN_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read plugin.yaml: {error}"))?;
    if bytes.len() as u64 > MAX_PLUGIN_MANIFEST_BYTES {
        return Err("plugin.yaml exceeds the 256 KiB limit".to_string());
    }
    String::from_utf8(bytes)
        .map_err(|_| "cannot read plugin.yaml: stream did not contain valid UTF-8".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL: &str = r#"
schema_version: "0.1"
id: test.plugin
name: Test Plugin
version: "0.0.1"
science:
  theory: theory.md
runner:
  kind: python
  entry: runner.py
"#;

    fn write_plugin(root: &Path, directory: &str, manifest: &str) {
        let dir = root.join(directory);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("plugin.yaml"), manifest).unwrap();
        fs::write(dir.join("theory.md"), "# Theory").unwrap();
        fs::write(dir.join("runner.py"), "").unwrap();
    }

    const PARAMETERIZED: &str = r#"
schema_version: "0.1"
id: test.params
name: Parameterized Plugin
version: "0.0.1"
science:
  theory: theory.md
runner:
  kind: python
  entry: runner.py
parameters:
  n_samples: { type: integer, default: 800, minimum: 100, maximum: 5000 }
"#;

    #[test]
    fn validates_runner_config_against_manifest() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path(), "demo", PARAMETERIZED);
        let report = discover_plugins(temp.path()).unwrap();
        let manifest = &report.plugins[0].manifest;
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
    fn discovers_valid_plugin() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path(), "demo", MINIMAL);
        let report = discover_plugins(temp.path()).unwrap();
        assert_eq!(report.errors.len(), 0, "{:?}", report.errors);
        assert_eq!(report.plugins.len(), 1);
        assert_eq!(report.plugins[0].manifest.id, "test.plugin");
        assert_eq!(report.plugins[0].manifest.runner.timeout_seconds(), 600);
    }

    fn manifest_padded_to(id: &str, bytes: usize) -> String {
        let mut manifest = MINIMAL.replace("test.plugin", id);
        assert!(manifest.len() < bytes);
        let remaining = bytes - manifest.len();
        assert!(remaining >= 2);
        manifest.push('#');
        manifest.push_str(&"x".repeat(remaining - 2));
        manifest.push('\n');
        assert_eq!(manifest.len(), bytes);
        manifest
    }

    #[test]
    fn reports_an_oversized_plugin_manifest() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(
            temp.path(),
            "valid",
            &MINIMAL.replace("test.plugin", "test.valid"),
        );
        write_plugin(
            temp.path(),
            "oversized",
            &manifest_padded_to("test.oversized", MAX_PLUGIN_MANIFEST_BYTES as usize + 1),
        );
        let report = discover_plugins(temp.path()).unwrap();
        assert_eq!(report.plugins.len(), 1);
        assert_eq!(report.plugins[0].manifest.id, "test.valid");
        assert_eq!(report.errors.len(), 1, "{:?}", report.errors);
        assert!(report.errors[0].message.contains("256 KiB limit"));
    }

    #[test]
    fn accepts_a_plugin_manifest_at_the_limit() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(
            temp.path(),
            "at_limit",
            &manifest_padded_to("test.atlimit", MAX_PLUGIN_MANIFEST_BYTES as usize),
        );
        let report = discover_plugins(temp.path()).unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert_eq!(report.plugins.len(), 1);
        assert_eq!(report.plugins[0].manifest.id, "test.atlimit");
    }

    #[test]
    fn rejects_anchors_and_aliases_before_deserializing() {
        // `runner.x` is a field serde would ignore and `assumptions` would
        // expand; both must be refused by the guard before the parser runs.
        let runner_bomb = MINIMAL.replace(
            "runner:\n  kind: python\n  entry: runner.py",
            "runner:\n  kind: python\n  entry: runner.py\n  x: &a [1, 2, 3]",
        );
        let assumptions_bomb = MINIMAL.replace(
            "science:\n  theory: theory.md",
            "science:\n  theory: theory.md\n  assumptions: [&a assumption, *a]",
        );
        for (directory, manifest) in [("runner", runner_bomb), ("assumptions", assumptions_bomb)] {
            let temp = tempfile::tempdir().unwrap();
            write_plugin(temp.path(), directory, &manifest);
            let report = discover_plugins(temp.path()).unwrap();
            assert!(report.plugins.is_empty(), "{directory}");
            assert_eq!(report.errors.len(), 1, "{directory}: {:?}", report.errors);
            assert!(
                report.errors[0]
                    .message
                    .contains("YAML anchors and aliases are not supported"),
                "{directory}: {}",
                report.errors[0].message
            );
            assert!(
                report.errors[0].message.contains("plugin.yaml"),
                "{directory}: {}",
                report.errors[0].message
            );
        }
    }

    /// A valid manifest whose assumptions anchor one value and alias it many
    /// times, with a libyaml line break (`\r`, NEL, LS, or PS) instead of
    /// `\n`. A scanner that only splits on `\n` reads it as one line, accepts
    /// the anchor, and discovery loads the expanded manifest.
    fn break_separated_plugin_bomb(separator: &str) -> String {
        let mut lines = vec![
            "schema_version: \"0.1\"".to_string(),
            "id: test.bomb".to_string(),
            "name: Bomb".to_string(),
            "version: \"0.0.1\"".to_string(),
            "science:".to_string(),
            "  theory: theory.md".to_string(),
            "  assumptions:".to_string(),
            format!("    - &a \"{}\"", "A".repeat(64)),
        ];
        lines.extend((0..200).map(|_| "    - *a".to_string()));
        lines.push("runner:".to_string());
        lines.push("  kind: python".to_string());
        lines.push("  entry: runner.py".to_string());
        let mut text = lines.join(separator);
        text.push_str(separator);
        text
    }

    #[test]
    fn rejects_anchor_bombs_split_by_every_libyaml_line_break() {
        for (name, separator) in [
            ("CR", "\r"),
            ("NEL", "\u{85}"),
            ("LS", "\u{2028}"),
            ("PS", "\u{2029}"),
        ] {
            let manifest = break_separated_plugin_bomb(separator);
            // Premise: serde_norway reads this as a valid manifest, so only
            // the guard stops discovery from loading the expanded aliases.
            serde_norway::from_str::<crate::manifest::PluginManifest>(&manifest)
                .unwrap_or_else(|error| panic!("{name} fixture must parse: {error}"));
            let temp = tempfile::tempdir().unwrap();
            write_plugin(temp.path(), "bomb", &manifest);
            let report = discover_plugins(temp.path()).unwrap();
            assert!(report.plugins.is_empty(), "{name}");
            assert_eq!(report.errors.len(), 1, "{name}: {:?}", report.errors);
            assert!(
                report.errors[0]
                    .message
                    .contains("YAML anchors and aliases are not supported"),
                "{name}: {}",
                report.errors[0].message
            );
        }
    }

    #[test]
    fn rejects_an_anchored_flow_root_hidden_behind_a_byte_order_mark() {
        let manifest = "\u{feff}&root {schema_version: \"0.1\", id: test.bom, name: Bomb, \
             version: \"0.0.1\", science: {theory: theory.md}, \
             runner: {kind: python, entry: runner.py}}\n"
            .to_string();
        serde_norway::from_str::<crate::manifest::PluginManifest>(&manifest)
            .expect("fixture must parse for the guard to matter");
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path(), "bomb", &manifest);
        let report = discover_plugins(temp.path()).unwrap();
        assert!(report.plugins.is_empty());
        assert_eq!(report.errors.len(), 1, "{:?}", report.errors);
        assert!(
            report.errors[0]
                .message
                .contains("YAML anchors and aliases are not supported"),
            "{}",
            report.errors[0].message
        );
    }

    #[test]
    fn rejects_a_flow_parameters_bomb_with_colon_adjacent_anchors() {
        let value = "A".repeat(2_048);
        let mut parameters =
            format!("{{\"p0\": {{\"type\": \"string\", \"default\":&a \"{value}\"}}");
        for index in 1..=200 {
            parameters.push_str(&format!(
                ", \"p{index}\": {{\"type\": \"string\", \"default\":*a}}"
            ));
        }
        parameters.push('}');
        let manifest = format!(
            "{}parameters: {parameters}\n",
            MINIMAL.trim_start_matches('\n')
        );
        serde_norway::from_str::<crate::manifest::PluginManifest>(&manifest)
            .expect("fixture must parse for the guard to matter");
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path(), "bomb", &manifest);
        let report = discover_plugins(temp.path()).unwrap();
        assert!(report.plugins.is_empty());
        assert_eq!(report.errors.len(), 1, "{:?}", report.errors);
        assert!(
            report.errors[0]
                .message
                .contains("YAML anchors and aliases are not supported"),
            "{}",
            report.errors[0].message
        );
    }

    #[cfg(unix)]
    #[test]
    fn reports_a_linked_directory_that_cannot_be_followed() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        write_plugin(
            temp.path(),
            "valid",
            &MINIMAL.replace("test.plugin", "test.valid"),
        );
        symlink(
            temp.path().join("missing-target"),
            temp.path().join("dangling"),
        )
        .unwrap();
        let report = discover_plugins(temp.path()).unwrap();
        assert_eq!(report.plugins.len(), 1);
        assert_eq!(report.errors.len(), 1, "{:?}", report.errors);
        assert!(
            report.errors[0]
                .message
                .contains("cannot follow linked directory"),
            "{}",
            report.errors[0].message
        );
        assert!(report.errors[0].path.ends_with("dangling"));
    }

    #[cfg(unix)]
    #[test]
    fn follows_a_symlinked_plugin_inside_the_root_and_rejects_one_outside() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        // Two levels deep so the target itself is not a scanned root entry.
        write_plugin(temp.path(), "storage/actual", MINIMAL);
        symlink(
            temp.path().join("storage/actual"),
            temp.path().join("inside"),
        )
        .unwrap();

        let outside = tempfile::tempdir().unwrap();
        write_plugin(
            outside.path(),
            "external",
            &MINIMAL.replace("test.plugin", "test.external"),
        );
        symlink(outside.path().join("external"), temp.path().join("outside")).unwrap();

        let report = discover_plugins(temp.path()).unwrap();
        assert_eq!(report.plugins.len(), 1, "{:?}", report.errors);
        assert_eq!(report.plugins[0].manifest.id, "test.plugin");
        assert!(report.plugins[0].root.ends_with("storage/actual"));
        assert_eq!(report.errors.len(), 1, "{:?}", report.errors);
        assert!(
            report.errors[0]
                .message
                .contains("plugin directory escapes the plugins root"),
            "{}",
            report.errors[0].message
        );
    }

    #[cfg(windows)]
    #[test]
    fn reports_a_junction_that_escapes_the_plugins_root() {
        let temp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        write_plugin(outside.path(), "external", MINIMAL);
        let link = temp.path().join("junction");
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(outside.path().join("external"))
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J failed");
        let report = discover_plugins(temp.path()).unwrap();
        assert!(report.plugins.is_empty(), "{:?}", report.errors);
        assert!(
            report.errors.iter().any(|error| error
                .message
                .contains("plugin directory escapes the plugins root")),
            "{:?}",
            report.errors
        );
    }

    #[cfg(unix)]
    #[test]
    fn rejects_a_required_file_symlink_outside_the_plugin() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("plugin");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("plugin.yaml"), MINIMAL).unwrap();
        fs::write(dir.join("runner.py"), "").unwrap();
        fs::write(temp.path().join("external-theory.md"), "# Theory").unwrap();
        symlink(
            temp.path().join("external-theory.md"),
            dir.join("theory.md"),
        )
        .unwrap();
        let report = discover_plugins(temp.path()).unwrap();
        assert!(report.plugins.is_empty());
        assert!(
            report.errors[0]
                .message
                .contains("escapes the plugin directory"),
            "{}",
            report.errors[0].message
        );
    }

    #[test]
    fn bounds_the_manifest_read_at_the_cap() {
        // A source far larger than the cap stands in for a file that grows
        // after it is opened; the read must stop at the cap instead of
        // trusting the size observed before the read.
        struct Growing {
            remaining: usize,
        }
        impl Read for Growing {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                let written = buffer.len().min(self.remaining);
                buffer[..written].fill(b'x');
                self.remaining -= written;
                Ok(written)
            }
        }
        let error = read_manifest_text(Growing {
            remaining: 8 * 1024 * 1024,
        })
        .unwrap_err();
        assert!(error.contains("256 KiB limit"), "{error}");

        let at_limit =
            read_manifest_text(std::io::repeat(b'x').take(MAX_PLUGIN_MANIFEST_BYTES)).unwrap();
        assert_eq!(at_limit.len() as u64, MAX_PLUGIN_MANIFEST_BYTES);
    }

    #[test]
    fn rejects_duplicate_ids() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(temp.path(), "one", MINIMAL);
        write_plugin(temp.path(), "two", MINIMAL);
        let report = discover_plugins(temp.path()).unwrap();
        assert_eq!(report.plugins.len(), 0);
        assert_eq!(report.errors.len(), 2);
        assert!(report
            .errors
            .iter()
            .all(|error| error.message.contains("duplicate plugin id")));
    }

    #[test]
    fn validates_input_values_and_applies_defaults() {
        let yaml = format!("{MINIMAL}\nparameters:\n  nx: {{ type: integer, minimum: 16, default: 32 }}\n  mode: {{ type: enum, options: [a, b], required: true }}\n");
        let manifest: PluginManifest = serde_norway::from_str(&yaml).unwrap();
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
        write_plugin(
            temp.path(),
            "newer",
            &MINIMAL.replace("schema_version: \"0.1\"", "schema_version: \"0.9\""),
        );
        let report = discover_plugins(temp.path()).unwrap();
        assert!(report.plugins.is_empty());
        assert!(report.errors[0].message.contains("schema_version"));
    }

    #[test]
    fn rejects_missing_required_field() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(
            temp.path(),
            "missing",
            &MINIMAL.replace("name: Test Plugin\n", ""),
        );
        let report = discover_plugins(temp.path()).unwrap();
        assert!(report.plugins.is_empty());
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
        write_plugin(temp.path(), "invalid", &yaml);
        let report = discover_plugins(temp.path()).unwrap();
        assert!(report.plugins.is_empty());
        assert!(report.errors[0].message.contains("runner.timeout_seconds"));
        assert!(report.errors[0].message.contains("parameters.dx"));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_manifest_symlink_outside_plugin() {
        use std::os::unix::fs::symlink;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("plugin");
        fs::create_dir(&dir).unwrap();
        fs::write(temp.path().join("external.yaml"), MINIMAL).unwrap();
        symlink(temp.path().join("external.yaml"), dir.join("plugin.yaml")).unwrap();
        let report = discover_plugins(temp.path()).unwrap();
        assert!(report.plugins.is_empty());
        assert!(report.errors[0].message.contains("escapes"));
    }

    #[test]
    fn rejects_missing_runner_file() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("broken");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("plugin.yaml"), MINIMAL).unwrap();
        fs::write(dir.join("theory.md"), "# Theory").unwrap();
        let report = discover_plugins(temp.path()).unwrap();
        assert_eq!(report.plugins.len(), 0);
        assert!(report.errors[0].message.contains("runner.entry"));
    }

    #[test]
    fn rejects_escaping_theory_path() {
        let temp = tempfile::tempdir().unwrap();
        write_plugin(
            temp.path(),
            "escape",
            &MINIMAL.replace("theory: theory.md", "theory: ../theory.md"),
        );
        let report = discover_plugins(temp.path()).unwrap();
        assert_eq!(report.plugins.len(), 0);
        assert!(report.errors[0].message.contains("science.theory"));
    }
}
