use super::rows::*;
use super::*;

#[derive(Default)]
pub(super) struct JobsState {
    pub(super) task: Option<Value>,
    pub(super) progress: Option<JobProgress>,
    pub(super) offsets: HashMap<u64, u64>,
    pub(super) complete: HashSet<u64>,
    pub(super) blank: HashSet<u64>,
    pub(super) revision: Option<String>,
}

#[derive(Clone)]
pub(super) struct JobProgress {
    pub(super) id: String,
    pub(super) stage: JobStage,
    pub(super) page: u64,
    pub(super) pages: u64,
    pub(super) complete: u64,
    pub(super) empty: u64,
    pub(super) result: Option<Value>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum JobStage {
    Queued,
    Reading,
    Returned,
}

impl JobStage {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Reading => "reading",
            Self::Returned => "returned",
        }
    }
}

impl JobsState {
    pub(super) fn clear(&mut self, dirty: &mut bool) {
        self.task = None;
        self.progress = None;
        self.revision = None;
        self.offsets.clear();
        self.complete.clear();
        self.blank.clear();
        *dirty = true;
    }

    pub(super) fn expire(&mut self, now: u64, dirty: &mut bool) {
        let expired = self
            .task
            .as_ref()
            .and_then(|task| task.get("expires").and_then(Value::as_u64))
            .is_some_and(|expires| expires <= now);
        if expired {
            self.clear(dirty);
        }
    }

    pub(super) fn accept(&mut self, request: Option<&Value>, now: u64, dirty: &mut bool) {
        self.expire(now, dirty);
        let Some(request) = request else {
            if self.task.is_some() {
                self.clear(dirty);
            }
            return;
        };
        if !job_valid(request, now) {
            return;
        }
        let id = request["id"].as_str().unwrap_or_default();
        if self.task.as_ref().and_then(|task| task["id"].as_str()) == Some(id) {
            return;
        }
        self.clear(dirty);
        self.task = Some(request.clone());
        self.progress = Some(JobProgress {
            id: id.to_string(),
            stage: JobStage::Queued,
            page: 0,
            pages: 0,
            complete: 0,
            empty: 0,
            result: None,
        });
    }

    pub(super) fn take(&mut self, now: u64, dirty: &mut bool) -> Option<Value> {
        self.expire(now, dirty);
        let progress = self.progress.as_mut()?;
        if progress.stage == JobStage::Returned {
            return None;
        }
        progress.stage = JobStage::Reading;
        *dirty = true;
        self.task.clone()
    }

    pub(super) fn submit(
        &mut self,
        task_id: &str,
        result: &str,
        now: u64,
        dirty: &mut bool,
    ) -> Result<Value, &'static str> {
        self.expire(now, dirty);
        let task = self.task.as_ref().ok_or(NO_TASK)?;
        if task["id"].as_str() != Some(task_id) {
            return Err(NO_TASK);
        }
        let Some(progress) = self.progress.as_mut() else {
            return Err(NO_TASK);
        };
        if progress.stage != JobStage::Reading {
            return Err(NO_TASK);
        }
        if result.is_empty() || utf16_len(result) > 65_536 || result.len() > 65_536 {
            return Err(INVALID_RESULT);
        }
        let packet: Value = serde_json::from_str(result).map_err(|_| INVALID_RESULT)?;
        let packet_size = serde_json::to_vec(&packet)
            .map_err(|_| INVALID_RESULT)?
            .len();
        if !packet.is_object() || packet_size > 65_536 || !packet_matches_task(&packet, task) {
            return Err(INVALID_RESULT);
        }
        progress.stage = JobStage::Returned;
        progress.result = Some(packet);
        *dirty = true;
        Ok(json!({
            "status": "queued-for-review",
            "taskId": task_id
        }))
    }

    pub(super) fn read(
        &mut self,
        file: &str,
        offset: u64,
        document: &Value,
        now: u64,
        dirty: &mut bool,
    ) {
        self.expire(now, dirty);
        let Some(task) = self.task.as_ref() else {
            return;
        };
        if task.get("paper").and_then(Value::as_str) != Some(file) {
            return;
        }
        let Some(progress) = self.progress.as_mut() else {
            return;
        };
        if progress.stage != JobStage::Reading {
            return;
        }
        let Some(digest) = document.get("digest").and_then(Value::as_str) else {
            return;
        };
        let Some(page) = document.get("page").and_then(Value::as_u64) else {
            return;
        };
        let Some(pages) = document.get("pages").and_then(Value::as_u64) else {
            return;
        };
        if self.revision.as_deref() != Some(digest) {
            self.revision = Some(digest.to_string());
            self.offsets.clear();
            self.complete.clear();
            self.blank.clear();
        }
        if !self.complete.contains(&page) && self.offsets.get(&page).copied().unwrap_or(0) == offset
        {
            let next = document.get("nextOffset").and_then(Value::as_u64);
            if next.is_none() {
                self.complete.insert(page);
                let text = document
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if offset == 0 && text.trim().is_empty() {
                    self.blank.insert(page);
                }
            } else if let Some(next) = next {
                self.offsets.insert(page, next);
            }
        }
        progress.page = page;
        progress.pages = pages;
        progress.complete = self.complete.len() as u64;
        progress.empty = self.blank.len() as u64;
        *dirty = true;
    }

    pub(super) fn progress_value(&mut self, now: u64) -> Option<Value> {
        let mut dirty = false;
        self.expire(now, &mut dirty);
        let progress = self.progress.as_ref()?;
        let mut value = serde_json::Map::new();
        value.insert("id".into(), json!(progress.id));
        value.insert("stage".into(), json!(progress.stage.as_str()));
        value.insert("page".into(), json!(progress.page));
        value.insert("pages".into(), json!(progress.pages));
        value.insert("complete".into(), json!(progress.complete));
        value.insert("empty".into(), json!(progress.empty));
        if progress.stage == JobStage::Returned {
            value.insert(
                "result".into(),
                progress.result.clone().unwrap_or(Value::Null),
            );
        }
        Some(Value::Object(value))
    }
}

