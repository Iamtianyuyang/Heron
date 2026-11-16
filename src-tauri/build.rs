fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let service = root.join("services/heron-network");
    let executable = root.join(".tools/heron-network.exe");
    println!("cargo:rerun-if-changed={}", service.display());
    std::fs::create_dir_all(executable.parent().unwrap()).expect("create tools directory");
    let status = std::process::Command::new("go")
        .current_dir(service)
        .args(["build", "-o"])
        .arg(&executable)
        .arg(".")
        .status()
        .expect("Go is required to build heron-network");
    assert!(status.success(), "failed to build heron-network");
    tauri_build::build()
}
