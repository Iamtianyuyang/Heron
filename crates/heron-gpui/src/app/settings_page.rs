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
const TOOL_LABELS: [&str; 4] = ["剪刀", "扎带", "编号标签", "便签"];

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

    /// 先落盘再改字号：写失败时保留原值，界面与实际配置不会漂移。
    pub(in crate::app) fn set_code_font_size(&mut self, size: Option<u8>, cx: &mut Context<Self>) {
        match heron_app::settings::save_code_font_size(&self.data_dir, size) {
            Ok(()) => {
                self.code_font = size.map(f32::from);
                self.settings_error = None;
                self.settings_damaged = false;
            }
            Err(error) => {
                self.settings_error = Some(format!("设置未能保存，已恢复原值：{error}"));
            }
        }
        cx.notify();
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
                    "代码字号",
                    Some("只作用于代码编辑器，论文与 PDF 版式保持不变。".into()),
                    div()
                        .flex()
                        .gap(px(2.))
                        .children(
                            [
                                (None, "自动"),
                                (Some(11), "11"),
                                (Some(12), "12"),
                                (Some(13), "13"),
                                (Some(14), "14"),
                                (Some(16), "16"),
                                (Some(18), "18"),
                                (Some(20), "20"),
                            ]
                            .into_iter()
                            .map(|(value, label)| {
                                let selector = match value {
                                    Some(size) => format!("code-font-{size}"),
                                    None => "code-font-auto".to_string(),
                                };
                                settings_segment(
                                    selector,
                                    label,
                                    self.code_font == value.map(f32::from),
                                    move |app, cx| app.set_code_font_size(value, cx),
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

        // 组五：个性化。以序号 4 保存，显示时排在通用之后，旧的选中序号保持不变。
        groups.push((
            "个性化",
            vec![
                div()
                    .flex_none()
                    .w_full()
                    .px(px(4. * tokens::GRID))
                    .pt(px(tokens::PAGE_PAD))
                    .pb(px(tokens::GRID))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(tokens::BODY))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(tokens::TEXT))
                            .child("工具样式"),
                    )
                    .child(
                        div()
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(tokens::MUTED))
                            .whitespace_normal()
                            .child(
                                "可分别导入透明 PNG，或从四格图中取用对应位置。单张不超过 8 MiB。",
                            ),
                    )
                    .into_any_element(),
                self.tool_style_row(0, cx),
                self.tool_style_row(1, cx),
                self.tool_style_row(2, cx),
                self.tool_style_row(3, cx),
            ],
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
        let icons = [
            Icon::Settings,
            Icon::Window,
            Icon::Project,
            Icon::Info,
            Icon::Write,
        ];
        let mut ordered = groups.into_iter().enumerate().collect::<Vec<_>>();
        ordered[1..].rotate_right(1);
        for (index, (title, rows)) in ordered {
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
                    .bg(rgb(tokens::PANEL))
                    .border_t_1()
                    .border_b_1()
                    .border_color(rgba(tokens::BORDER_RGBA));
                for (position, row) in rows.into_iter().enumerate() {
                    if position > 0 {
                        group = group.child(div().w_full().h(px(1.)).bg(rgba(tokens::BORDER_RGBA)));
                    }
                    group = group.child(row);
                }
                sections = sections
                    .gap(px(tokens::PAGE_PAD))
                    .child(super::design::motion::appear(
                        div()
                            .debug_selector(|| "settings-section-title".into())
                            .pl(px(tokens::PAGE_PAD))
                            .text_size(px(tokens::TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                        ("settings-enter", active),
                        cx,
                    ))
                    .child(group);
            }
        }
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .p(px(tokens::PAGE_PAD * 2.))
            .bg(rgb(tokens::PANEL))
            .text_color(rgb(tokens::TEXT))
            .child(notices.max_w(px(PAGE_MAX_WIDTH)))
            .child(sections.max_w(px(PAGE_MAX_WIDTH)));
        Workspace::new(body)
            .id("settings-page")
            .selector("settings-page")
            .rail(nav)
    }

    /// 单个工具皮肤：当前图标预览、内置/自定义切换与本地 PNG 导入。
    fn tool_style_row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let library = &self.tool_library[index];
        let selected = library.key.clone();
        let has_custom = library.custom.is_some();
        let importing = self.tool_importing == Some(index);
        let preview = match library.pack.as_ref() {
            Some(pack) => div()
                .flex_none()
                .w(px(60.))
                .h(px(42.))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    gpui::img(pack.icons[index].clone())
                        .w(px(60.))
                        .h(px(42.))
                        .object_fit(gpui::ObjectFit::Contain),
                )
                .into_any_element(),
            None => {
                let mut preview = div()
                    .flex_none()
                    .relative()
                    .w(px(60.))
                    .h(px(42.))
                    .debug_selector(move || format!("skin-{index}-line-preview"))
                    .child(
                        gpui::canvas(
                            |_, _, _| (),
                            move |bounds, _, window, _| {
                                let center = bounds.center();
                                match index {
                                    0 => super::tool_motion::scissors(window, center, 0., None),
                                    1 => super::tool_motion::buckle(
                                        window,
                                        gpui::Bounds::new(
                                            gpui::point(center.x + px(6.), center.y - px(7.)),
                                            gpui::size(px(0.), px(14.)),
                                        ),
                                        0.15,
                                        None,
                                    ),
                                    2 => {
                                        let side = px(26.);
                                        let tag = gpui::Bounds::new(
                                            gpui::point(center.x - side / 2., center.y - side / 2.),
                                            gpui::size(side, side),
                                        );
                                        window.paint_quad(
                                            gpui::fill(tag, rgb(tokens::PANEL))
                                                .border_widths(px(1.))
                                                .border_color(rgb(tokens::MUTED))
                                                .corner_radii(px(4.)),
                                        );
                                        super::tool_motion::curl(window, tag, 0., tokens::MUTED);
                                    }
                                    _ => {
                                        let side = px(26.);
                                        super::tool_motion::clip(
                                            window,
                                            gpui::Bounds::new(
                                                gpui::point(
                                                    center.x - side / 2.,
                                                    center.y - px(10.),
                                                ),
                                                gpui::size(side, px(20.)),
                                            ),
                                            1.,
                                            None,
                                        );
                                    }
                                }
                            },
                        )
                        .absolute()
                        .size_full(),
                    );
                if index == 2 {
                    preview = preview.child(
                        div()
                            .absolute()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(11.))
                            .text_color(rgb(tokens::TEXT))
                            .child("1"),
                    );
                }
                preview.into_any_element()
            }
        };
        let mut skins = vec![
            ("brass", "黄铜"),
            ("sage", "青瓷"),
            ("titanium", "钛灰"),
            ("plain", "线稿"),
        ];
        if has_custom {
            skins.insert(0, ("custom", "自定义"));
        }
        let mut segments = div()
            .flex()
            .flex_wrap()
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .justify_end()
            .gap(px(tokens::GRID));
        for (style, label) in skins {
            let key = style.to_string();
            segments = segments.child(settings_segment(
                format!("skin-{index}-{style}"),
                label,
                selected == style,
                move |app, cx| {
                    if app.tool_importing.is_some() {
                        return;
                    }
                    match app.tool_library[index].choose(&app.data_dir, &key) {
                        Ok(()) => app.settings_error = None,
                        Err(error) => app.settings_error = Some(format!("皮肤未能切换：{error}")),
                    }
                    cx.notify();
                },
                cx,
            ));
        }
        segments = segments.child(settings_segment(
            format!("skin-{index}-import"),
            if importing {
                "正在导入…"
            } else {
                "导入 PNG"
            },
            importing,
            move |app, cx| app.start_tool_skin_import(index, cx),
            cx,
        ));
        div()
            .w_full()
            .min_h(px(ROW_MIN_HEIGHT))
            .px(px(4. * tokens::GRID))
            .py(px(tokens::GRID))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(3. * tokens::GRID))
            .child(preview)
            .child(
                div()
                    .flex_none()
                    .text_size(px(tokens::BODY))
                    .text_color(rgb(tokens::TEXT))
                    .child(TOOL_LABELS[index]),
            )
            .child(segments)
            .into_any_element()
    }

    /// 通过文件选择器导入自定义皮肤；读取与解码在后台执行，失败时保留当前皮肤。
    fn start_tool_skin_import(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.tool_importing.is_some() {
            return;
        }
        self.tool_importing = Some(index);
        let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择工具皮肤图片".into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = match receiver.await {
                Ok(Ok(Some(mut paths))) => paths.pop(),
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(error)) => {
                    let _ = this.update(cx, |app, cx| {
                        app.tool_importing = None;
                        app.settings_error = Some(format!("无法选择图片：{error}"));
                        cx.notify();
                    });
                    return;
                }
            };
            let Some(path) = picked else {
                let _ = this.update(cx, |app, cx| {
                    app.tool_importing = None;
                    cx.notify();
                });
                return;
            };
            let read = cx
                .background_executor()
                .spawn(async move { crate::app::tool_skins::library::read_pack(&path, index) })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.tool_importing = None;
                match read {
                    Ok((bytes, pack)) => {
                        match app.tool_library[index].install(&app.data_dir, &bytes, pack) {
                            Ok(()) => app.settings_error = None,
                            Err(error) => {
                                app.settings_error = Some(format!("皮肤未能导入：{error}"))
                            }
                        }
                    }
                    Err(error) => app.settings_error = Some(format!("皮肤未能导入：{error}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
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
        .hover(|style| style.bg(rgba(tokens::HOVER_RGBA)))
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
