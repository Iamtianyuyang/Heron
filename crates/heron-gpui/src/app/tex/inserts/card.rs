use super::*;

impl HeronApp {
    pub(super) fn insert_card(
        &self,
        hit: Hit,
        editing: bool,
        formula: &heron_markdown::MathFormula,
        mut style: super::formula::PaperType,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Record::Formula {
            text,
            mode,
            targets,
        } = &hit.record
        else {
            return div().into_any_element();
        };
        let id = hit.id.clone();
        let font = style.font;
        let visible = style.visible;
        let folded = !editing && self.tex.folded.contains(&id);
        let reading = !editing && !folded;
        let compact = reading && self.tex.show_tools.as_ref() != Some(&id);
        let margin_tools = compact && *mode == Mode::Rendered && targets.is_empty();
        if margin_tools {
            style.available -= px(40.);
        }
        let mut header = row().px(px(0.)).py(px(0.)).flex_wrap();
        for (i, t) in targets.iter().enumerate() {
            let target = t.clone();
            let label = if t.live(self) {
                t.label()
            } else {
                format!("待核对 {}", t.label())
            };
            header = header.child(tool(
                format!("tex-jump-{id}-{i}"),
                label,
                true,
                cx,
                move |a, w, cx| a.jump_target(&target, w, cx),
            ));
            if editing {
                header = header.child(tool(
                    format!("tex-unlink-{id}-{i}"),
                    "×",
                    false,
                    cx,
                    move |a, _, cx| {
                        if let Some(d) = a.tex.insert.as_mut().filter(|d| i < d.targets.len()) {
                            d.targets.remove(i);
                            cx.notify()
                        }
                    },
                ));
            }
        }
        header = header.child(div().flex_1());
        if !folded && !compact {
            for (m, label) in [
                (Mode::Source, "LaTeX"),
                (Mode::Rendered, "渲染"),
                (Mode::Both, "两者"),
            ] {
                let current = hit.clone();
                header = header.child(tool(
                    format!("tex-mode-{id}-{m:?}"),
                    label,
                    *mode == m,
                    cx,
                    move |a, _, cx| {
                        if !editing && a.tex.insert.is_some() {
                            a.tex_message("请先完成当前编辑", Tone::Warn, cx);
                            return;
                        }
                        if editing {
                            if let Some(d) = a.tex.insert.as_mut() {
                                d.mode = m;
                                cx.notify()
                            }
                        } else if let Record::Formula { text, targets, .. } = &current.record {
                            let Some(s) = &a.session else { return };
                            let body = Record::Formula {
                                text: text.clone(),
                                mode: m,
                                targets: targets.clone(),
                            }
                            .body();
                            a.write_tex(
                                StickyChange::Edit {
                                    id: current.id.clone(),
                                    body,
                                },
                                s.sticky_stamp(),
                                false,
                                cx,
                            )
                        }
                    },
                ))
            }
        }
        if !editing && (!compact || *mode != Mode::Rendered) {
            let target = hit.clone();
            header = header.child(insert_option_tool(
                format!("tex-edit-{id}"),
                "编辑",
                "编辑插入内容",
                compact,
                cx,
                move |a, w, cx| a.begin_insert(target.anchor.clone(), Some(target.clone()), w, cx),
            ));
        }
        if !editing && !compact {
            let key = id.clone();
            let fold = id.clone();
            header = header
                .child(tool(
                    format!("tex-move-{id}"),
                    "移动",
                    false,
                    cx,
                    move |a, _, cx| {
                        if a.tex.insert.is_none() {
                            a.tex.cutting = true;
                            a.tex.moving = Some(key.clone());
                            a.tex_message("点击新的插入位置", Tone::Info, cx)
                        }
                    },
                ))
                .child(tool(
                    format!("tex-fold-{id}"),
                    if folded { "展开" } else { "收起" },
                    false,
                    cx,
                    move |a, _, cx| {
                        if !a.tex.folded.remove(&fold) {
                            a.tex.folded.insert(fold.clone());
                        }
                        cx.notify()
                    },
                ))
        }
        if reading {
            // A saved insert reads quietly: the card body stays untouched and
            // only the way back into editing plus one entry sits on the header.
            let key = id.clone();
            let label = if !compact {
                "完成"
            } else if *mode == Mode::Rendered {
                "···"
            } else {
                "更多"
            };
            header = header.child(insert_option_tool(
                format!("tex-options-{id}"),
                label,
                if compact {
                    "插入内容的更多操作"
                } else {
                    "收起插入操作"
                },
                compact,
                cx,
                move |a, _, cx| {
                    a.tex.show_tools = compact.then(|| key.clone());
                    cx.notify()
                },
            ));
        }
        let mut card = div()
            .relative()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .px(px(14.))
            .py(px(6.))
            .gap(px(tokens::GRID))
            .bg(rgb(PANEL))
            .when(!compact, |b| b.border_y_1().border_color(rgb(tokens::LINE)))
            // The compact source toolbar gains its 1px rules when it expands;
            // reserving invisible edges keeps the paper from shifting a pixel.
            .when(compact && *mode != Mode::Rendered, |b| {
                b.border_y_1().border_color(rgb(PANEL))
            })
            .text_size(px(tokens::CAPTION))
            .when(margin_tools, |b| b.min_h(px(38.)).px(px(34.)))
            .child(if margin_tools {
                header.absolute().right(px(4.) + visible.right).top(px(5.))
            } else {
                visible.fit(header)
            })
            .when(!editing || !self.insert_needs_confirmation(cx), |b| {
                b.child(self.tex_port(targets.clone(), tokens::ACCENT, cx))
            });
        if !folded {
            if *mode != Mode::Rendered {
                if let Some(d) = self.tex.insert.as_ref().filter(|_| editing) {
                    let width =
                        (f32::from(style.available - visible.left - visible.right) - 20.).max(1.);
                    let line = tokens::paper_leading(font);
                    let rows = text
                        .lines()
                        .map(|s| {
                            ((s.chars()
                                .map(|c| if c.is_ascii() { 1 } else { 2 })
                                .sum::<usize>() as f32
                                * font
                                * 0.62)
                                / width)
                                .ceil()
                                .max(1.)
                        })
                        .sum::<f32>();
                    card = card.child(
                        visible
                            .fit(div())
                            .debug_selector(|| "tex-source-editor".into())
                            .h(px((rows * line + 26.).clamp(74., 320.)))
                            .bg(rgb(tokens::CODE_RAIL))
                            .rounded(px(tokens::GRID))
                            .overflow_hidden()
                            .child(d.field.view("插入 LaTeX", font, line)),
                    )
                } else {
                    card = card.child(
                        visible
                            .fit(div())
                            .debug_selector(|| "tex-source-text".into())
                            .font_family(code_font())
                            .text_size(px(font))
                            .line_height(px(tokens::paper_leading(font)))
                            .child(text.clone()),
                    )
                }
            }
            if *mode != Mode::Source {
                card = card.child(super::formula::preview(
                    (text, formula),
                    style,
                    &id,
                    self.tex.actual_size.get(&id).cloned(),
                    window,
                    cx,
                ))
            }
        }
        if editing {
            let changed = self.insert_needs_confirmation(cx);
            card = card.child(
                visible
                    .fit(row())
                    .px(px(0.))
                    .flex_wrap()
                    .when(self.reading_pair.is_some(), |r| {
                        r.child(tool(
                            "tex-bind",
                            "关联代码",
                            self.tex.pair.is_some(),
                            cx,
                            |a, _, cx| {
                                a.tex.pair = if a.tex.pair.is_some() {
                                    None
                                } else {
                                    Some(Binding::Formula)
                                };
                                cx.notify()
                            },
                        ))
                    })
                    .child(div().flex_1())
                    .child(tool("tex-cancel", "取消", false, cx, |a, w, cx| {
                        if !a.tex.saving {
                            a.tex.insert = None;
                            a.tex.pair = None;
                            w.focus(&a.root_focus, cx);
                            cx.notify()
                        }
                    }))
                    .child(tool(
                        "tex-store",
                        if self.tex.saving {
                            "保存中…"
                        } else if changed {
                            "确认原关联并保存"
                        } else {
                            "保存"
                        },
                        true,
                        cx,
                        |a, _, cx| a.save_insert(cx),
                    )),
            )
        }
        if self.tex.reveal.as_deref() == Some(&id) {
            let entity = cx.entity();
            card = card.child(
                gpui::canvas(
                    move |bounds, w, _| {
                        let entity = entity.clone();
                        w.on_next_frame(move |_, cx| {
                            entity.update(cx, |a, cx| {
                                if a.tex.reveal.as_deref() != Some(&id) {
                                    return;
                                }
                                a.tex.reveal = None;
                                let scroll = &a.tex.scroll;
                                let offset = scroll.offset().y + scroll.bounds().top()
                                    - bounds.top()
                                    + px(50.);
                                scroll.set_offset(point(scroll.offset().x, offset.min(px(0.))));
                                cx.notify()
                            })
                        })
                    },
                    |_, _, _, _| (),
                )
                .absolute()
                .size_full(),
            )
        }
        if editing && hit.id.is_empty() && self.tool_effects.cut.is_some() {
            let start = self.tool_effects.cut;
            let skin = self.tool_library[0].pack.clone();
            card = card.child(
                gpui::canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        let p = crate::app::tool_motion::progress(start, 420., window, cx);
                        if p < 1. {
                            crate::app::tool_motion::scissors(
                                window,
                                point(
                                    bounds.left()
                                        + px(28.)
                                        + (bounds.size.width - px(56.)).max(px(0.)) * 0.60 * p,
                                    bounds.top() + px(11.),
                                ),
                                p,
                                skin.as_ref(),
                            );
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        }
        card.into_any_element()
    }
}
