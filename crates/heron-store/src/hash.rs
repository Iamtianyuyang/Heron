use super::limits::*;
use super::*;

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}

/// Hash the content of a plugin tree with the strict plugin budget.
///
/// The walk is bounded to 64 directory levels, 8,192 discovered files, and
/// 8,192 discovered directories, so an untrusted tree cannot exhaust the
/// thread stack or hold an unbounded worklist. Each file is hashed into its
/// own SHA-256 and the tree hash records the relative path, a frame tag, and
/// that digest, so different trees keep different revisions. A file that
/// cannot be resolved or read, or that is larger than 2 MiB, contributes its
/// path and a skip tag instead of failing the whole tree; exceeding the
/// 64 MiB total content cap fails with one error naming the limit.
pub fn content_hash(plugin_root: &Path) -> Result<String, String> {
    content_hash_with(plugin_root, Limits::plugins())
}

const FILE_HASHED: u8 = 1;
const FILE_UNREADABLE: u8 = 2;
const FILE_TOO_LARGE: u8 = 3;

pub(super) struct HashFile {
    pub(super) path: PathBuf,
    pub(super) relative: String,
    pub(super) resolvable: bool,
}

pub(super) fn content_hash_with(plugin_root: &Path, limits: Limits) -> Result<String, String> {
    let root = plugin_root
        .canonicalize()
        .map_err(|error| error.to_string())?;
    let mut files = Vec::new();
    collect_files(&root, &limits, &mut files)?;
    files.sort_by(|left, right| left.relative.cmp(&right.relative));
    let mut hasher = Sha256::new();
    // Every byte actually read counts here, including the chunk that crosses
    // the per-file cap and the prefix of a file that then fails: otherwise a
    // tree of over-cap files would be charged nothing and could read far past
    // the total budget.
    let mut inspected_bytes = 0_u64;
    for file in files {
        let mut content = Sha256::new();
        let mut file_bytes = 0_u64;
        let mut tag = FILE_UNREADABLE;
        if file.resolvable {
            if let Ok(mut handle) = fs::File::open(&file.path) {
                tag = FILE_HASHED;
                let mut buffer = [0_u8; 64 * 1024];
                loop {
                    match handle.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(read) => {
                            file_bytes += read as u64;
                            inspected_bytes += read as u64;
                            if inspected_bytes > limits.max_total_bytes {
                                return Err(format!(
                                    "{} `{}` exceeds the {} total content limit",
                                    limits.noun,
                                    root.display(),
                                    limit_label(limits.max_total_bytes)
                                ));
                            }
                            if file_bytes > limits.max_file_bytes {
                                tag = FILE_TOO_LARGE;
                                break;
                            }
                            content.update(&buffer[..read]);
                        }
                        Err(_) => {
                            tag = FILE_UNREADABLE;
                            break;
                        }
                    }
                }
            }
        }
        hasher.update(file.relative.as_bytes());
        hasher.update([0]);
        hasher.update([tag]);
        if tag == FILE_HASHED {
            hasher.update(content.finalize());
        }
    }
    Ok(format!("{:x}", hasher.finalize()))
}

pub(super) fn collect_files(
    root: &Path,
    limits: &Limits,
    files: &mut Vec<HashFile>,
) -> Result<(), String> {
    let mut stack = vec![(root.to_path_buf(), 0_usize)];
    let mut discovered_files = 0_usize;
    let mut discovered_directories = 0_usize;
    while let Some((directory, depth)) = stack.pop() {
        let entries = fs::read_dir(&directory)
            .map_err(|error| format!("cannot read `{}`: {error}", directory.display()))?;
        for entry in entries {
            let entry = entry.map_err(|error| {
                format!("cannot read an entry of `{}`: {error}", directory.display())
            })?;
            let path = entry.path();
            let file_type = entry
                .file_type()
                .map_err(|error| format!("cannot inspect `{}`: {error}", path.display()))?;
            if file_type.is_dir() {
                if heron_domain::is_runtime_dir(&entry.file_name()) {
                    continue;
                }
                if depth + 1 > limits.max_directory_depth {
                    return Err(format!(
                        "{} `{}` exceeds the {} directory depth limit",
                        limits.noun,
                        root.display(),
                        limits.max_directory_depth
                    ));
                }
                discovered_directories += 1;
                if discovered_directories > limits.max_discovered_directories {
                    return Err(format!(
                        "{} `{}` exceeds the {} discovered-directory limit",
                        limits.noun,
                        root.display(),
                        limits.max_discovered_directories
                    ));
                }
                stack.push((path, depth + 1));
            } else if file_type.is_file() {
                // The project lock is runtime state, not project content: it
                // changes every session, and on Windows its mandatory byte-range
                // lock makes it unreadable while the project is open.
                if entry.file_name().to_str() == Some(PROJECT_LOCK_FILE) {
                    continue;
                }
                discovered_files += 1;
                if discovered_files > limits.max_discovered_files {
                    return Err(format!(
                        "{} `{}` exceeds the {} discovered-file limit",
                        limits.noun,
                        root.display(),
                        limits.max_discovered_files
                    ));
                }
                // The same encoded relative path the index reports, so two
                // names that differ only in an invalid byte frame differently.
                let relative = heron_domain::relative_path(root, &path);
                // A file that cannot be resolved (deleted, locked, or a
                // dangling link) still contributes its path and a skip tag so
                // the revision stays sensitive to the file set.
                match path.canonicalize() {
                    Ok(canonical) if canonical.starts_with(root) => files.push(HashFile {
                        path: canonical,
                        relative,
                        resolvable: true,
                    }),
                    Ok(_) => {}
                    Err(_) => files.push(HashFile {
                        path,
                        relative,
                        resolvable: false,
                    }),
                }
            }
        }
    }
    Ok(())
}
