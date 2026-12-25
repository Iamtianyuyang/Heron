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
    // 标题栏样式在建窗参数阶段就要定，晚了会先闪一下另一种模式。
    // 默认自绘（不显示系统标题栏）；设置页可切回系统，重启后生效。
    let title_bar_style = heron_app::settings::load_ui_settings(&data_dir)
        .map(|loaded| loaded.settings.title_bar_style)
        .unwrap_or_default();
    let custom_chrome = title_bar_style == heron_app::settings::TitleBarStyle::Custom;
    application().run(move |cx: &mut gpui::App| {
        let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(960.), px(640.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Heron".into()),
                    // Windows 上这个开关的效果：不自绘系统标题栏、客户区顶到窗口顶边，
                    // 由外壳顶栏自己做窗口条（拖动/最小化/最大化/关闭/边缘缩放）。
                    appears_transparent: custom_chrome,
                    ..Default::default()
                }),
                ..Default::default()
            },
            {
                let project = project.clone();
                let data_dir = data_dir.clone();
                move |window, cx| {
                    let app = cx.new(|cx| {
                        // 先把系统设置作为基线，HeronApp::new 再按 config.json 的显式偏好覆盖。
                        #[cfg(windows)]
                        sync_motion_preference(cx);
                        HeronApp::new(project.clone(), data_dir.clone(), cx)
                    });
                    // 激活时重新采样系统动效，但只在用户没手动改过「减少动效」时才跟系统，
                    // 否则设置页里的显式偏好在切窗口后会被系统值悄悄覆盖。
                    #[cfg(windows)]
                    app.update(cx, |_, cx| {
                        cx.observe_window_activation(window, |app, window, cx| {
                            if window.is_window_active() && app.follows_system_motion() {
                                sync_motion_preference(cx);
                            }
                        })
                        .detach();
                    });
                    // 告诉 app 这个窗口实际用的是哪种标题栏，设置页据此判断要不要标「重启后生效」。
                    app.update(cx, |app, _| {
                        app.note_live_title_bar_style(title_bar_style);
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
