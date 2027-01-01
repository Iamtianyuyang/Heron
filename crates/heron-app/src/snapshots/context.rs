use super::restore::*;
use super::*;

impl SnapshotContext {
    pub fn new(root: &Path, data_dir: &Path, generation: u64) -> Result<Self, AppError> {
        let root = fs::canonicalize(root)
            .map_err(|error| AppError::Io(format!("cannot resolve project root: {error}")))?;
        if !root.is_dir() {
            return Err(AppError::Validation(format!(
                "项目路径不是目录：{}",
                root.display()
            )));
        }
        let data_dir = fs::canonicalize(data_dir)
            .map_err(|error| AppError::Io(format!("cannot resolve data directory: {error}")))?;
        if !data_dir.is_dir() {
            return Err(AppError::Validation(format!(
                "数据目录不是目录：{}",
                data_dir.display()
            )));
        }
        Ok(Self {
            root,
            data_dir,
            generation,
        })
    }

    pub fn from_session(session: &ProjectSession) -> Result<Self, AppError> {
        Self::new(session.root(), session.data_dir(), session.generation())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn accept_generation(&self, current_generation: u64) -> Result<(), AppError> {
        heron_domain::accept_generation(self.generation, current_generation)
    }

    /// Computes the immutable snapshot identity and file map without storing it.
    pub fn preview(&self, current_generation: u64) -> Result<ProjectSnapshot, AppError> {
        self.capture(current_generation, true)
    }

    /// Stores a complete checkpoint in the project's local snapshot database.
    pub fn capture(
        &self,
        current_generation: u64,
        preview_only: bool,
    ) -> Result<ProjectSnapshot, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root()?;
        let before = project_git_state(&root);
        let stored = if preview_only {
            snapshot::project_inventory(&root, &self.data_dir)
        } else {
            snapshot::capture(&root, &self.data_dir)
        }
        .map_err(AppError::Validation)?;
        let after = project_git_state(&root);
        if before != after {
            return Err(AppError::Validation(
                "保存过程中 Git 状态已变化，请重新核对。".to_string(),
            ));
        }
        Ok(project_snapshot(stored, before))
    }

