use super::*;

fn open_with(cx: &mut TestAppContext, data: PathBuf) -> (Entity<HeronApp>, &mut VisualTestContext) {
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(None, data, cx));
    view.simulate_resize(size(px(1280.), px(800.)));
    view.run_until_parked();
    (app, view)
}

fn open_without_project(
    cx: &mut TestAppContext,
) -> (TempDir, PathBuf, Entity<HeronApp>, &mut VisualTestContext) {
    let temp = tempdir().unwrap();
    let data = temp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let probe = data.clone();
    let (app, view) = cx.add_window_view(move |_, cx| HeronApp::new(None, data, cx));
    view.simulate_resize(size(px(1280.), px(800.)));
    view.run_until_parked();
    (temp, probe, app, view)
}

mod controls;
mod persists;
