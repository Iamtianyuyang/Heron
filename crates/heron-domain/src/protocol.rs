use serde::{Deserialize, Serialize};

use crate::manifest::ValidationIssue;
use crate::paths::is_safe_relative;

pub const PROTOCOL_SCHEMA_VERSION: &str = "0.1";

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RunConfig {
    pub schema_version: String,
    pub parameters: serde_json::Map<String, serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResultManifest {
    #[serde(default)]
    pub metrics: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    pub artifacts: Vec<ArtifactRef>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactRef {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct EventLine {
    pub seq: u64,
    pub ts: f64,
    #[serde(rename = "type")]
    pub event_type: EventType,
    #[serde(default)]
    pub progress: Option<f64>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EventType {
    Progress,
    Message,
    Warning,
    Error,
}

impl ResultManifest {
    pub fn validate_outputs(
        &self,
        expected: &[crate::manifest::OutputSpec],
    ) -> Vec<ValidationIssue> {
        let mut issues = self.validate();
        for output in expected {
            match self
                .artifacts
                .iter()
                .find(|artifact| artifact.name == output.name)
            {
                None => issues.push(ValidationIssue {
                    field: format!("artifacts.{}", output.name),
                    message: "required output is missing".to_string(),
                }),
                Some(artifact)
                    if !std::path::Path::new(&artifact.path)
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case(&output.format)) =>
                {
                    issues.push(ValidationIssue {
                        field: format!("artifacts.{}", output.name),
                        message: "file extension does not match declared format".to_string(),
                    });
                }
                _ => {}
            }
        }
        for artifact in &self.artifacts {
            if !expected.iter().any(|output| output.name == artifact.name) {
                issues.push(ValidationIssue {
                    field: format!("artifacts.{}", artifact.name),
                    message: "output was not declared".to_string(),
                });
            }
        }
        issues
    }

    pub fn validate(&self) -> Vec<ValidationIssue> {
        let mut issues = Vec::new();
        let mut names = std::collections::HashSet::new();
        for (index, artifact) in self.artifacts.iter().enumerate() {
            if artifact.name.trim().is_empty() {
                issues.push(ValidationIssue {
                    field: format!("artifacts[{index}].name"),
                    message: "must not be empty".to_string(),
                });
            } else if !names.insert(artifact.name.as_str()) {
                issues.push(ValidationIssue {
                    field: format!("artifacts[{index}].name"),
                    message: "duplicate artifact name".to_string(),
                });
            }
            if !is_safe_relative(&artifact.path) {
                issues.push(ValidationIssue {
                    field: format!("artifacts[{index}].path"),
                    message: "must be a safe relative path".to_string(),
                });
            }
        }
        issues
    }
}

pub fn validate_event_sequence(events: &[EventLine]) -> Result<(), String> {
    if let Some(first) = events.first() {
        if first.seq != 0 {
            return Err("event 0 must start at sequence number 0".to_string());
        }
    }
    for (index, event) in events.iter().enumerate() {
        if !event.is_valid() {
            return Err(format!("event {index} has invalid fields"));
        }
        if index > 0 && events[index - 1].seq.checked_add(1) != Some(event.seq) {
            return Err(format!(
                "event {index} has a non-contiguous sequence number"
            ));
        }
    }
    Ok(())
}

impl EventLine {
    pub fn is_valid(&self) -> bool {
        self.ts.is_finite()
            && self
                .progress
                .is_none_or(|value| value.is_finite() && (0.0..=1.0).contains(&value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_declared_outputs() {
        let expected = vec![crate::manifest::OutputSpec {
            name: "wavefield".into(),
            format: "npz".into(),
        }];
        let mut result = ResultManifest {
            metrics: Default::default(),
            artifacts: vec![ArtifactRef {
                name: "wavefield".into(),
                path: "artifacts/wave.npz".into(),
            }],
        };
        assert!(result.validate_outputs(&expected).is_empty());
        result.artifacts[0].path = "../wave.png".into();
        assert_eq!(result.validate_outputs(&expected).len(), 2);
        result.artifacts.clear();
        assert!(!result.validate_outputs(&expected).is_empty());
    }

    #[test]
    fn matches_artifact_extensions_without_case() {
        let expected = vec![crate::manifest::OutputSpec {
            name: "figure".into(),
            format: "png".into(),
        }];
        let result = ResultManifest {
            metrics: Default::default(),
            artifacts: vec![ArtifactRef {
                name: "figure".into(),
                path: "artifacts/Figure.PNG".into(),
            }],
        };
        assert!(result.validate_outputs(&expected).is_empty());
        let result = ResultManifest {
            artifacts: vec![ArtifactRef {
                name: "figure".into(),
                path: "artifacts/Figure.gif".into(),
            }],
            ..result
        };
        assert_eq!(result.validate_outputs(&expected).len(), 1);
    }

    #[test]
    fn rejects_invalid_progress_and_sequence_gaps() {
        let mut event = EventLine {
            seq: 0,
            ts: 1.0,
            event_type: EventType::Progress,
            progress: Some(0.5),
            message: None,
        };
        assert!(validate_event_sequence(&[]).is_ok());
        assert!(validate_event_sequence(&[
            event.clone(),
            EventLine {
                seq: 1,
                ..event.clone()
            }
        ])
        .is_ok());
        assert!(validate_event_sequence(&[
            event.clone(),
            EventLine {
                seq: 2,
                ..event.clone()
            }
        ])
        .is_err());
        assert!(
            validate_event_sequence(&[EventLine {
                seq: 3,
                ..event.clone()
            }])
            .is_err(),
            "a non-empty events file must start at sequence number 0"
        );
        event.progress = Some(1.1);
        assert!(validate_event_sequence(&[event]).is_err());
    }
}
