//! P3 · 自绘窗口条：外壳顶栏就是窗口条（不叠第二条横条）。
//!
//! 拖动/最小化/最大化/关闭全部走 gpui 的 WindowControlArea，由平台把命中区翻译成
//! HTCAPTION / HTMINBUTTON / HTMAXBUTTON / HTCLOSE：
//! - 拖动与双击最大化由 Windows 自己处理（双击标题栏最大化是系统设置，别自己再实现一遍）；
//! - 关闭走 HTCLOSE → WM_CLOSE → on_window_should_close，和系统标题栏同一条守卫链路，
//!   所以这里绝不直接调 remove_window()；
//! - 顶边与左上/右上由平台算（hide_title_bar 时 gpui_platform_windows 按
//!   SM_CXSIZEFRAME + SM_CXPADDEDBORDER 返回 HTTOP / HTTOPLEFT / HTTOPRIGHT）；
//!   左右条、下边带、左下/右下角由本模块的浮层热区补，按下时给本窗口转发
//!   WM_NCLBUTTONDOWN 进入系统原生缩放循环（Windows 未实现 start_window_resize）。

use gpui::{
    div, prelude::*, px, rgb, rgba, AnyElement, CursorStyle, MouseButton, ResizeEdge, Window,
    WindowControlArea,
};

use super::design::tokens;

pub(super) const CONTROL_WIDTH: f32 = 44.;
pub(super) const CONTROLS_WIDTH: f32 = 3. * CONTROL_WIDTH;

pub(super) const PRIMARY_NAV: [(&str, &str, super::CenterView); 5] = [
    ("文档", "btn-view-document", super::CenterView::Document),
    ("算法", "btn-view-algorithms", super::CenterView::Algorithms),
    ("快照", "btn-view-snapshots", super::CenterView::Snapshots),
    ("写作", "btn-view-writing", super::CenterView::Writing),
    ("设置", "btn-view-settings", super::CenterView::Settings),
];

/// 缩放热区宽度。顶栏那 48px 是拖动区与按钮的地盘，热区一律从它下面起，
/// 否则右上角 12×12 会盖住 44×48 的关闭按钮（Designer 23:13 裁定）。
const RESIZE_BAND: f32 = 8.;

/// 顶栏里留出的可拖动空白：HTCAPTION，双击最大化交给系统。
pub(super) fn drag_region(selector: &'static str) -> AnyElement {
    div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .window_control_area(WindowControlArea::Drag)
        .flex_1()
        .min_w(px(0.))
        .h_full()
        .into_any_element()
}

/// 窗口条右侧的最小化/最大化/关闭。系统标题栏模式下不渲染（那是 OS 的按钮）。
pub(super) fn window_controls() -> AnyElement {
    div()
        .debug_selector(|| "window-controls".to_string())
        .flex()
        .flex_row()
        .items_center()
        .flex_none()
        .h_full()
        .child(control_button(
            "window-minimize",
            "最小化",
            "─",
            WindowControlArea::Min,
        ))
        .child(control_button(
            "window-maximize",
            "最大化",
            "□",
            WindowControlArea::Max,
        ))
        .child(control_button(
            "window-close",
            "关闭",
            "✕",
            WindowControlArea::Close,
        ))
        .into_any_element()
}

/// 窗口缩放热区：左右条自顶栏下沿起 + 下边带 + 左下/右下角。
/// 顶边与左上/右上不画（平台已处理），maximized / 全屏 / 不可缩放时整套不渲染。
pub(super) fn window_resize_handles(window: &Window, custom_title_bar: bool) -> Vec<AnyElement> {
    if !custom_title_bar
        || window.is_fullscreen()
        || window.is_maximized()
        || !window.is_resizable()
    {
        return Vec::new();
    }
    let band = px(RESIZE_BAND);
    let bar = px(tokens::TOPBAR_HEIGHT);
    let zones = [
        (
            "win-resize-left",
            ResizeEdge::Left,
            CursorStyle::ResizeLeftRight,
        ),
        (
            "win-resize-right",
            ResizeEdge::Right,
            CursorStyle::ResizeLeftRight,
        ),
        (
            "win-resize-bottom",
            ResizeEdge::Bottom,
            CursorStyle::ResizeUpDown,
        ),
        (
            "win-resize-bottom-left",
            ResizeEdge::BottomLeft,
            CursorStyle::ResizeUpLeftDownRight,
        ),
        (
            "win-resize-bottom-right",
            ResizeEdge::BottomRight,
            CursorStyle::ResizeUpRightDownLeft,
        ),
    ];
    let mut out = Vec::new();
    for (selector, edge, cursor) in zones {
        let base = div()
            .id(selector)
            .debug_selector(move || selector.to_string())
            .absolute()
            .cursor(cursor);
        let handle = match edge {
            ResizeEdge::Left => base.top(bar).bottom(band).left(px(0.)).w(band),
            ResizeEdge::Right => base.top(bar).bottom(band).right(px(0.)).w(band),
            ResizeEdge::Bottom => base.bottom(px(0.)).left(band).right(band).h(band),
            ResizeEdge::BottomLeft => base.left(px(0.)).bottom(px(0.)).w(band).h(band),
            ResizeEdge::BottomRight => base.right(px(0.)).bottom(px(0.)).w(band).h(band),
            ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight => continue,
        };
        out.push(
            handle
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    cx.stop_propagation();
                    start_window_resize(edge, window);
                })
                .into_any_element(),
        );
    }
    out
}

