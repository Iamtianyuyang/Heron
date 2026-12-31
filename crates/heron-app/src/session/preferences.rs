use super::{AppError, Database, ProjectLock, ProjectSession, StrokeMode};
use heron_store::{ReadingPairPreference, ReadingPreferences, SidebarLayout, SplitLayout};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Weak;

type LayoutKey = (String, String);

pub(super) struct Preferences {
    desired: ReadingPreferences,
    saved: ReadingPreferences,
    pairs: BTreeMap<String, Option<ReadingPairPreference>>,
    saved_pairs: BTreeMap<String, Option<ReadingPairPreference>>,
    changed: BTreeSet<String>,
    layouts: BTreeMap<LayoutKey, Option<String>>,
    saved_layouts: BTreeMap<LayoutKey, String>,
    changed_layouts: BTreeSet<LayoutKey>,
    failed: BTreeMap<String, String>,
    failed_layouts: BTreeMap<LayoutKey, String>,
    pending: bool,
}

impl Preferences {
    pub(super) fn new(
        saved: ReadingPreferences,
        pairs: Vec<(String, Option<ReadingPairPreference>)>,
        layouts: BTreeMap<LayoutKey, String>,
    ) -> Self {
        let pairs: BTreeMap<_, _> = pairs.into_iter().collect();
        let desired_layouts = layouts
            .iter()
            .map(|(key, layout)| (key.clone(), Some(layout.clone())))
            .collect();
        Self {
            desired: saved,
            saved,
            saved_pairs: pairs.clone(),
            pairs,
            changed: BTreeSet::new(),
            layouts: desired_layouts,
            saved_layouts: layouts,
            changed_layouts: BTreeSet::new(),
            failed: BTreeMap::new(),
            failed_layouts: BTreeMap::new(),
            pending: false,
        }
    }
}

#[must_use]
pub struct PreferenceWrite {
    database: Database,
    key: String,
    generation: u64,
    preferences: ReadingPreferences,
    pairs: Vec<ReadingPairPreference>,
    layouts: BTreeMap<LayoutKey, Option<String>>,
    lock: Weak<ProjectLock>,
    session: Weak<()>,
}

#[must_use]
pub struct PreferenceResult {
    generation: u64,
    preferences: ReadingPreferences,
    pairs: Vec<ReadingPairPreference>,
    layouts: BTreeMap<LayoutKey, Option<String>>,
    result: Result<(), AppError>,
}

impl PreferenceWrite {
    pub fn run(self) -> PreferenceResult {
        let result = if let Some(_lock) = self
            .lock
            .upgrade()
            .filter(|_| self.session.strong_count() > 0)
        {
            self.database
                .save_reading_choices_with_layouts(
                    &self.key,
                    self.preferences,
                    &self.pairs,
                    &self.layouts,
                )
                .map_err(AppError::from)
        } else {
            Err(AppError::Validation("项目已关闭，请重新打开。".into()))
        };
        PreferenceResult {
            generation: self.generation,
            preferences: self.preferences,
            pairs: self.pairs,
            layouts: self.layouts,
            result,
        }
    }
}

impl ProjectSession {
    pub fn reading_pair(&self, document_path: &str) -> Option<&ReadingPairPreference> {
        self.preferences.pairs.get(document_path)?.as_ref()
    }

    pub fn has_reading_choice(&self, document_path: &str) -> bool {
        self.preferences.pairs.contains_key(document_path)
    }

    pub fn wire_layout(&self, paper: &str, source: &str) -> Option<&str> {
        self.preferences
            .layouts
            .get(&(paper.to_string(), source.to_string()))?
            .as_deref()
    }

    pub fn request_wire_layout(
        &mut self,
        paper: &str,
        source: &str,
        layout: Option<String>,
    ) -> Result<Option<PreferenceWrite>, AppError> {
        if self.lock.is_none() {
            return Err(AppError::Validation("项目已关闭，请重新打开。".into()));
        }
        if self.wire_layout(paper, source) == layout.as_deref() {
            return Ok(None);
        }
        let key = (paper.to_string(), source.to_string());
        self.preferences.layouts.insert(key.clone(), layout);
        self.preferences.changed_layouts.insert(key);
        self.request_preferences(self.preferences.desired)
    }

    pub fn request_reading_pair(
        &mut self,
        choice: ReadingPairPreference,
    ) -> Result<Option<PreferenceWrite>, AppError> {
        choice.validate()?;
        if self.lock.is_none() {
            return Err(AppError::Validation("项目已关闭，请重新打开。".into()));
        }
        if self.reading_pair(&choice.document_path) == Some(&choice) {
            return Ok(None);
        }
        self.preferences
            .changed
            .insert(choice.document_path.clone());
        self.preferences
            .pairs
            .insert(choice.document_path.clone(), Some(choice));
        self.request_preferences(self.preferences.desired)
    }

    pub fn stroke_mode(&self) -> StrokeMode {
        self.preferences.desired.stroke_mode
    }

    pub fn split_layout(&self) -> SplitLayout {
        self.preferences.desired.split
    }

    pub fn sidebar_layout(&self) -> SidebarLayout {
        self.preferences.desired.sidebar
    }

    pub fn preferences_pending(&self) -> bool {
        self.preferences.pending
    }

