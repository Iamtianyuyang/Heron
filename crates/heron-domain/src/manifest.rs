use serde::{Deserialize, Serialize};

use crate::paths::is_safe_relative;

pub const SUPPORTED_SCHEMA_VERSION: &str = "0.1";
pub const DEFAULT_TIMEOUT_SECONDS: u64 = 600;
/// Seven days: the longest timeout a runner may request. Anything longer is
/// almost certainly a typo, and the desktop must be able to compute a deadline
/// for it on every platform.
pub const MAX_TIMEOUT_SECONDS: u64 = 7 * 24 * 60 * 60;
pub const MAX_PLUGIN_ID_CHARS: usize = 80;
const MAX_RUNNER_DEPENDENCIES: usize = 256;
const PLACEHOLDERS: [&str; 3] = ["{config}", "{output}", "{plugin_root}"];
const OUTPUT_FORMATS: [&str; 4] = ["npz", "png", "gif", "json"];

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PluginManifest {
    pub schema_version: String,
    pub id: String,
    pub name: String,
    pub version: String,
    pub science: Science,
    pub runner: Runner,
    #[serde(default)]
    pub parameters: std::collections::BTreeMap<String, crate::parameters::ParameterSpec>,
    #[serde(default)]
    pub outputs: Vec<OutputSpec>,
    #[serde(default)]
    pub validation: ValidationSpec,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Science {
    pub theory: String,
    #[serde(default)]
    pub assumptions: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Runner {
    Python {
        entry: String,
        #[serde(default)]
        dependencies: Vec<String>,
        #[serde(default = "default_timeout")]
        timeout_seconds: u64,
    },
    Executable {
        path: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default = "default_timeout")]
        timeout_seconds: u64,
    },
}

fn default_timeout() -> u64 {
    DEFAULT_TIMEOUT_SECONDS
}

