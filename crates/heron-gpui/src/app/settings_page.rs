//! P5 · 设置页（最小集）。规格：design/settings-page.md。
//!
//! 口径：点一次即生效、即写盘，没有「保存/取消/应用」；配置落在 data_dir/config.json
//! （沿用 heron-app::settings，应用级、未开项目也能改）；token 只取 design::tokens。

use std::path::Path;

use gpui::{div, prelude::*, px, rgb, rgba, AnyElement, ClickEvent, Context, FontWeight, Role};
use heron_app::settings::TitleBarStyle;

use super::design::{icons::Icon, tokens};
use super::sidebar::NavigationTip;
use super::HeronApp;
use crate::app::shell::{rail, rail_heading, rail_item, Workspace};

const PAGE_MAX_WIDTH: f32 = 840.;
const ROW_MIN_HEIGHT: f32 = 44.;

impl HeronApp {
    /// main.rs 建完窗口后告诉 app：这个窗口实际用的是哪种标题栏。
    /// 设置页据此判断「重启后生效」要不要显示。
    pub(crate) fn note_live_title_bar_style(&mut self, style: TitleBarStyle) {
        self.window_title_bar_style = style;
    }

    /// 用户没手动改过「减少动效」时，跟随系统设置；改过就不再漂移。
    #[cfg(windows)]
    pub(crate) fn follows_system_motion(&self) -> bool {
        self.ui_settings.reduce_motion.is_none()
    }

    /// 当前窗口是否用自绘窗口条（决定顶栏要不要画拖动区与最小化/最大化/关闭）。
    pub(super) fn custom_title_bar(&self) -> bool {
        self.window_title_bar_style == TitleBarStyle::Custom
    }

    /// 顶栏/面板共用：MCP 外部连接是否被设置页停用。
    pub(super) fn mcp_connection_allowed(&self) -> bool {
        self.ui_settings.mcp_connection_allowed
    }

    /// 落盘成功才更新内存，失败保留原值并置错误横幅。
    fn apply_ui_settings(
        &mut self,
        next: heron_app::settings::UiSettings,
        cx: &mut Context<Self>,
    ) -> bool {
        match heron_app::settings::save_ui_settings(&self.data_dir, &next) {
            Ok(()) => {
                self.ui_settings = next;
                self.settings_error = None;
                self.settings_damaged = false;
                true
            }
            Err(error) => {
                self.settings_error = Some(format!("设置未能保存，已恢复原值：{error}"));
                cx.notify();
                false
            }
        }
    }

    fn reduce_motion_display(&self, cx: &Context<Self>) -> bool {
        self.ui_settings
            .reduce_motion
            .unwrap_or_else(|| cx.reduce_motion())
    }

    pub(super) fn toggle_reduce_motion_setting(&mut self, cx: &mut Context<Self>) {
        let next_value = !self.reduce_motion_display(cx);
        let mut next = self.ui_settings;
        next.reduce_motion = Some(next_value);
        // 先落盘再改运行时：写失败时界面行为与开关都不会漂。
        if self.apply_ui_settings(next, cx) {
            cx.set_reduce_motion(next_value);
        }
        cx.notify();
    }

    pub(super) fn toggle_mcp_connection_setting(&mut self, cx: &mut Context<Self>) {
        let was_allowed = self.ui_settings.mcp_connection_allowed;
        let mut next = self.ui_settings;
        next.mcp_connection_allowed = !was_allowed;
        if !self.apply_ui_settings(next, cx) {
            return;
        }
        if was_allowed {
            // 关闸：断开当前连接；之后 mcp_connect 直接拒绝。
            self.shutdown_mcp();
            self.mcp_ui.busy = false;
            self.mcp_ui.status = None;
            self.mcp_ui.error = None;
        }
        cx.notify();
    }

    pub(super) fn set_title_bar_style(&mut self, style: TitleBarStyle, cx: &mut Context<Self>) {
        if self.ui_settings.title_bar_style == style {
            return;
        }
        let mut next = self.ui_settings;
        next.title_bar_style = style;
        if self.apply_ui_settings(next, cx) {
            cx.notify();
        }
    }

    pub(super) fn open_settings_data_dir(&mut self, cx: &mut Context<Self>) {
        let dir = self.data_dir.clone();
        self.settings_data_dir_error = match open_in_file_manager(&dir) {
            Ok(()) => None,
            Err(error) => Some(format!("无法打开文件夹：{error}")),
        };
        cx.notify();
    }

