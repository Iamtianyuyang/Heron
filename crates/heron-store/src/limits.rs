#[derive(Debug, Clone, Copy)]
pub(super) struct Limits {
    pub(super) noun: &'static str,
    pub(super) max_directory_depth: usize,
    pub(super) max_discovered_files: usize,
    pub(super) max_discovered_directories: usize,
    pub(super) max_file_bytes: u64,
    pub(super) max_total_bytes: u64,
}

impl Limits {
    /// Plugin revisions key the symbol cache, so their budget stays strict.
    pub(super) fn plugins() -> Self {
        Self {
            noun: "plugin",
            max_directory_depth: 64,
            max_discovered_files: 8_192,
            max_discovered_directories: 8_192,
            max_file_bytes: 2 * 1024 * 1024,
            max_total_bytes: 64 * 1024 * 1024,
        }
    }

    /// Project roots can hold datasets and build output; the budget is larger
    /// but still bounds the walk and the bytes read before a run starts.
    pub(super) fn projects() -> Self {
        Self {
            noun: "project",
            max_directory_depth: 64,
            max_discovered_files: 65_536,
            max_discovered_directories: 65_536,
            max_file_bytes: 256 * 1024 * 1024,
            max_total_bytes: 2 * 1024 * 1024 * 1024,
        }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self::plugins()
    }
}

pub(super) fn limit_label(limit: u64) -> String {
    if limit.is_multiple_of(1024 * 1024) {
        format!("{} MiB", limit / (1024 * 1024))
    } else if limit.is_multiple_of(1024) {
        format!("{} KiB", limit / 1024)
    } else {
        format!("{limit} bytes")
    }
}