    pub fn read_snapshot_text(
        &self,
        current_generation: u64,
        id: &str,
        path: &str,
    ) -> Result<String, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root()?;
        snapshot::read_text(&root, &self.data_dir, id, path).map_err(AppError::Validation)
    }

    /// Compares the current project against an earlier immutable snapshot.
    pub fn compare(
        &self,
        current_generation: u64,
        base: &ProjectSnapshot,
    ) -> Result<SnapshotDiff, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root()?;
        let manifest = load_project_manifest(&root)?;
        let current = self.preview(current_generation)?;
        let paths = base
            .files
            .keys()
            .chain(current.files.keys())
            .cloned()
            .collect::<BTreeSet<_>>();
        let mut changes = Vec::new();
        for path in paths {
            let before = base.files.get(&path);
            let after = current.files.get(&path);
            if before == after || path.eq_ignore_ascii_case(heron_domain::LINKS_PATH) {
                continue;
            }
            let kind = match (before, after) {
                (Some(_), Some(_)) => SnapshotChangeKind::Changed,
                (Some(_), None) => SnapshotChangeKind::OnlyInSnapshot,
                (None, Some(_)) => SnapshotChangeKind::AddedLater,
                (None, None) => continue,
            };
            let eligible =
                before.is_some() && after.is_some() && is_rollback_source(&manifest, &path);
            changes.push(SnapshotChange {
                preview_available: is_editable_text(&path),
                path,
                kind,
                eligible,
            });
        }
        changes.sort_by(|left, right| {
            right
                .eligible
                .cmp(&left.eligible)
                .then_with(|| left.path.cmp(&right.path))
        });
        Ok(SnapshotDiff {
            records_changed: base.records.is_some() && base.records != current.records,
            current,
            changes,
        })
    }

    /// Returns the current disk text and the snapshot text for one changed file.
    pub fn read_pair(
        &self,
        current_generation: u64,
        base: &ProjectSnapshot,
        current: &ProjectSnapshot,
        path: &str,
    ) -> Result<SnapshotPair, AppError> {
        self.accept_generation(current_generation)?;
        if !is_editable_text(path) {
            return Err(AppError::Validation("当前文件不支持差异预览。".to_string()));
        }
        let current_hash = current
            .files
            .get(path)
            .ok_or_else(|| AppError::Validation("当前文件不支持差异预览。".to_string()))?;
        let base_hash = base
            .files
            .get(path)
            .ok_or_else(|| AppError::Validation("当前文件不支持差异预览。".to_string()))?;
        let root = self.current_root()?;
        let current_bytes = read_regular_bytes(&root, path, MAX_SNAPSHOT_RESTORE_BYTES)?;
        if sha256_hex(&current_bytes) != *current_hash {
            return Err(AppError::Validation(format!(
                "{path} 已变化，请重新核对磁盘。"
            )));
        }
        let base_bytes = snapshot::read_file_bytes(
            &root,
            &self.data_dir,
            &base.id,
            path,
            MAX_SNAPSHOT_RESTORE_BYTES,
        )
        .map_err(AppError::Validation)?;
        if sha256_hex(&base_bytes) != *base_hash {
            return Err(AppError::Validation(format!(
                "{path} 已变化，请重新核对磁盘。"
            )));
        }
        let current = decode_restorable_text(&current_bytes, path)?;
        let snapshot = decode_restorable_text(&base_bytes, path)?;
        Ok(SnapshotPair {
            path: path.to_string(),
            current,
            snapshot,
        })
    }

    /// Restores selected changed source files from the base snapshot.
    ///
    /// All selected files are preflighted and their current state is captured
    /// as a safety snapshot before the first replacement. A later failure
    /// compensates files already written when they still contain our bytes.
    pub fn restore_selected(
        &self,
        current_generation: u64,
        base: &ProjectSnapshot,
        current: &ProjectSnapshot,
        selected: &[String],
        blocked_drafts: &[String],
    ) -> Result<SnapshotRestore, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root()?;
        let manifest = load_project_manifest(&root)?;
        validate_selection(selected, blocked_drafts)?;
        let latest = self.preview(current_generation)?;
        for path in selected {
            let Some(base_hash) = base.files.get(path) else {
                return Err(AppError::Validation(
                    "只能选择已保存且仍在项目中的源码。".to_string(),
                ));
            };
            let Some(current_hash) = current.files.get(path) else {
                return Err(AppError::Validation(
                    "只能选择已保存且仍在项目中的源码。".to_string(),
                ));
            };
            if latest.files.get(path) != Some(current_hash)
                || current_hash == base_hash
                || !is_rollback_source(&manifest, path)
            {
                return Err(AppError::Validation(format!(
                    "{path} 已变化或不是可回退源码，请重新核对整组。"
                )));
            }
        }

        let safety = self.capture(current_generation, false)?;
        let mut plans = Vec::with_capacity(selected.len());
        for path in selected {
            let (target, metadata) = resolve_regular_file(&root, path)?;
            let before = read_regular_bytes(&root, path, MAX_SNAPSHOT_RESTORE_BYTES)?;
            let Some(current_hash) = current.files.get(path) else {
                return Err(AppError::Validation(
                    "只能选择已保存且仍在项目中的源码。".to_string(),
                ));
            };
            if sha256_hex(&before) != *current_hash {
                return Err(AppError::Validation(format!(
                    "{path} 已变化，请重新核对磁盘。"
                )));
            }
            let after = snapshot::read_file_bytes(
                &root,
                &self.data_dir,
                &base.id,
                path,
                MAX_SNAPSHOT_RESTORE_BYTES,
            )
            .map_err(AppError::Validation)?;
            let Some(base_hash) = base.files.get(path) else {
                return Err(AppError::Validation(
                    "只能选择已保存且仍在项目中的源码。".to_string(),
                ));
            };
            if sha256_hex(&after) != *base_hash {
                return Err(AppError::Validation(format!(
                    "{path} 已变化，请重新核对磁盘。"
                )));
            }
            decode_restorable_text(&before, path)?;
            decode_restorable_text(&after, path)?;
            plans.push(RestorePlan {
                path: path.clone(),
                target,
                before,
                after,
                permissions: metadata.permissions(),
                temp: None,
            });
        }

        for index in 0..plans.len() {
            let parent = plans[index]
                .target
                .parent()
                .ok_or_else(|| AppError::Io("目标文件没有父目录".to_string()))?;
            match write_temp_file(parent, &plans[index].after, Some(&plans[index].permissions)) {
                Ok(temp) => plans[index].temp = Some(temp),
                Err(error) => {
                    cleanup_temps(&plans);
                    return Err(error);
                }
            }
        }

        if let Err(error) = revalidate_plans(&root, &plans, false) {
            cleanup_temps(&plans);
            return Err(error);
        }

        let mut done = Vec::new();
        for index in 0..plans.len() {
            let plan = &plans[index];
            if let Err(error) = revalidate_single(&root, plan, false) {
                cleanup_remaining_temps(&plans, index);
                compensate(&root, &plans, &done, &safety.id)?;
                return Err(error);
            }
            let temp = plan.temp.as_ref().expect("restore temp was created");
            if let Err(error) = rename_with_retry(temp, &plan.target) {
                cleanup_remaining_temps(&plans, index);
                compensate(&root, &plans, &done, &safety.id)?;
                return Err(AppError::Io(format!(
                    "无法替换目标文件 {}：{error}",
                    plan.path
                )));
            }
            done.push(index);
        }

        Ok(SnapshotRestore {
            safety_snapshot_id: safety.id,
            restored: selected.to_vec(),
        })
    }

    /// Creates an independent project copy from a stored snapshot.
    ///
    /// With no explicit parent, the copy goes under `<data_dir>/research-copies`.
    pub fn fork(
        &self,
        current_generation: u64,
        id: &str,
        name: &str,
        parent: Option<&Path>,
    ) -> Result<PathBuf, AppError> {
        self.accept_generation(current_generation)?;
        let root = self.current_root()?;
        let name = name.trim();
        if name.is_empty() {
            return Err(AppError::Validation(
                "请填写 1 到 80 字的有效目录名。".to_string(),
            ));
        }
        let parent = match parent {
            Some(parent) => fs::canonicalize(parent)
                .map_err(|error| AppError::Io(format!("无法解析副本父目录：{error}")))?,
            None => local_copy_parent(&self.data_dir)?,
        };
        let path = snapshot::fork(&root, &self.data_dir, id, &parent, name)
            .map_err(AppError::Validation)?;
        Ok(path)
    }

    pub(crate) fn current_root(&self) -> Result<PathBuf, AppError> {
        let root = fs::canonicalize(&self.root)
            .map_err(|error| AppError::Io(format!("无法解析项目目录：{error}")))?;
        if root != self.root || !root.is_dir() {
            return Err(AppError::Validation(
                "项目目录已发生变化，请重新打开项目。".to_string(),
            ));
        }
        Ok(root)
    }
}
