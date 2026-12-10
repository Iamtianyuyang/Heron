use std::collections::BTreeMap;

use serde::Deserialize;

use crate::manifest::{
    OutputSpec, PluginManifest, Runner, Science, ValidationIssue, ValidationSpec,
};
use crate::parameters::ParameterSpec;

pub const EXPERIMENT_PATH: &str = "experiments/experiment.yaml";
const MAX_ID_CHARS: usize = 80;

/// The one active project experiment. Runner, parameters, outputs, and
/// validation use the plugin protocol unchanged.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectExperimentManifest {
    pub schema_version: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub version: String,
    pub runner: Runner,
    #[serde(default)]
    pub parameters: BTreeMap<String, ParameterSpec>,
    #[serde(default)]
    pub outputs: Vec<OutputSpec>,
    #[serde(default)]
    pub validation: ValidationSpec,
}

impl ProjectExperimentManifest {
    pub fn parse(text: &str) -> Result<Self, String> {
        crate::yaml_guard::reject_yaml_anchors(text, "experiments/experiment.yaml")?;
        let manifest: Self = serde_norway::from_str(text)
            .map_err(|error| format!("invalid experiments/experiment.yaml: {error}"))?;
        let issues = manifest.validate();
        if issues.is_empty() {
            Ok(manifest)
        } else {
            Err(issues
                .iter()
                .map(|issue| format!("{}: {}", issue.field, issue.message))
                .collect::<Vec<_>>()
                .join("; "))
        }
    }

    pub fn validate(&self) -> Vec<ValidationIssue> {
        let mut issues = Vec::new();
        if !valid_id(&self.id) {
            issues.push(ValidationIssue {
                field: "id".to_string(),
                message: "use lowercase letters, digits, `.`, `_` or `-`, starting with a letter or digit".to_string(),
            });
        }
        issues.extend(self.as_plugin_manifest().validate());
        issues
    }

    pub fn as_plugin_manifest(&self) -> PluginManifest {
        PluginManifest {
            schema_version: self.schema_version.clone(),
            id: project_manifest_id(&self.id),
            name: self.name.clone(),
            version: if self.version.trim().is_empty() {
                "0.1.0".to_string()
            } else {
                self.version.clone()
            },
            science: Science {
                theory: "README.md".to_string(),
                assumptions: Vec::new(),
            },
            runner: self.runner.clone(),
            parameters: self.parameters.clone(),
            outputs: self.outputs.clone(),
            validation: self.validation.clone(),
        }
    }

    pub fn runner_kind(&self) -> &'static str {
        match self.runner {
            Runner::Python { .. } => "python",
            Runner::Executable { .. } => "executable",
        }
    }

    pub fn entry(&self) -> &str {
        match &self.runner {
            Runner::Python { entry, .. } => entry,
            Runner::Executable { path, .. } => path,
        }
    }
}

/// Synthetic plugin identity for internal reuse; it never enters plugin discovery.
pub fn project_manifest_id(experiment_id: &str) -> String {
    let mut sanitized = String::new();
    for character in experiment_id.chars() {
        let next = character.to_ascii_lowercase();
        if next.is_ascii_alphanumeric() {
            sanitized.push(next);
        } else if !sanitized.ends_with('-') {
            sanitized.push('-');
        }
    }
    let sanitized = sanitized.trim_matches('-');
    let baseline = if sanitized.is_empty() {
        "experiment"
    } else {
        sanitized
    };
    format!("project-{}", baseline.chars().take(60).collect::<String>())
}

fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit())
        && id.chars().count() <= MAX_ID_CHARS
        && chars.all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || matches!(character, '.' | '_' | '-')
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const MANIFEST: &str = r#"
schema_version: "0.1"
id: ddpm-demo
name: DDPM demo
runner:
  kind: python
  entry: experiments/runner.py
  timeout_seconds: 120
parameters:
  steps: { type: integer, default: 20, minimum: 1, maximum: 5000 }
outputs:
  - { name: metrics, format: json }
"#;

    #[test]
    fn parses_runner_and_fills_parameter_defaults() {
        let manifest = ProjectExperimentManifest::parse(MANIFEST).unwrap();
        assert_eq!(manifest.runner_kind(), "python");
        assert_eq!(manifest.entry(), "experiments/runner.py");
        let config = crate::protocol::RunConfig {
            schema_version: "0.1".to_string(),
            parameters: serde_json::Map::new(),
        };
        let validated = manifest
            .as_plugin_manifest()
            .validate_run_config(&config)
            .unwrap();
        assert_eq!(validated.parameters["steps"], json!(20));
    }

    #[test]
    fn rejects_escaping_runner_paths_and_invalid_ids() {
        let escaped = MANIFEST.replace("experiments/runner.py", "../runner.py");
        assert!(ProjectExperimentManifest::parse(&escaped).is_err());
        let bad_id = MANIFEST.replace("id: ddpm-demo", "id: ../demo");
        assert!(ProjectExperimentManifest::parse(&bad_id).is_err());
    }

    #[test]
    fn rejects_anchors_and_aliases() {
        let bomb = MANIFEST.replace(
            "  timeout_seconds: 120",
            "  timeout_seconds: 120\n  x: &a [1, 2, 3]",
        );
        let error = ProjectExperimentManifest::parse(&bomb).unwrap_err();
        assert!(
            error.contains("experiments/experiment.yaml")
                && error.contains("anchors and aliases are not supported"),
            "{error}"
        );

        let alias = MANIFEST.replace(
            "outputs:\n  - { name: metrics, format: json }",
            "outputs: &o [{ name: metrics, format: json }]\nvalidation: *o",
        );
        let error = ProjectExperimentManifest::parse(&alias).unwrap_err();
        assert!(
            error.contains("anchors and aliases are not supported"),
            "{error}"
        );
    }

    #[test]
    fn builds_a_safe_synthetic_identity() {
        assert_eq!(project_manifest_id("DDPM demo"), "project-ddpm-demo");
        assert_eq!(project_manifest_id("../"), "project-experiment");
    }
}
