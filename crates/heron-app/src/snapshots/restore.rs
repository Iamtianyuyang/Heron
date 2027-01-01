use super::*;

pub(super) struct RestorePlan {
    pub(super) path: String,
    pub(super) target: PathBuf,
    pub(super) before: Vec<u8>,
    pub(super) after: Vec<u8>,
    pub(super) permissions: fs::Permissions,
    pub(super) temp: Option<PathBuf>,
}

pub(crate) fn project_snapshot(stored: Snapshot, git: Option<ProjectGitState>) -> ProjectSnapshot {
    let git = git.unwrap_or(ProjectGitState {
        branch: None,
        revision: None,
        dirty: false,
    });
    ProjectSnapshot {
        id: stored.id,
        records: stored.records,
        files: stored.files,
        bytes: stored.total,
        branch: git.branch,
        revision: git.revision,
        dirty: git.dirty,
    }
}

pub(super) fn validate_selection(
    selected: &[String],
    blocked_drafts: &[String],
) -> Result<(), AppError> {
    if selected.is_empty() {
        return Err(AppError::Validation(
            "只能选择已保存且仍在项目中的源码。".to_string(),
        ));
    }
    let mut seen = BTreeSet::new();
    let drafts = blocked_drafts
        .iter()
        .map(|path| path.to_lowercase())
        .collect::<BTreeSet<_>>();
    for path in selected {
        if !seen.insert(path.to_lowercase()) {
            return Err(AppError::Validation(
                "每个文件只能在一组中写入一次。".to_string(),
            ));
        }
        if drafts.contains(&path.to_lowercase()) {
            return Err(AppError::Validation(format!(
                "{path} 有未保存的草稿，请先处理后再回退。"
            )));
        }
    }
    Ok(())
}

pub(crate) fn load_project_manifest(root: &Path) -> Result<ProjectManifest, AppError> {
    let path = root.join("project.yaml");
    let metadata = fs::symlink_metadata(&path)
        .map_err(|error| AppError::Io(format!("cannot read project.yaml: {error}")))?;
    if is_link_or_reparse(&metadata) || !metadata.is_file() {
        return Err(AppError::Validation(
            "project.yaml 不是普通文件。".to_string(),
        ));
    }
    if metadata.len() > MAX_PROJECT_MANIFEST_BYTES {
        return Err(AppError::Validation(
            "project.yaml 超过 64 KiB。".to_string(),
        ));
    }
    let file = File::open(&path)
        .map_err(|error| AppError::Io(format!("cannot open project.yaml: {error}")))?;
    if file_link_count(&file) != Some(1) {
        return Err(AppError::Validation(
            "project.yaml 不能是硬链接。".to_string(),
        ));
    }
    let bytes = read_at_most(file, MAX_PROJECT_MANIFEST_BYTES as usize)
        .map_err(|error| AppError::Io(format!("cannot read project.yaml: {error}")))?;
    if bytes.len() as u64 > MAX_PROJECT_MANIFEST_BYTES {
        return Err(AppError::Validation(
            "project.yaml 超过 64 KiB。".to_string(),
        ));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| AppError::Validation("project.yaml 不是 UTF-8 文本。".to_string()))?;
    parse_project_manifest(&text).map_err(AppError::Validation)
}

pub(super) fn normalized_code_roots(manifest: &ProjectManifest) -> Vec<String> {
    let mut roots = manifest
        .code_roots
        .iter()
        .map(|root| {
            root.trim_start_matches("./")
                .trim_end_matches('/')
                .to_string()
        })
        .filter(|root| !root.is_empty())
        .collect::<Vec<_>>();
    if roots.is_empty() {
        roots.push("code".to_string());
    }
    roots
}

pub(super) fn is_code_path(manifest: &ProjectManifest, path: &str) -> bool {
    normalized_code_roots(manifest)
        .iter()
        .any(|root| path == root || path.starts_with(&format!("{root}/")))
}

pub(super) fn extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default()
}

pub(super) fn is_editable_text(path: &str) -> bool {
    if BINARY_EXTENSIONS.contains(&extension(path).as_str()) {
        return false;
    }
    if path.to_ascii_lowercase().starts_with("experiments/")
        || path.eq_ignore_ascii_case("project.yaml")
        || path.eq_ignore_ascii_case("theory/links.yaml")
        || path.eq_ignore_ascii_case("theory/links.yml")
    {
        return false;
    }
    !path.split('/').any(|part| {
        let lower = part.to_ascii_lowercase();
        lower == "project.yaml"
            || lower == ".git"
            || lower == ".heron"
            || lower == ".heron-ref"
            || lower == ".heron.lock"
            || lower.starts_with(".heron-")
    })
}

pub(super) fn is_rollback_source(manifest: &ProjectManifest, path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    is_code_path(manifest, path)
        && is_editable_text(path)
        && extension(path) != "md"
        && extension(path) != "markdown"
        && extension(path) != "pdf"
        && !["theory/", "papers/", "docs/", "notes/"]
            .iter()
            .any(|prefix| lower.starts_with(prefix))
        && ALLOWED_SOURCE_EXTENSIONS.contains(&extension(path).as_str())
        && decode_relative_path(path).is_some()
}

