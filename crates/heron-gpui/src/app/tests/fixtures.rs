use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use gpui::{AsyncApp, Context, WeakEntity};

use super::HeronApp;

#[path = "../../../../test_support/temp_dir.rs"]
mod temp_dir;

// GPUI keeps windows alive beyond the test body. Release only the sessions
// backed by this fixture before Windows tries to unlink their SQLite files.
type TestApp = (AsyncApp, WeakEntity<HeronApp>);

thread_local! {
    static APPS: RefCell<HashMap<PathBuf, Vec<TestApp>>> = RefCell::default();
}

pub(crate) struct TempDir(temp_dir::TestDir);

pub(crate) fn tempdir() -> std::io::Result<TempDir> {
    let dir = temp_dir::TestDir::new("heron-gpui-")?;
    APPS.with_borrow_mut(|apps| apps.insert(dir.path().to_owned(), Vec::new()));
    Ok(TempDir(dir))
}

pub(in crate::app) fn track_app(data: &Path, cx: &Context<HeronApp>) {
    APPS.with_borrow_mut(|apps| {
        for path in data.ancestors() {
            if let Some(group) = apps.get_mut(path) {
                group.push((cx.to_async(), cx.weak_entity()));
                break;
            }
        }
    });
}

impl TempDir {
    pub(crate) fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let group = APPS
            .with_borrow_mut(|apps| apps.remove(self.path()))
            .unwrap();
        for (app, entity) in group {
            // Pending draft and reading writes own SQLite handles. Drain them
            // while the session is still valid, just as the GPUI harness does.
            app.background_executor().run_until_parked();
            app.update(|cx| {
                let _ = entity.update(cx, |app, _| {
                    // The search index also owns the shared SQLite writer.
                    app.reset_association_search();
                    app.shutdown_services();
                });
            });
        }
    }
}