pub(crate) fn job_valid(job: &Value, now: u64) -> bool {
    let Some(object) = job.as_object() else {
        return false;
    };
    let Some(id) = object.get("id").and_then(Value::as_str) else {
        return false;
    };
    if !is_legacy_job_id(id) {
        return false;
    }
    let Some(prompt) = object.get("prompt").and_then(Value::as_str) else {
        return false;
    };
    if prompt.trim().is_empty() || utf16_len(prompt) > 32_768 {
        return false;
    }
    let Some(expires) = object.get("expires").and_then(Value::as_u64) else {
        return false;
    };
    if expires <= now || expires - now > 30 * 60_000 {
        return false;
    }
    if let Some(paper) = object.get("paper") {
        if !paper.is_string() || utf16_len(paper.as_str().unwrap_or_default()) > 1024 {
            return false;
        }
    }
    if let Some(region) = object.get("regionId") {
        if !region.is_string() || utf16_len(region.as_str().unwrap_or_default()) > 256 {
            return false;
        }
    }
    if (object.contains_key("selection") || object.contains_key("intent"))
        && !serde_json::from_value::<crate::selection_task::SelectionTask>(job.clone())
            .is_ok_and(|task| task.valid())
    {
        return false;
    }
    serde_json::to_vec(job).is_ok_and(|bytes| bytes.len() <= 60 * 1024)
}

pub(super) fn packet_matches_task(packet: &Value, task: &Value) -> bool {
    if task.get("selection").is_some() {
        let count = task["paperLines"].as_array().map_or(0, Vec::len);
        return crate::selection_task::SelectionAnswer::parse(packet, count).is_ok_and(|result| {
            result
                .parts
                .iter()
                .all(|p| p.source.as_ref().is_none_or(|s| !s.excerpt.is_empty()))
        });
    }
    if packet.get("format").and_then(Value::as_str) == Some("heron-draft-v1") {
        return packet
            .get("changes")
            .and_then(Value::as_array)
            .is_some_and(|changes| !changes.is_empty());
    }
    let groups = if packet.get("format").and_then(Value::as_str) == Some("heron-batch-v1") {
        match packet.get("groups").and_then(Value::as_array) {
            Some(groups) if groups.len() <= 24 => groups.clone(),
            _ => return false,
        }
    } else {
        vec![packet.clone()]
    };
    if groups.is_empty() {
        return packet
            .get("report")
            .and_then(Value::as_str)
            .is_some_and(|report| !report.trim().is_empty());
    }
    let task_region = task
        .get("regionId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    let task_paper = task
        .get("paper")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty());
    groups.iter().all(|group| {
        group.get("format").and_then(Value::as_str) == Some("heron-candidates-v1")
            && group
                .get("candidates")
                .and_then(Value::as_array)
                .is_some_and(|candidates| !candidates.is_empty())
            && task_region
                .is_none_or(|region| group.get("regionId").and_then(Value::as_str) == Some(region))
            && task_paper
                .is_none_or(|paper| group.get("paper").and_then(Value::as_str) == Some(paper))
    })
}
