use serde::Deserialize;

use crate::paths::is_safe_relative;

pub const PROJECT_SCHEMA_VERSION: &str = "0.1";
pub const PROJECT_DIRS: [&str; 6] = [
    "code",
    "papers",
    "theory",
    "experiments",
    "research",
    "data",
];

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectManifest {
    pub schema_version: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    /// Directories whose files count as code. Empty means `["code"]`.
    #[serde(default)]
    pub code_roots: Vec<String>,
}

pub const MAX_CODE_ROOTS: usize = 16;

pub fn validate_code_roots(roots: &[String]) -> Result<(), String> {
    if roots.len() > MAX_CODE_ROOTS {
        return Err(format!(
            "project.yaml: code_roots supports at most {MAX_CODE_ROOTS} entries"
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for root in roots {
        let trimmed = root.trim();
        if trimmed.is_empty() || trimmed != root {
            return Err("project.yaml: code_roots entries must not be blank".to_string());
        }
        if !is_safe_relative(trimmed) || trimmed == "." || trimmed == ".." {
            return Err(format!(
                "project.yaml: code_roots entry `{trimmed}` must be a relative directory"
            ));
        }
        if !seen.insert(trimmed) {
            return Err(format!(
                "project.yaml: duplicate code_roots entry `{trimmed}`"
            ));
        }
    }
    Ok(())
}

pub fn parse_project_manifest(text: &str) -> Result<ProjectManifest, String> {
    crate::yaml_guard::reject_yaml_anchors(text, "project.yaml")?;
    let manifest: ProjectManifest =
        serde_norway::from_str(text).map_err(|error| format!("invalid project.yaml: {error}"))?;
    if manifest.schema_version != PROJECT_SCHEMA_VERSION {
        return Err(format!(
            "project.yaml: unsupported schema_version `{}`, expected `{PROJECT_SCHEMA_VERSION}`",
            manifest.schema_version
        ));
    }
    if manifest.name.trim().is_empty() {
        return Err("project.yaml: name must not be empty".to_string());
    }
    validate_code_roots(&manifest.code_roots)?;
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::parse_project_manifest;

    #[test]
    fn parses_a_research_project_manifest() {
        let manifest = parse_project_manifest(
            "schema_version: \"0.1\"\nname: DDPM 2D\ndescription: Toy diffusion.\n",
        )
        .unwrap();
        assert_eq!(manifest.name, "DDPM 2D");
        assert_eq!(manifest.description.as_deref(), Some("Toy diffusion."));
    }

    #[test]
    fn parses_code_roots() {
        let manifest = parse_project_manifest(
            "schema_version: \"0.1\"\nname: Repo\ncode_roots:\n  - src\n  - models\n",
        )
        .unwrap();
        assert_eq!(manifest.code_roots, vec!["src", "models"]);
        let manifest = parse_project_manifest("schema_version: \"0.1\"\nname: Repo\n").unwrap();
        assert!(manifest.code_roots.is_empty());
        assert!(parse_project_manifest(
            "schema_version: \"0.1\"\nname: Repo\ncode_roots:\n  - ../escape\n"
        )
        .is_err());
        assert!(parse_project_manifest(
            "schema_version: \"0.1\"\nname: Repo\ncode_roots:\n  - a\n  - a\n"
        )
        .is_err());
        assert!(parse_project_manifest(
            "schema_version: \"0.1\"\nname: Repo\ncode_roots:\n  - \"\"\n"
        )
        .is_err());
    }

    #[test]
    fn rejects_missing_or_unsupported_identity() {
        assert!(parse_project_manifest("schema_version: \"0.1\"\nname: \"  \"\n").is_err());
        assert!(parse_project_manifest("name: Demo\n").is_err());
        assert!(parse_project_manifest("schema_version: \"0.2\"\nname: Demo\n").is_err());
        assert!(parse_project_manifest("schema_version: \"0.1\"\nname: Demo\nextra: 1\n").is_err());
        assert!(parse_project_manifest("schema_version: [\n").is_err());
    }

    #[test]
    fn rejects_anchors_and_padded_schema_versions() {
        let anchored = "schema_version: &v \"0.1\"\nname: Demo\n";
        let error = parse_project_manifest(anchored).unwrap_err();
        assert!(
            error.contains("project.yaml")
                && error.contains("anchors and aliases are not supported"),
            "{error}"
        );

        let aliased = "schema_version: \"0.1\"\nname: &n Demo\ndescription: *n\n";
        let error = parse_project_manifest(aliased).unwrap_err();
        assert!(
            error.contains("anchors and aliases are not supported"),
            "{error}"
        );

        let padded = "schema_version: \" 0.1 \"\nname: Demo\n";
        let error = parse_project_manifest(padded).unwrap_err();
        assert!(error.contains("unsupported schema_version"), "{error}");
    }
}
