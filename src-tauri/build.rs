fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let service = root.join("services/heron-network");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").expect("target operating system");
    let name = if target_os == "windows" {
        "heron-network.exe"
    } else {
        "heron-network"
    };
    println!("cargo:rustc-env=HERON_NETWORK_SIDECAR={name}");
    let executable = root.join(".tools").join(name);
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