    pub(super) fn render_settings(&self, cx: &mut Context<Self>) -> Workspace {
        let mut notices = div().flex_none().flex().flex_col().w_full();
        if let Some(error) = &self.settings_error {
            notices = notices.child(
                div()
                    .debug_selector(|| "settings-save-error".to_string())
                    .w_full()
                    .px(px(4. * tokens::GRID))
                    .py(px(2. * tokens::GRID))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .bg(rgb(tokens::PANEL))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DANGER))
                    .whitespace_normal()
                    .child(error.clone()),
            );
        }
        if self.settings_damaged {
            notices = notices.child(
                div()
                    .debug_selector(|| "settings-load-damaged".to_string())
                    .w_full()
                    .px(px(4. * tokens::GRID))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .whitespace_normal()
                    .child("原设置文件无法读取，已使用默认值；修改任意一项会覆盖保存。"),
            );
        }

        let mut groups = Vec::new();
        // 组一：通用
        let reduce_motion = self.reduce_motion_display(cx);
        let mcp_allowed = self.ui_settings.mcp_connection_allowed;
        groups.push((
            "通用",
            vec![
                settings_row(
                    "顶栏和侧栏字号",
                    Some("跟随系统显示缩放，论文与代码字号保持不变".into()),
                    div()
                        .flex()
                        .gap(px(2.))
                        .children(
                            [
                                (11, "小", "nav-font-small"),
                                (12, "标准", "nav-font-default"),
                                (13, "中", "nav-font-medium"),
                                (14, "大", "nav-font-large"),
                            ]
                            .into_iter()
                            .map(|(value, label, id)| {
                                settings_segment(
                                    id,
                                    label,
                                    self.nav_font == value as f32,
                                    move |a, cx| {
                                        match heron_app::settings::save_nav_font(&a.data_dir, value)
                                        {
                                            Ok(()) => {
                                                a.nav_font = value as f32;
                                                a.settings_error = None
                                            }
                                            Err(e) => a.settings_error = Some(e.to_string()),
                                        }
                                        cx.notify()
                                    },
                                    cx,
                                )
                            }),
                        )
                        .into_any_element(),
                ),
                settings_row(
                    "减少动效",
                    Some("开启后界面只保留颜色变化，不做位移和缩放动画。".to_string()),
                    settings_switch(
                        "settings-reduce-motion",
                        "减少动效",
                        reduce_motion,
                        |app, cx| app.toggle_reduce_motion_setting(cx),
                        cx,
                    ),
                ),
                settings_row(
                    "允许 MCP 外部连接",
                    Some(if mcp_allowed {
                        "关闭后断开当前外部连接，并暂停接受新的配对连接。".to_string()
                    } else {
                        "已停用：MCP 面板中的配对与连接暂不可用。".to_string()
                    }),
                    settings_switch(
                        "settings-mcp-allowed",
                        "允许 MCP 外部连接",
                        mcp_allowed,
                        |app, cx| app.toggle_mcp_connection_setting(cx),
                        cx,
                    ),
                ),
            ],
        ));

        // 组二：窗口
        let style = self.ui_settings.title_bar_style;
        let style_detail = match style {
            TitleBarStyle::Custom => "不显示系统标题栏，用顶部横条拖动、缩放和关闭窗口。",
            TitleBarStyle::System => "使用操作系统自带的窗口标题栏。",
        };
        let detail = if style == self.window_title_bar_style {
            style_detail.to_string()
        } else {
            format!("{style_detail}重启后生效。")
        };
        groups.push((
            "窗口",
            vec![settings_row(
                "标题栏",
                Some(detail),
                div()
                    .debug_selector(|| "settings-title-bar".to_string())
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(2.))
                    .p(px(2.))
                    .rounded(px(tokens::CONTROL_RADIUS))
                    .border_1()
                    .border_color(rgba(tokens::BORDER_RGBA))
                    .child(settings_segment(
                        "settings-titlebar-custom",
                        "自绘",
                        style == TitleBarStyle::Custom,
                        |app, cx| app.set_title_bar_style(TitleBarStyle::Custom, cx),
                        cx,
                    ))
                    .child(settings_segment(
                        "settings-titlebar-system",
                        "系统",
                        style == TitleBarStyle::System,
                        |app, cx| app.set_title_bar_style(TitleBarStyle::System, cx),
                        cx,
                    ))
                    .into_any_element(),
            )],
        ));

        // 组三：数据
        let data_dir = self.data_dir.clone();
        let full_path = data_dir.display().to_string();
        let tip = full_path.clone();
        let mut data_card = vec![settings_row_element(
            "数据目录",
            Some(
                div()
                    .id("settings-data-dir")
                    .debug_selector(|| "settings-data-dir".to_string())
                    .tooltip(move |_, cx| cx.new(|_| NavigationTip(tip.clone())).into())
                    .flex()
                    .flex_row()
                    .items_center()
                    .truncate()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .font_family(super::code_font())
                    .child(middle_ellipsis(&full_path, 56))
                    .into_any_element(),
            ),
            data_dir_open_button(cx),
        )];
        if let Some(error) = &self.settings_data_dir_error {
            data_card.push(
                div()
                    .debug_selector(|| "settings-data-dir-error".to_string())
                    .w_full()
                    .px(px(4. * tokens::GRID))
                    .pb(px(2. * tokens::GRID))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DANGER))
                    .whitespace_normal()
                    .child(error.clone())
                    .into_any_element(),
            );
        }
        groups.push(("数据", data_card));

        // 组四：关于
        groups.push((
            "关于",
            vec![settings_row(
                "版本",
                None,
                div()
                    .debug_selector(|| "settings-version".to_string())
                    .flex_none()
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::MUTED))
                    .child(env!("CARGO_PKG_VERSION"))
                    .into_any_element(),
            )],
        ));

        let active = self.settings_section;
        let mut nav = rail()
            .child(rail_heading("设置"))
            .id("settings-navigation")
            .overflow_y_scroll()
            .gap(px(tokens::GRID));
        let mut sections = div()
            .id(("settings-sections", active))
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .overflow_y_scroll();
        let icons = [Icon::Settings, Icon::Window, Icon::Project, Icon::Info];
        for (index, (title, rows)) in groups.into_iter().enumerate() {
            let selected = index == active;
            nav = nav.child(super::design::controls::press_button(
                rail_item(selected)
                    .id(("settings-nav", index))
                    .debug_selector(move || format!("settings-nav-{index}"))
                    .role(Role::Button)
                    .aria_label(title)
                    .aria_selected(selected)
                    .h(px(tokens::ROW + tokens::GRID))
                    .cursor_pointer()
                    .when(!selected, |el| {
                        el.hover(|tab| tab.bg(rgba(tokens::HOVER_RGBA)))
                    })
                    .child(icons[index].draw(
                        16.,
                        if selected {
                            tokens::ACCENT
                        } else {
                            tokens::MUTED
                        },
                    ))
                    .child(title),
                cx.listener(move |app, _: &ClickEvent, _, cx| {
                    app.settings_section = index;
                    cx.notify();
                }),
            ));
            if selected {
                let mut group = div()
                    .flex_none()
                    .w_full()
                    .flex()
                    .flex_col()
                    .rounded(px(tokens::CARD_RADIUS))
                    .bg(rgb(tokens::PANEL))
                    .border_1()
                    .border_color(rgba(tokens::BORDER_RGBA));
                for (position, row) in rows.into_iter().enumerate() {
                    if position > 0 {
                        group = group.child(
                            div()
                                .mx(px(tokens::PAGE_PAD))
                                .h(px(1.))
                                .bg(rgba(tokens::BORDER_RGBA)),
                        );
                    }
                    group = group.child(row);
                }
                sections = sections
                    .gap(px(tokens::PAGE_PAD))
                    .child(
                        div()
                            .debug_selector(|| "settings-section-title".into())
                            .text_size(px(tokens::TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(group);
            }
        }
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .p(px(tokens::PAGE_PAD * 2.))
            .bg(rgb(tokens::BG))
            .text_color(rgb(tokens::TEXT))
            .child(notices.max_w(px(PAGE_MAX_WIDTH)))
            .child(sections.max_w(px(PAGE_MAX_WIDTH)));
        Workspace::new(body)
            .id("settings-page")
            .selector("settings-page")
            .rail(nav)
    }
}

fn settings_row(label: &'static str, detail: Option<String>, control: AnyElement) -> AnyElement {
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

fn settings_row_element(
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

fn settings_switch(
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
    super::design::controls::press_button(
        button,
        cx.listener(move |app, _: &ClickEvent, _, cx| toggle(app, cx)),
    )
    .into_any_element()
}

fn settings_segment(
    selector: &'static str,
    label: &'static str,
    active: bool,
    action: impl Fn(&mut HeronApp, &mut Context<HeronApp>) + 'static,
    cx: &mut Context<HeronApp>,
) -> AnyElement {
    let button = div()
        .id(selector)
        .debug_selector(move || selector.to_string())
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
        .when(active, |button| button.bg(rgb(tokens::ACCENT_SOFT)))
        .text_size(px(tokens::CAPTION))
        .font_weight(if active {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(rgb(if active {
            tokens::ACCENT
        } else {
            tokens::MUTED
        }))
        .cursor_pointer()
        .child(label);
    super::design::controls::press_button(
        button,
        cx.listener(move |app, _: &ClickEvent, _, cx| action(app, cx)),
    )
    .into_any_element()
}

fn data_dir_open_button(cx: &mut Context<HeronApp>) -> AnyElement {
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
        .hover(|style| style.bg(rgb(tokens::ACCENT_SOFT)))
        .cursor_pointer()
        .text_size(px(tokens::CAPTION))
        .text_color(rgb(tokens::ACCENT))
        .child("打开文件夹");
    super::design::controls::press_button(
        button,
        cx.listener(|app, _: &ClickEvent, _, cx| app.open_settings_data_dir(cx)),
    )
    .into_any_element()
}

/// 路径太长时保留盘符与末级目录，中间省略。
fn middle_ellipsis(raw: &str, max: usize) -> String {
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

fn open_in_file_manager(dir: &Path) -> Result<(), String> {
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