    pub fn request_stroke_mode(
        &mut self,
        mode: StrokeMode,
    ) -> Result<Option<PreferenceWrite>, AppError> {
        self.request_preferences(ReadingPreferences {
            stroke_mode: mode,
            ..self.preferences.desired
        })
    }

    pub fn request_split_layout(
        &mut self,
        split: SplitLayout,
    ) -> Result<Option<PreferenceWrite>, AppError> {
        split.validate()?;
        self.request_preferences(ReadingPreferences {
            split,
            ..self.preferences.desired
        })
    }

    pub fn request_sidebar_layout(
        &mut self,
        sidebar: SidebarLayout,
    ) -> Result<Option<PreferenceWrite>, AppError> {
        sidebar.validate()?;
        self.request_preferences(ReadingPreferences {
            sidebar,
            ..self.preferences.desired
        })
    }

    fn request_preferences(
        &mut self,
        preferences: ReadingPreferences,
    ) -> Result<Option<PreferenceWrite>, AppError> {
        let (lock, session) = self
            .lock
            .as_ref()
            .ok_or_else(|| AppError::Validation("项目已关闭，请重新打开。".into()))?;
        self.preferences.desired = preferences;
        if self.preferences.pending {
            return Ok(None);
        }
        let pairs: Vec<_> = std::mem::take(&mut self.preferences.changed)
            .into_iter()
            .filter(|path| {
                self.preferences.pairs.get(path) != self.preferences.saved_pairs.get(path)
            })
            .filter_map(|path| self.reading_pair(&path).cloned())
            .collect();
        let changed_layouts = std::mem::take(&mut self.preferences.changed_layouts);
        let layouts: BTreeMap<_, _> = changed_layouts
            .into_iter()
            .filter_map(|key| {
                let desired = self.preferences.layouts.get(&key).cloned().flatten();
                let saved = self.preferences.saved_layouts.get(&key).map(String::as_str);
                (desired.as_deref() != saved).then_some((key, desired))
            })
            .collect();
        if pairs.is_empty() && layouts.is_empty() && preferences == self.preferences.saved {
            return Ok(None);
        }
        self.preferences.pending = true;
        Ok(Some(PreferenceWrite {
            database: self.database.clone(),
            key: self.project_key.clone(),
            generation: self.generation,
            preferences,
            pairs,
            layouts,
            lock: std::sync::Arc::downgrade(lock),
            session: std::sync::Arc::downgrade(session),
        }))
    }

    pub fn finish_preferences(
        &mut self,
        completed: PreferenceResult,
    ) -> Result<Option<PreferenceWrite>, AppError> {
        if completed.generation != self.generation || !self.preferences.pending {
            return Ok(None);
        }
        self.preferences.pending = false;
        if let Err(error) = completed.result {
            let message = error.to_string();
            for pair in completed.pairs {
                let path = pair.document_path;
                if !self.preferences.changed.contains(&path) {
                    self.preferences
                        .failed
                        .insert(path.clone(), message.clone());
                    if let Some(previous) = self.preferences.saved_pairs.get(&path) {
                        self.preferences.pairs.insert(path, previous.clone());
                    } else {
                        self.preferences.pairs.remove(&path);
                    }
                }
            }
            for (key, _) in completed.layouts {
                if self.preferences.changed_layouts.contains(&key) {
                    continue;
                }
                self.preferences
                    .failed_layouts
                    .insert(key.clone(), message.clone());
                match self.preferences.saved_layouts.get(&key) {
                    Some(previous) => {
                        self.preferences.layouts.insert(key, Some(previous.clone()));
                    }
                    None => {
                        self.preferences.layouts.remove(&key);
                    }
                }
            }
            if self.preferences.desired == completed.preferences
                && self.preferences.changed.is_empty()
                && self.preferences.changed_layouts.is_empty()
            {
                self.preferences.desired = self.preferences.saved;
                if self.preferences.failed.is_empty() && self.preferences.failed_layouts.is_empty()
                {
                    return Err(error);
                }
            }
        } else {
            self.preferences.saved = completed.preferences;
            for pair in completed.pairs {
                self.preferences.failed.remove(&pair.document_path);
                self.preferences
                    .saved_pairs
                    .insert(pair.document_path.clone(), Some(pair));
            }
            for (key, layout) in completed.layouts {
                self.preferences.failed_layouts.remove(&key);
                match layout {
                    Some(layout) => {
                        self.preferences.saved_layouts.insert(key, layout);
                    }
                    None => {
                        self.preferences.saved_layouts.remove(&key);
                    }
                }
            }
        }
        let next = self.request_preferences(self.preferences.desired)?;
        if next.is_none()
            && !(self.preferences.failed.is_empty() && self.preferences.failed_layouts.is_empty())
        {
            let failed = std::mem::take(&mut self.preferences.failed);
            let failed_layouts = std::mem::take(&mut self.preferences.failed_layouts);
            let details = failed
                .into_iter()
                .map(|(path, error)| format!("{path} · {error}"))
                .chain(
                    failed_layouts
                        .into_iter()
                        .map(|((paper, source), error)| format!("{paper} → {source} · {error}")),
                )
                .collect::<Vec<_>>()
                .join("，");
            return Err(AppError::Validation(format!(
                "上次阅读方式未保存，请重新选择 · {details}"
            )));
        }
        Ok(next)
    }
}