/// 给本窗口 HWND 转发 WM_NCLBUTTONDOWN(HTxxx)，交给系统原生缩放循环。
/// 非 Windows 平台直接走 gpui 的 start_window_resize。
fn start_window_resize(edge: ResizeEdge, window: &mut Window) {
    #[cfg(windows)]
    {
        use raw_window_handle::RawWindowHandle;
        use std::ffi::c_void;

        #[repr(C)]
        struct WinPoint {
            x: i32,
            y: i32,
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn ReleaseCapture() -> i32;
            fn PostMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> i32;
            fn GetCursorPos(point: *mut WinPoint) -> i32;
        }

        const WM_NCLBUTTONDOWN: u32 = 0x00A1;
        let ht_code: usize = match edge {
            ResizeEdge::Left => 10,
            ResizeEdge::Right => 11,
            ResizeEdge::Top => 12,
            ResizeEdge::TopLeft => 13,
            ResizeEdge::TopRight => 14,
            ResizeEdge::Bottom => 15,
            ResizeEdge::BottomLeft => 16,
            ResizeEdge::BottomRight => 17,
        };

        let hwnd = raw_window_handle::HasWindowHandle::window_handle(&*window)
            .ok()
            .and_then(|handle| match handle.as_raw() {
                RawWindowHandle::Win32(win) => Some(win.hwnd.get() as *mut c_void),
                _ => None,
            });
        let Some(hwnd) = hwnd else {
            window.start_window_resize(edge);
            return;
        };

        let mut pt = WinPoint { x: 0, y: 0 };
        // SAFETY: 两个调用都只读写本进程的窗口/光标状态；pt 是栈上对齐的 POINT。
        unsafe {
            GetCursorPos(&mut pt);
            ReleaseCapture();
            let lparam =
                (((pt.y as u32 & 0xFFFF) as isize) << 16) | ((pt.x as u32 & 0xFFFF) as isize);
            PostMessageW(hwnd, WM_NCLBUTTONDOWN, ht_code, lparam);
        }
    }
    #[cfg(not(windows))]
    {
        window.start_window_resize(edge);
    }
}

fn control_button(
    selector: &'static str,
    label: &'static str,
    glyph: &'static str,
    area: WindowControlArea,
) -> AnyElement {
    let closing = matches!(area, WindowControlArea::Close);
    div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .role(gpui::Role::Button)
        .aria_label(label)
        .window_control_area(area)
        .flex_none()
        .w(px(CONTROL_WIDTH))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(tokens::MUTED))
        .when(closing, |button| {
            button.hover(|style| style.bg(rgb(tokens::DANGER)).text_color(rgb(tokens::PANEL)))
        })
        .when(!closing, |button| {
            button.hover(|style| {
                style
                    .bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::TEXT))
            })
        })
        .child(glyph)
        .into_any_element()
}

pub(super) fn primary_nav(
    current: super::CenterView,
    has_project: bool,
    compact: bool,
    has_pair: bool,
    cx: &mut gpui::Context<super::HeronApp>,
) -> AnyElement {
    use super::{design::icons::Icon, CenterView};
    let mut row = div()
        .debug_selector(|| "shell-nav".into())
        .flex()
        .items_center()
        .flex_none();
    for (label, id, view) in PRIMARY_NAV {
        let active = view == current;
        let returning = view == CenterView::Document && !active && has_project;
        let label = if returning {
            if has_pair {
                "返回对照"
            } else {
                "返回文档"
            }
        } else {
            label
        };
        let icon = match view {
            CenterView::Document if returning => Icon::Back,
            CenterView::Document => Icon::Document,
            CenterView::Algorithms => Icon::Functions,
            CenterView::Snapshots => Icon::History,
            CenterView::Writing => Icon::Write,
            CenterView::Settings => Icon::Settings,
        };
        let enabled = has_project || matches!(view, CenterView::Document | CenterView::Settings);
        let ink = if !enabled {
            tokens::DISABLED
        } else if active {
            tokens::ACCENT
        } else {
            tokens::MUTED
        };
        let tab = div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .role(gpui::Role::Button)
            .aria_label(label)
            .aria_selected(active)
            .flex_none()
            .w(px(if compact { 52. } else { 76. }))
            .h(px(36.))
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .text_size(px(tokens::BODY))
            .text_color(rgb(ink))
            .when(active, |b| b.font_weight(gpui::FontWeight::SEMIBOLD))
            .child(div().h(px(2.)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(if returning { 4. } else { 6. }))
                    .when(!compact || returning, |b| {
                        b.child(icon.draw(if returning { 15. } else { 17. }, ink))
                    })
                    .child(if compact && returning {
                        if has_pair {
                            "对照"
                        } else {
                            "文档"
                        }
                    } else {
                        label
                    }),
            )
            .child(
                div()
                    .w(px(if compact { 28. } else { 48. }))
                    .h(px(2.))
                    .rounded_full()
                    .when(active, |b| b.bg(rgb(tokens::ACCENT))),
            );
        row = if enabled {
            row.child(
                super::design::controls::press_button(
                    tab.cursor_pointer()
                        .rounded(px(tokens::CONTROL_RADIUS))
                        .hover(|s| s.bg(rgba(tokens::HOVER_RGBA)))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default()),
                    cx.listener(move |app, _, window, cx| app.switch_center_view(view, window, cx)),
                )
                .immediate_feedback(),
            )
        } else {
            row.child(
                tab.text_color(rgb(tokens::DISABLED))
                    .aria_description("请先打开项目")
                    .tooltip(|_, cx| {
                        cx.new(|_| super::sidebar::NavigationTip("请先打开项目".into()))
                            .into()
                    }),
            )
        };
    }
    row.into_any_element()
}
