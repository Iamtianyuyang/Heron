mod app;
mod markdown_view;
#[cfg(feature = "performance-probe")]
mod performance;

use gpui::{prelude::*, px, size, Bounds, TitlebarOptions, WindowBounds, WindowOptions};
use gpui_platform::application;

use app::{initial_project, HeronApp};
use heron_app::default_data_dir;

// GPUI 0.3 exposes the preference on App. Its Windows backend leaves it to
// the host to read the system animation setting. Query only on activation.
#[cfg(windows)]
fn sync_motion_preference(cx: &mut gpui::App) {
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            param: u32,
            value: *mut std::ffi::c_void,
            flags: u32,
        ) -> i32;
    }
    let mut enabled = 0i32;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to the supplied
    // buffer synchronously. The buffer is aligned and lives through the call.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            std::ptr::addr_of_mut!(enabled).cast(),
            0,
        )
    };
    if ok != 0 {
        cx.set_reduce_motion(enabled == 0);
    }
}

fn main() {
    let data_dir = default_data_dir();
    let project = initial_project(&data_dir);
    application().run(move |cx: &mut gpui::App| {
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(960.), px(640.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Heron".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            {
                let project = project.clone();
                let data_dir = data_dir.clone();
                move |window, cx| {
                    let app = cx.new(|cx| {
                        #[cfg(windows)]
                        {
                            sync_motion_preference(cx);
                            cx.observe_window_activation(window, |_, window, cx| {
                                if window.is_window_active() {
                                    sync_motion_preference(cx);
                                }
                            })
                            .detach();
                        }
                        HeronApp::new(project.clone(), data_dir.clone(), cx)
                    });
                    let root_focus = app.read(cx).root_focus().clone();
                    root_focus.focus(window, cx);
                    let weak = app.downgrade();
                    window.on_window_should_close(cx, move |window, cx| {
                        weak.update(cx, |app, cx| app.on_window_should_close(window, cx))
                            .unwrap_or(true)
                    });
                    app
                }
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
