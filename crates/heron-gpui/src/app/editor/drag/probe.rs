use super::*;
use std::cell::Cell;
use std::env;
use std::io::Write;

mod element;
pub(super) use element::Measured;

#[derive(Default, serde::Serialize)]
pub(in crate::app) struct Counter(Cell<u64>);

impl Counter {
    pub(in crate::app) fn inc(&self) {
        self.0.set(self.0.get().saturating_add(1));
    }

    #[cfg(test)]
    pub(in crate::app) fn get(&self) -> u64 {
        self.0.get()
    }
}

#[derive(Default, serde::Serialize)]
pub(in crate::app) struct Counts {
    run: String,
    pid: u32,
    pub(in crate::app) moves: Counter,
    pub(in crate::app) moves_hovered: Counter,
    pub(in crate::app) roots: Counter,
    pub(in crate::app) roots_hovered: Counter,
    pub(in crate::app) live: Counter,
    pub(in crate::app) new_layer: Counter,
    pub(in crate::app) same_layer: Counter,
    pub(in crate::app) layer_renders: Counter,
    pub(in crate::app) row_builds: Counter,
    pub(in crate::app) row_hits: Counter,
    pub(in crate::app) row_paints: Counter,
    pub(in crate::app) fresh_paints: Counter,
    pub(in crate::app) replays: Counter,
    pub(in crate::app) port_cached: Counter,
    pub(in crate::app) port_builds: Counter,
    pub(in crate::app) wire_cached: Counter,
    pub(in crate::app) wire_builds: Counter,
    pub(in crate::app) wire_direct: Counter,
    pub(in crate::app) wire_paints: Counter,
    pub(in crate::app) wire_failed: Counter,
}

impl Counts {
    pub(super) fn start() -> Option<Rc<Self>> {
        for (name, value) in [
            ("HERON_DESK_CACHE_PROBE", "1"),
            ("HERON_DESK_RAPID", "dense"),
            ("HERON_DESK_LINKS", "100"),
            ("HERON_DESK_FOLLOW_UP", "1"),
        ] {
            if env::var(name).ok()? != value {
                return None;
            }
        }
        let run = env::var("HERON_DESK_RUN_ID").ok()?;
        if run.len() != 32
            || !run
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
            || env::var("HERON_DESK_CACHE_PERMIT").ok()? != run
            || PathBuf::from(env::var_os("HERON_DATA_DIR")?)
                != env::current_dir().ok()?.join("data")
        {
            return None;
        }
        Some(Rc::new(Self {
            run,
            pid: std::process::id(),
            ..Self::default()
        }))
    }
}

impl HeronApp {
    pub(in crate::app) fn drag_cache_probe(&self) -> Option<&Counts> {
        self.frame_editor_cache()?.probe.as_deref()
    }
}

impl Drop for Cache {
    fn drop(&mut self) {
        let Some(probe) = self.probe.as_ref().filter(|probe| !probe.run.is_empty()) else {
            return;
        };
        if let Ok(line) = serde_json::to_string(probe.as_ref()) {
            let _ = writeln!(std::io::stderr().lock(), "HERON_DRAG_CACHE_V1 {line}");
        }
    }
}

#[cfg(test)]
impl Cache {
    pub(in crate::app) fn test_probe(&mut self) -> Rc<Counts> {
        *self.current.get_mut() = None;
        self.probe.insert(Rc::default()).clone()
    }
}
