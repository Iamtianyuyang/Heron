use serde::{Deserialize, Serialize};

use crate::manifest::ValidationIssue;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ParameterSpec {
    Integer(NumericSpec<i64>),
    Number(NumericSpec<f64>),
    Boolean(BooleanSpec),
    String(StringSpec),
    Enum(EnumSpec),
    File(FileSpec),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NumericSpec<T> {
    #[serde(default)]
    pub default: Option<T>,
    #[serde(default)]
    pub minimum: Option<T>,
    #[serde(default)]
    pub maximum: Option<T>,
    #[serde(default)]
    pub exclusive_minimum: Option<T>,
    #[serde(default)]
    pub exclusive_maximum: Option<T>,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub required: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BooleanSpec {
    #[serde(default)]
    pub default: Option<bool>,
    #[serde(default)]
    pub required: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StringSpec {
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub required: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EnumSpec {
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub required: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FileSpec {
    pub format: String,
    #[serde(default)]
    pub required: Option<bool>,
}

impl ParameterSpec {
    pub fn validate(&self, name: &str) -> Vec<ValidationIssue> {
        match self {
            Self::Integer(spec) => validate_numeric(name, spec),
            Self::Number(spec) => {
                let mut issues = validate_numeric(name, spec);
                if [
                    spec.default,
                    spec.minimum,
                    spec.maximum,
                    spec.exclusive_minimum,
                    spec.exclusive_maximum,
                ]
                .into_iter()
                .flatten()
                .any(|number| !number.is_finite())
                {
                    issues.push(issue(name, "numeric defaults and bounds must be finite"));
                }
                issues
            }
            Self::Boolean(_) | Self::String(_) => Vec::new(),
            Self::Enum(spec) => {
                let mut issues = Vec::new();
                if spec.options.is_empty() {
                    issues.push(issue(name, "enum requires at least one option"));
                }
                let mut seen = std::collections::HashSet::new();
                for option in &spec.options {
                    if option.trim().is_empty() {
                        issues.push(issue(name, "enum option must not be empty"));
                    }
                    if !seen.insert(option) {
                        issues.push(issue(name, format!("duplicate enum option `{option}`")));
                    }
                }
                if let Some(default) = &spec.default {
                    if !spec.options.contains(default) {
                        issues.push(issue(
                            name,
                            format!("enum default `{default}` is not an option"),
                        ));
                    }
                }
                issues
            }
            Self::File(spec) => {
                if spec.format.trim().is_empty() {
                    vec![issue(name, "file format must not be empty")]
                } else {
                    Vec::new()
                }
            }
        }
    }

    pub fn default_value(&self) -> Option<serde_json::Value> {
        match self {
            Self::Integer(spec) => spec.default.map(Into::into),
            Self::Number(spec) => spec
                .default
                .and_then(serde_json::Number::from_f64)
                .map(Into::into),
            Self::Boolean(spec) => spec.default.map(Into::into),
            Self::String(spec) => spec.default.clone().map(Into::into),
            Self::Enum(spec) => spec.default.clone().map(Into::into),
            Self::File(_) => None,
        }
    }

    pub fn validate_value(&self, name: &str, value: &serde_json::Value) -> Vec<ValidationIssue> {
        match self {
            Self::Integer(spec) => match value.as_i64() {
                Some(value) => validate_numeric_value(name, value, spec),
                None => vec![issue(name, "must be an integer")],
            },
            Self::Number(spec) => match value.as_f64() {
                Some(value) if value.is_finite() => validate_numeric_value(name, value, spec),
                _ => vec![issue(name, "must be a finite number")],
            },
            Self::Boolean(_) if !value.is_boolean() => vec![issue(name, "must be a boolean")],
            Self::String(_) if !value.is_string() => vec![issue(name, "must be a string")],
            Self::Enum(spec)
                if !value
                    .as_str()
                    .is_some_and(|s| spec.options.iter().any(|option| option == s)) =>
            {
                vec![issue(name, "must be one of the allowed options")]
            }
            Self::File(_) if !value.as_str().is_some_and(crate::paths::is_safe_relative) => {
                vec![issue(name, "must be a safe relative file path")]
            }
            _ => Vec::new(),
        }
    }

    pub fn is_required(&self) -> bool {
        match self {
            Self::Integer(spec) => is_required_numeric(spec),
            Self::Number(spec) => is_required_numeric(spec),
            Self::Boolean(spec) => spec.required.unwrap_or(spec.default.is_none()),
            Self::String(spec) => spec.required.unwrap_or(spec.default.is_none()),
            Self::Enum(spec) => spec.required.unwrap_or(spec.default.is_none()),
            Self::File(spec) => spec.required.unwrap_or(true),
        }
    }
}

fn issue(name: &str, message: impl Into<String>) -> ValidationIssue {
    ValidationIssue {
        field: format!("parameters.{name}"),
        message: message.into(),
    }
}

fn is_required_numeric<T>(spec: &NumericSpec<T>) -> bool {
    spec.required.unwrap_or(spec.default.is_none())
}

fn validate_numeric_value<T: Copy + PartialOrd>(
    name: &str,
    value: T,
    spec: &NumericSpec<T>,
) -> Vec<ValidationIssue> {
    let invalid = spec.minimum.is_some_and(|min| value < min)
        || spec.maximum.is_some_and(|max| value > max)
        || spec.exclusive_minimum.is_some_and(|min| value <= min)
        || spec.exclusive_maximum.is_some_and(|max| value >= max);
    if invalid {
        vec![issue(name, "value is outside the allowed range")]
    } else {
        Vec::new()
    }
}

fn validate_numeric<T>(name: &str, spec: &NumericSpec<T>) -> Vec<ValidationIssue>
where
    T: Copy + PartialOrd + std::fmt::Display,
{
    let mut issues = Vec::new();
    if spec.minimum.is_some() && spec.exclusive_minimum.is_some() {
        issues.push(issue(name, "use either minimum or exclusive_minimum"));
    }
    if spec.maximum.is_some() && spec.exclusive_maximum.is_some() {
        issues.push(issue(name, "use either maximum or exclusive_maximum"));
    }
    let lower = spec.minimum.or(spec.exclusive_minimum);
    let upper = spec.maximum.or(spec.exclusive_maximum);
    if let (Some(min), Some(max)) = (lower, upper) {
        if min > max
            || (min == max
                && (spec.exclusive_minimum.is_some() || spec.exclusive_maximum.is_some()))
        {
            issues.push(issue(name, "numeric bounds describe an empty range"));
        }
    }
    if let Some(default) = spec.default {
        if let Some(min) = spec.minimum {
            if default < min {
                issues.push(issue(name, "default is below minimum"));
            }
        }
        if let Some(max) = spec.maximum {
            if default > max {
                issues.push(issue(name, "default is above maximum"));
            }
        }
        if let Some(min) = spec.exclusive_minimum {
            if default <= min {
                issues.push(issue(name, "default must be above exclusive_minimum"));
            }
        }
        if let Some(max) = spec.exclusive_maximum {
            if default >= max {
                issues.push(issue(name, "default must be below exclusive_maximum"));
            }
        }
    }
    if let Some(unit) = &spec.unit {
        if unit.trim().is_empty() {
            issues.push(issue(name, "unit must not be empty when provided"));
        }
    }
    issues
}