pub(super) fn decode_restorable_text(bytes: &[u8], path: &str) -> Result<String, AppError> {
    if bytes.contains(&0) {
        return Err(AppError::Validation(format!(
            "只能回退 UTF-8 文本源码：{path}"
        )));
    }
    String::from_utf8(bytes.to_vec())
        .map_err(|_| AppError::Validation(format!("只能回退 UTF-8 文本源码：{path}")))
}

pub(super) fn write_temp_file(
    parent: &Path,
    bytes: &[u8],
    permissions: Option<&fs::Permissions>,
) -> Result<PathBuf, AppError> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or_default();
    for _ in 0..64 {
        let sequence = NEXT_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let path = parent.join(format!(
            ".heron-snapshot-{}-{millis}-{sequence}.tmp",
            std::process::id()
        ));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(AppError::Io(format!("无法创建快照临时文件：{error}")));
            }
        };
        let result = file.write_all(bytes).and_then(|_| file.sync_all());
        drop(file);
        if let Err(error) = result {
            let _ = fs::remove_file(&path);
            return Err(AppError::Io(format!("无法写入快照临时文件：{error}")));
        }
        #[cfg(unix)]
        if let Some(permissions) = permissions {
            if let Err(error) = fs::set_permissions(&path, permissions.clone()) {
                let _ = fs::remove_file(&path);
                return Err(AppError::Io(format!("无法保留目标文件权限：{error}")));
            }
        }
        #[cfg(not(unix))]
        let _ = permissions;
        return Ok(path);
    }
    Err(AppError::Io("无法创建唯一的快照临时文件。".to_string()))
}

pub(super) fn revalidate_plans(
    root: &Path,
    plans: &[RestorePlan],
    after: bool,
) -> Result<(), AppError> {
    for plan in plans {
        revalidate_single(root, plan, after)?;
    }
    Ok(())
}

pub(super) fn revalidate_single(
    root: &Path,
    plan: &RestorePlan,
    after: bool,
) -> Result<(), AppError> {
    let expected = if after { &plan.after } else { &plan.before };
    let current = read_regular_bytes(root, &plan.path, MAX_SNAPSHOT_RESTORE_BYTES)?;
    if current != *expected {
        return Err(AppError::Validation(format!(
            "{} 已变化，请重新核对整组。",
            plan.path
        )));
    }
    Ok(())
}

pub(super) fn cleanup_temps(plans: &[RestorePlan]) {
    for plan in plans {
        if let Some(temp) = &plan.temp {
            let _ = fs::remove_file(temp);
        }
    }
}

pub(super) fn cleanup_remaining_temps(plans: &[RestorePlan], completed_before: usize) {
    for plan in plans.iter().skip(completed_before) {
        if let Some(temp) = &plan.temp {
            let _ = fs::remove_file(temp);
        }
    }
}

pub(super) fn compensate(
    root: &Path,
    plans: &[RestorePlan],
    done: &[usize],
    safety_snapshot_id: &str,
) -> Result<(), AppError> {
    let mut uncertain = Vec::new();
    for &index in done.iter().rev() {
        let plan = &plans[index];
        let restored = (|| -> Result<(), AppError> {
            let current = read_regular_bytes(root, &plan.path, MAX_SNAPSHOT_RESTORE_BYTES)?;
            if current != plan.after {
                return Err(AppError::Validation("外部修改已改变文件".to_string()));
            }
            let parent = plan
                .target
                .parent()
                .ok_or_else(|| AppError::Io("目标文件没有父目录".to_string()))?;
            let temp = write_temp_file(parent, &plan.before, Some(&plan.permissions))?;
            let result = rename_with_retry(&temp, &plan.target);
            if result.is_err() {
                let _ = fs::remove_file(&temp);
            }
            result.map_err(|error| AppError::Io(format!("无法补偿 {}：{error}", plan.path)))
        })();
        if restored.is_err() {
            uncertain.push(plan.path.clone());
        }
    }
    if uncertain.is_empty() {
        Ok(())
    } else {
        Err(AppError::Validation(format!(
            "整组写入中断。以下文件已变化，无法自动回退：{}。请用安全快照 {safety_snapshot_id} 逐一核对。",
            uncertain.join("、")
        )))
    }
}

pub(super) fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut last = None;
    for attempt in 0..3 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) => {
                last = Some(error);
                if attempt < 2 {
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
        }
    }
    Err(last.expect("rename attempted at least once"))
}

pub(crate) fn local_copy_parent(data: &Path) -> Result<PathBuf, AppError> {
    let data = fs::canonicalize(data)
        .map_err(|error| AppError::Io(format!("无法解析数据目录：{error}")))?;
    let parent = data.join(LOCAL_COPY_DIR);
    match fs::create_dir(&parent) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(AppError::Io(format!("无法创建本机副本目录：{error}"))),
    }
    let metadata = fs::symlink_metadata(&parent)
        .map_err(|error| AppError::Io(format!("无法检查本机副本目录：{error}")))?;
    if is_link_or_reparse(&metadata) || !metadata.is_dir() {
        return Err(AppError::Validation(
            "本机副本目录不可用，请手动选择位置。".to_string(),
        ));
    }
    let canonical = fs::canonicalize(&parent)
        .map_err(|error| AppError::Io(format!("无法解析本机副本目录：{error}")))?;
    if canonical != parent {
        return Err(AppError::Validation(
            "本机副本目录不可用，请手动选择位置。".to_string(),
        ));
    }
    Ok(canonical)
}
