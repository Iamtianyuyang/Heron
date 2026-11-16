use serde::Deserialize;

pub const PROJECT_DIRS: [&str; 6] = [
    "code",
    "papers",
    "theory",
    "experiments",
    "research",
    "data",
];

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProjectManifest {
    pub schema_version: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
}

pub fn parse_project_manifest(text: &str) -> Result<ProjectManifest, String> {
    let manifest: ProjectManifest =
        serde_norway::from_str(text).map_err(|error| format!("invalid project.yaml: {error}"))?;
    if manifest.schema_version.trim().is_empty() {
        return Err("project.yaml: schema_version must not be empty".to_string());
    }
    if manifest.name.trim().is_empty() {
        return Err("project.yaml: name must not be empty".to_string());
    }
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
    fn rejects_missing_identity() {
        assert!(parse_project_manifest("schema_version: \"0.1\"\nname: \"  \"\n").is_err());
        assert!(parse_project_manifest("name: Demo\n").is_err());
        assert!(parse_project_manifest("schema_version: [\n").is_err());
    }
}