impl Runner {
    pub fn timeout_seconds(&self) -> u64 {
        match self {
            Self::Python {
                timeout_seconds, ..
            }
            | Self::Executable {
                timeout_seconds, ..
            } => *timeout_seconds,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OutputSpec {
    pub name: String,
    pub format: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ValidationSpec {
    #[serde(default)]
    pub tests: Vec<String>,
    #[serde(default)]
    pub checks: Vec<CheckSpec>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckSpec {
    pub metric: String,
    pub op: CheckOp,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckOp {
    Lte,
    Gte,
    Lt,
    Gt,
    Eq,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationIssue {
    pub field: String,
    pub message: String,
}

impl ValidationIssue {
    fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
        }
    }
}

impl CheckSpec {
    pub fn evaluate(&self, metrics: &serde_json::Map<String, serde_json::Value>) -> bool {
        let Some(actual) = metrics.get(&self.metric) else {
            return false;
        };
        match self.op {
            CheckOp::Eq => {
                if let (Some(a), Some(b)) = (actual.as_f64(), self.value.as_f64()) {
                    a.is_finite() && b.is_finite() && a == b
                } else {
                    actual.is_boolean() && actual == &self.value
                }
            }
            CheckOp::Lt | CheckOp::Lte | CheckOp::Gt | CheckOp::Gte => {
                let (Some(a), Some(b)) = (actual.as_f64(), self.value.as_f64()) else {
                    return false;
                };
                if !a.is_finite() || !b.is_finite() {
                    return false;
                }
                match self.op {
                    CheckOp::Lt => a < b,
                    CheckOp::Lte => a <= b,
                    CheckOp::Gt => a > b,
                    CheckOp::Gte => a >= b,
                    CheckOp::Eq => unreachable!(),
                }
            }
        }
    }
}

impl PluginManifest {
    pub fn validate(&self) -> Vec<ValidationIssue> {
        let mut issues = Vec::new();

        if self.schema_version != SUPPORTED_SCHEMA_VERSION {
            issues.push(ValidationIssue::new(
                "schema_version",
                format!("unsupported version `{}`", self.schema_version),
            ));
        }
        if !is_valid_id(&self.id) {
            issues.push(ValidationIssue::new(
                "id",
                "use lowercase letters, digits, `.`, `_` or `-`, starting with a letter or digit",
            ));
        }
        if self.id.chars().count() > MAX_PLUGIN_ID_CHARS {
            issues.push(ValidationIssue::new(
                "id",
                format!("must be at most {MAX_PLUGIN_ID_CHARS} characters"),
            ));
        }
        if self.name.trim().is_empty() {
            issues.push(ValidationIssue::new("name", "must not be empty"));
        }
        if self.version.trim().is_empty() {
            issues.push(ValidationIssue::new("version", "must not be empty"));
        }
        if !is_safe_relative(&self.science.theory) || !self.science.theory.ends_with(".md") {
            issues.push(ValidationIssue::new(
                "science.theory",
                "must be a safe relative Markdown path",
            ));
        }

        let timeout = self.runner.timeout_seconds();
        if timeout == 0 {
            issues.push(ValidationIssue::new(
                "runner.timeout_seconds",
                "must be greater than zero",
            ));
        } else if timeout > MAX_TIMEOUT_SECONDS {
            issues.push(ValidationIssue::new(
                "runner.timeout_seconds",
                format!("must not exceed {MAX_TIMEOUT_SECONDS} seconds (7 days)"),
            ));
        }
        match &self.runner {
            Runner::Python {
                entry,
                dependencies,
                ..
            } => {
                if !is_safe_relative(entry) || !entry.ends_with(".py") {
                    issues.push(ValidationIssue::new(
                        "runner.entry",
                        "must be a safe relative Python path",
                    ));
                }
                if dependencies.len() > MAX_RUNNER_DEPENDENCIES {
                    issues.push(ValidationIssue::new(
                        "runner.dependencies",
                        format!("supports at most {MAX_RUNNER_DEPENDENCIES} entries"),
                    ));
                }
                for (index, dependency) in dependencies.iter().enumerate() {
                    if !is_valid_identifier(dependency) {
                        issues.push(ValidationIssue::new(
                            format!("runner.dependencies[{index}]"),
                            "must be a top-level Python import name matching [A-Za-z_][A-Za-z0-9_]*",
                        ));
                    }
                }
            }
            Runner::Executable { path, args, .. } => {
                if !is_safe_relative(path) {
                    issues.push(ValidationIssue::new(
                        "runner.path",
                        "must be a safe relative path",
                    ));
                }
                for (index, arg) in args.iter().enumerate() {
                    let has_braces = arg.contains('{') || arg.contains('}');
                    if has_braces && !PLACEHOLDERS.contains(&arg.as_str()) {
                        issues.push(ValidationIssue::new(
                            format!("runner.args[{index}]"),
                            format!(
                                "unknown placeholder `{arg}`, allowed: {}",
                                PLACEHOLDERS.join(", ")
                            ),
                        ));
                    }
                }
            }
        }

        for (name, spec) in &self.parameters {
            if name.trim().is_empty() || !is_valid_identifier(name) {
                issues.push(ValidationIssue::new(
                    "parameters",
                    format!("invalid parameter name `{name}`"),
                ));
            }
            issues.extend(spec.validate(name));
        }

        let mut output_names = std::collections::HashSet::new();
        for (index, output) in self.outputs.iter().enumerate() {
            if output.name.trim().is_empty() {
                issues.push(ValidationIssue::new(
                    format!("outputs[{index}].name"),
                    "must not be empty",
                ));
            } else if !output_names.insert(output.name.as_str()) {
                issues.push(ValidationIssue::new(
                    format!("outputs[{index}].name"),
                    "duplicate output name",
                ));
            }
            if !OUTPUT_FORMATS.contains(&output.format.as_str()) {
                issues.push(ValidationIssue::new(
                    format!("outputs[{index}].format"),
                    format!("unsupported format `{}`", output.format),
                ));
            }
        }

        for (index, test) in self.validation.tests.iter().enumerate() {
            if !is_safe_relative(test) {
                issues.push(ValidationIssue::new(
                    format!("validation.tests[{index}]"),
                    "must be a safe relative path",
                ));
            }
        }
        for (index, check) in self.validation.checks.iter().enumerate() {
            if check.metric.trim().is_empty() {
                issues.push(ValidationIssue::new(
                    format!("validation.checks[{index}].metric"),
                    "must not be empty",
                ));
            }
            match check.op {
                CheckOp::Lte | CheckOp::Gte | CheckOp::Lt | CheckOp::Gt => {
                    if !check.value.is_number() {
                        issues.push(ValidationIssue::new(
                            format!("validation.checks[{index}].value"),
                            "ordered comparisons require a number",
                        ));
                    }
                }
                CheckOp::Eq => {
                    if !(check.value.is_number() || check.value.is_boolean()) {
                        issues.push(ValidationIssue::new(
                            format!("validation.checks[{index}].value"),
                            "equality requires a number or boolean",
                        ));
                    }
                }
            }
        }

        issues
    }

    pub fn validate_run_config(
        &self,
        config: &crate::protocol::RunConfig,
    ) -> Result<crate::protocol::RunConfig, Vec<ValidationIssue>> {
        if config.schema_version != crate::protocol::PROTOCOL_SCHEMA_VERSION {
            return Err(vec![ValidationIssue::new(
                "schema_version",
                "unsupported runner configuration version",
            )]);
        }
        self.validate_parameters(&config.parameters)
            .map(|parameters| crate::protocol::RunConfig {
                schema_version: config.schema_version.clone(),
                parameters,
            })
    }

    pub fn validate_parameters(
        &self,
        input: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<serde_json::Map<String, serde_json::Value>, Vec<ValidationIssue>> {
        let mut values = serde_json::Map::new();
        let mut issues = Vec::new();
        for name in input.keys() {
            if !self.parameters.contains_key(name) {
                issues.push(ValidationIssue::new(
                    format!("parameters.{name}"),
                    "unknown parameter",
                ));
            }
        }
        for (name, spec) in &self.parameters {
            let value = input.get(name).cloned().or_else(|| spec.default_value());
            match value {
                Some(value) => {
                    issues.extend(spec.validate_value(name, &value));
                    values.insert(name.clone(), value);
                }
                None if spec.is_required() => issues.push(ValidationIssue::new(
                    format!("parameters.{name}"),
                    "required parameter is missing",
                )),
                None => {}
            }
        }
        if issues.is_empty() {
            Ok(values)
        } else {
            Err(issues)
        }
    }

    pub fn required_relative_paths(&self) -> Vec<(&'static str, &str)> {
        let mut paths = vec![("science.theory", self.science.theory.as_str())];
        match &self.runner {
            Runner::Python { entry, .. } => paths.push(("runner.entry", entry.as_str())),
            Runner::Executable { path, .. } => paths.push(("runner.path", path.as_str())),
        }
        paths
    }
}

fn is_valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_python_dependency_names() {
        let manifest: PluginManifest = serde_norway::from_str(
            r#"
schema_version: "0.1"
id: test.python
name: Python plugin
version: "0.0.1"
science:
  theory: theory.md
runner:
  kind: python
  entry: runner.py
  dependencies:
    - numpy
    - _module2
    - 'os; invalid'
    - "os\ninvalid"
    - "'os'"
    - 'os()'
    - 'dir/os'
    - 'dir\os'
    - '.os'
    - 'os..path'
    - 'os.'
    - 'os.path'
    - ''
    - ' os'
    - '1os'
    - 'my-package'
"#,
        )
        .unwrap();

        let fields: Vec<_> = manifest
            .validate()
            .into_iter()
            .map(|issue| issue.field)
            .collect();
        let expected: Vec<_> = (2..16)
            .map(|index| format!("runner.dependencies[{index}]"))
            .collect();
        assert_eq!(fields, expected);
    }

    fn manifest_with_dependencies(count: usize) -> PluginManifest {
        PluginManifest {
            schema_version: SUPPORTED_SCHEMA_VERSION.to_string(),
            id: "test.dependencies".to_string(),
            name: "Dependency plugin".to_string(),
            version: "0.0.1".to_string(),
            science: Science {
                theory: "theory.md".to_string(),
                assumptions: Vec::new(),
            },
            runner: Runner::Python {
                entry: "runner.py".to_string(),
                dependencies: (0..count)
                    .map(|index| format!("dependency_{index}"))
                    .collect(),
                timeout_seconds: DEFAULT_TIMEOUT_SECONDS,
            },
            parameters: std::collections::BTreeMap::new(),
            outputs: Vec::new(),
            validation: ValidationSpec::default(),
        }
    }

    #[test]
    fn rejects_a_manifest_with_too_many_runner_dependencies() {
        let manifest = manifest_with_dependencies(MAX_RUNNER_DEPENDENCIES + 1);
        let issues = manifest.validate();
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].field, "runner.dependencies");
        assert!(
            issues[0]
                .message
                .contains(&format!("at most {MAX_RUNNER_DEPENDENCIES} entries")),
            "unexpected message: {}",
            issues[0].message
        );
    }

    #[test]
    fn accepts_exactly_the_dependency_cap() {
        let manifest = manifest_with_dependencies(MAX_RUNNER_DEPENDENCIES);
        assert!(manifest.validate().is_empty());
    }

    #[test]
    fn rejects_unknown_runner_fields() {
        let yaml = r#"
schema_version: "0.1"
id: test.runner
name: Runner plugin
version: "0.0.1"
science: { theory: theory.md }
runner:
  kind: python
  entry: runner.py
  extra: 1
"#;
        // Pin the exact message so adding a `Runner` field updates this list
        // instead of silently widening what a manifest may carry.
        let error = serde_norway::from_str::<PluginManifest>(yaml)
            .unwrap_err()
            .to_string();
        assert_eq!(
            error.split(" at line").next().unwrap(),
            "unknown field `extra`, expected one of `entry`, `dependencies`, `timeout_seconds`"
        );
    }

    #[test]
    fn bounds_runner_timeouts_and_plugin_ids() {
        let mut manifest = manifest_with_dependencies(0);
        if let Runner::Python {
            timeout_seconds, ..
        } = &mut manifest.runner
        {
            *timeout_seconds = MAX_TIMEOUT_SECONDS;
        }
        assert!(manifest.validate().is_empty());

        if let Runner::Python {
            timeout_seconds, ..
        } = &mut manifest.runner
        {
            *timeout_seconds = MAX_TIMEOUT_SECONDS + 1;
        }
        let issues = manifest.validate();
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].field, "runner.timeout_seconds");
        assert!(issues[0].message.contains("604800"), "{issues:?}");

        let mut manifest = manifest_with_dependencies(0);
        manifest.id = format!("test.{}", "a".repeat(10_000));
        let issues = manifest.validate();
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!(issues[0].field, "id");
        assert!(issues[0].message.contains("80"), "{issues:?}");
    }

    #[test]
    fn checks_fail_for_missing_or_incompatible_metrics() {
        let check = CheckSpec {
            metric: "cfl".into(),
            op: CheckOp::Lte,
            value: json!(1.0),
        };
        let metrics = json!({"cfl": 0.9}).as_object().unwrap().clone();
        assert!(check.evaluate(&metrics));
        assert!(!check.evaluate(json!({"cfl":1.1}).as_object().unwrap()));
        assert!(!check.evaluate(json!({"cfl":"0.9"}).as_object().unwrap()));
        assert!(!check.evaluate(&serde_json::Map::new()));
        let flag = CheckSpec {
            metric: "finite".into(),
            op: CheckOp::Eq,
            value: json!(true),
        };
        assert!(flag.evaluate(json!({"finite":true}).as_object().unwrap()));
        assert!(!flag.evaluate(json!({"finite":false}).as_object().unwrap()));
    }

    #[test]
    fn rejects_nonfinite_yaml_bounds_and_defaults() {
        let spec: crate::parameters::ParameterSpec =
            serde_norway::from_str("type: number\ndefault: .nan\nminimum: -.inf\n").unwrap();
        assert!(spec
            .validate("x")
            .iter()
            .any(|issue| issue.message.contains("finite")));
    }
}
