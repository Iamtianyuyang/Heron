use super::super::*;
use super::*;

pub(super) fn settings_row(
    label: &'static str,
    detail: Option<String>,
    control: AnyElement,
) -> AnyElement {
    settings_row_element(
        label,
        detail.map(|text| {
            div()
                .text_size(px(tokens::CAPTION))
                .text_color(rgb(tokens::MUTED))
                .whitespace_normal()
                .child(text)
                .into_any_element()
        }),
        control,
    )
}

pub(super) fn settings_row_element(
    label: &'static str,
    detail: Option<AnyElement>,
    control: AnyElement,
) -> AnyElement {
    div()
        .w_full()
        .min_h(px(ROW_MIN_HEIGHT))
        .px(px(4. * tokens::GRID))
        .py(px(tokens::PAGE_PAD))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(4. * tokens::GRID))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(tokens::BODY))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(tokens::TEXT))
                        .child(label),
                )
                .children(detail),
        )
        .child(control)
        .into_any_element()
}

pub(super) fn settings_switch(
    selector: &'static str,
    label: &'static str,
    on: bool,
    toggle: impl Fn(&mut HeronApp, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let button = div()
        .id(selector)
        .debug_selector(move || selector.to_string())
        .role(Role::Button)
        .aria_label(label)
        .flex_none()
        .h(px(tokens::ROW))
        .min_w(px(11. * tokens::GRID))
        .px(px(tokens::GRID))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(
            div()
                .w(px(8. * tokens::GRID))
                .h(px(4.5 * tokens::GRID))
                .rounded(px(2.25 * tokens::GRID))
                .bg(rgb(if on { tokens::ACCENT } else { tokens::DISABLED }))
                .flex()
                .items_center()
                .when(on, |track| track.justify_end())
                .child(
                    div()
                        .m(px(0.75 * tokens::GRID))
                        .w(px(3. * tokens::GRID))
                        .h(px(3. * tokens::GRID))
                        .rounded(px(1.5 * tokens::GRID))
                        .bg(rgb(tokens::PANEL)),
                ),
        );
    super::super::design::controls::press_button(
        button,
        cx.listener(move |app, _: &ClickEvent, _, cx| toggle(app, cx)),
    )
    .into_any_element()
}

pub(super) fn settings_segment(
    selector: impl Into<gpui::SharedString>,
    label: &'static str,
    active: bool,
    action: impl Fn(&mut HeronApp, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let selector: gpui::SharedString = selector.into();
    let debug = selector.clone();
    let button = div()
        .id(selector)
        .debug_selector(move || debug.to_string())
        .role(Role::Button)
        .aria_label(label)
        .aria_selected(active)
        .flex_none()
        .h(px(tokens::ROW))
        .min_w(px(14. * tokens::GRID))
        .px(px(3. * tokens::GRID))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(tokens::CONTROL_RADIUS))
        .when(active, |button| button.bg(rgb(tokens::NAV_SELECTED)))
        .when(!active, |button| {
            button.hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
        })
        .text_size(px(tokens::CAPTION))
        .font_weight(if active {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgb(if active { tokens::TEXT } else { tokens::MUTED }))
        .cursor_pointer()
        .child(label);
    super::super::design::controls::press_button(
        button,
        cx.listener(move |app, _: &ClickEvent, _, cx| action(app, cx)),
    )
    .into_any_element()
}

pub(super) fn data_dir_open_button(cx: &mut Context<HeronApp>) -> AnyElement {
    let button = div()
        .id("settings-open-data-dir")
        .debug_selector(|| "settings-open-data-dir".to_string())
        .role(Role::Button)
        .aria_label("打开文件夹")
        .min_h(px(tokens::ROW))
        .flex()
        .items_center()
        .flex_none()
        .px(px(3. * tokens::GRID))
        .py(px(tokens::GRID))
        .rounded(px(tokens::CONTROL_RADIUS))
        .border_1()
        .border_color(rgba(tokens::BORDER_RGBA))
        .bg(rgb(tokens::PANEL))
        .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
        .cursor_pointer()
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(tokens::ACCENT))
        .child("打开文件夹");
    super::super::design::controls::press_button(
        button,
        cx.listener(|app, _: &ClickEvent, _, cx| app.open_settings_data_dir(cx)),
    )
    .into_any_element()
}

/// 路径太长时保留盘符与末级目录，中间省略。
pub(super) fn middle_ellipsis(raw: &str, max: usize) -> String {
    let chars: Vec<char> = raw.chars().collect();
    if chars.len() <= max {
        return raw.to_string();
    }
    let tail = max / 2;
    let head = max - tail - 1;
    let mut out: String = chars[..head].iter().collect();
    out.push('…');
    out.extend(&chars[chars.len() - tail..]);
    out
}

pub(super) fn open_in_file_manager(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    #[cfg(windows)]
    const OPENER: &str = "explorer";
    #[cfg(target_os = "macos")]
    const OPENER: &str = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    const OPENER: &str = "xdg-open";
    std::process::Command::new(OPENER)
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}
