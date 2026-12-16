use serde::Deserialize;
use std::process::Command;

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    kind: Option<String>,
}

#[test]
fn reusable_crates_keep_desktop_and_peer_dependencies_out() {
    // Cargo resolves renamed, inherited and platform-specific declarations.
    let output = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "metadata",
            "--format-version=1",
            "--no-deps",
            "--locked",
            "--offline",
        ])
        .output()
        .expect("read workspace dependencies with cargo metadata");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let workspace: Metadata = serde_json::from_slice(&output.stdout).unwrap();
    let shared = ["heron-domain", "heron-process"];
    let member = |name: &str| workspace.packages.iter().any(|p| p.name == name);
    assert!(shared.iter().all(|name| member(name)) && member("heron-desktop"));
    for package in &workspace.packages {
        let from = package.name.as_str();
        if from == "heron-desktop" {
            continue;
        }
        for dep in &package.dependencies {
            if dep.kind.as_deref() == Some("dev") {
                continue;
            }
            let to = dep.name.as_str();
            let desktop = to == "tauri" || to.starts_with("tauri-");
            let peer = member(to) && (shared.contains(&from) || !shared.contains(&to));
            assert!(
                !desktop && !peer,
                "{from} -> {to}: compose services in src-tauri. Keep shared models in heron-domain and process primitives in heron-process. See docs/architecture.md."
            );
        }
    }
}
