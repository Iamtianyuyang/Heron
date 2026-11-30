use std::path::{Path, PathBuf};

/// File name of the bundled network sidecar for a target operating system.
pub(crate) fn file_name(target_os: &str) -> &'static str {
    if target_os == "windows" {
        "heron-network.exe"
    } else {
        "heron-network"
    }
}

/// Repository `.tools` path used by debug builds.
pub(crate) fn debug_path(manifest_dir: &Path, target_os: &str) -> PathBuf {
    manifest_dir.join("../.tools").join(file_name(target_os))
}

/// Bundled resource-directory path used by release builds.
pub(crate) fn resource_path(resource_dir: &Path, target_os: &str) -> PathBuf {
    resource_dir.join(file_name(target_os))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Name the build script chose for the platform being compiled.
    const BUILT_NAME: &str = env!("HERON_NETWORK_SIDECAR");

    #[test]
    fn names_the_sidecar_per_platform() {
        assert_eq!(file_name("windows"), "heron-network.exe");
        assert_eq!(file_name("linux"), "heron-network");
        assert_eq!(file_name("macos"), "heron-network");
    }

    #[test]
    fn resolves_debug_paths_per_platform() {
        let manifest = Path::new("repo").join("src-tauri");
        assert_eq!(
            debug_path(&manifest, "windows"),
            manifest.join("../.tools/heron-network.exe")
        );
        assert_eq!(
            debug_path(&manifest, "linux"),
            manifest.join("../.tools/heron-network")
        );
    }

    #[test]
    fn resolves_resource_paths_per_platform() {
        let resources = Path::new("app").join("resources");
        assert_eq!(
            resource_path(&resources, "windows"),
            resources.join("heron-network.exe")
        );
        assert_eq!(
            resource_path(&resources, "linux"),
            resources.join("heron-network")
        );
    }

    #[test]
    fn build_script_names_the_sidecar_for_the_compiled_target() {
        assert_eq!(BUILT_NAME, file_name(std::env::consts::OS));
    }
}
