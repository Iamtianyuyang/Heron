use super::*;
use heron_app::latex::{self, Location};

fn raster(pdf: &PdfDocument, page: usize) -> Result<Arc<RenderImage>, String> {
    rendered_page_image(
        pdf.render_page(page, RenderOptions::default())
            .map_err(|e| e.to_string())?,
    )
}
fn line_for(text: &str, offset: usize) -> usize {
    text.as_bytes()[..offset.min(text.len())]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}
fn range_for(text: &str, line: usize) -> Option<Range<usize>> {
    let mut start = 0;
    for (i, s) in text.split('\n').enumerate() {
        if i + 1 == line {
            return Some(start..start + s.len());
        }
        start += s.len() + 1;
    }
    None
}
impl HeronApp {
    pub(super) fn open_tex(&mut self, path: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.tex.insert.is_some()
            || self.tex.saving
            || self.tex.running
            || self.guard_file_composition(cx)
            || self.guard_paper_note("打开手稿", cx)
        {
            self.tex_message("请先完成当前编辑或等待编译结束", Tone::Warn, cx);
            return;
        }
        if !self.tex.draft.as_ref().is_some_and(|d| d.path == path) {
            if self.guard_tex(cx) {
                return;
            }
            let Some(session) = self.session.as_ref() else {
                return;
            };
            let file = if path == MANUSCRIPT
                && matches!(session.root().join(&path).try_exists(), Ok(false))
            {
                None
            } else {
                match EditorDocument::open_project(session, &path) {
                    Ok(file) => Some(file),
                    Err(e) => {
                        self.tex_message(e.to_string(), Tone::Error, cx);
                        return;
                    }
                }
            };
            let original = file
                .as_ref()
                .map(|f| f.text())
                .unwrap_or_else(|| TEMPLATE.into());
            let field = Field::new(original.clone(), true, w, cx);
            self.tex.draft = Some(Manuscript {
                path,
                field,
                file,
                original,
            });
            self.tex.preview = None;
            self.tex.error = None;
        }
        self.reveal_pair_side(false, cx);
        self.tex.open = true;
        self.tex.discard = false;
        self.tex.cutting = false;
        self.tex.moving = None;
        self.tex.hits.clear();
        if let Some(d) = &self.tex.draft {
            d.field.focus(w, cx)
        }
        cx.notify()
    }
    pub(super) fn close_tex(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.tex.columns.cancel();
        self.tex.widths = None;
        self.tex.open = false;
        self.tex.discard = false;
        self.tex.pair = None;
        self.tex.hits.clear();
        w.focus(&self.root_focus, cx);
        cx.notify()
    }
    pub(in crate::app) fn save_tex(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.tex.draft.as_mut() else {
            return;
        };
        let Some(session) = self.session.as_ref() else {
            return;
        };
        if d.field.state.read(cx).is_composing() {
            return;
        }
        let text = d.field.text(cx);
        let save = || -> Result<EditorDocument, String> {
            if let Some(old) = d.file.as_ref() {
                let mut file =
                    EditorDocument::open_project(session, &d.path).map_err(|e| e.to_string())?;
                if file.file_hash() != old.file_hash() {
                    return Err("手稿在磁盘上有改动，未覆盖。请核对后再保存".into());
                }
                if text != d.original {
                    let n = file.len_utf16();
                    file.replace_utf16(0..n, &normalize_line_endings(&text, file.contains_crlf()))
                        .map_err(|e| e.to_string())?;
                    file.save().map_err(|e| e.to_string())?;
                }
                Ok(file)
            } else {
                WritingContext::from_session(session)
                    .and_then(|ctx| ctx.create_manuscript(session.generation(), &text))
                    .map_err(|e| e.to_string())?;
                EditorDocument::open_project(session, &d.path).map_err(|e| e.to_string())
            }
        };
        match save() {
            Ok(file) => {
                d.file = Some(file);
                d.original = text;
                self.tex.discard = false;
                let msg = format!("已保存 {}", d.path);
                self.tex_message(msg, Tone::Success, cx)
            }
            Err(e) => self.tex_message(e, Tone::Error, cx),
        }
    }
    fn compile_tex(&mut self, cx: &mut Context<Self>) {
        if self.tex.running {
            return;
        }
        let Some(d) = &self.tex.draft else { return };
        let text = d.field.text(cx);
        let xetex = self.tex.xetex;
        self.tex.running = true;
        self.tex.error = None;
        cx.notify();
        let state = d.field.state.clone();
        let job = cx.background_executor().spawn(async move {
            let mut build = latex::compile(&text, xetex)?;
            let pdf = PdfDocument::from_bytes(std::mem::take(&mut build.pdf))
                .map_err(|e| e.to_string())?;
            let image = raster(&pdf, 0)?;
            Ok::<_, String>((text, Arc::new(build), Arc::new(pdf), image))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |app, cx| {
                if !app
                    .tex
                    .draft
                    .as_ref()
                    .is_some_and(|d| d.field.state == state)
                {
                    return;
                }
                app.tex.running = false;
                match result {
                    Ok((text, build, pdf, image)) => {
                        app.tex.preview = Some(Preview {
                            text,
                            build,
                            pdf,
                            image,
                            page: 0,
                            zoom: app.tex.preview.as_ref().map_or(1., |p| p.zoom),
                            spot: None,
                            scroll: ScrollHandle::new(),
                        })
                    }
                    Err(e) => app.tex.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn navigate_tex(
        &mut self,
        page: usize,
        point: Option<Location>,
        sync: bool,
        cx: &mut Context<Self>,
    ) {
        if self.tex.running {
            return;
        }
        let (Some(d), Some(p)) = (&self.tex.draft, &self.tex.preview) else {
            return;
        };
        if sync && (p.text != d.field.text(cx) || self.tex.error.is_some()) {
            self.tex_message("PDF 已过期，请重新编译", Tone::Warn, cx);
            return;
        }
        let line = line_for(&p.text, d.field.state.read(cx).selected_range().start);
        let build = p.build.clone();
        let pdf = p.pdf.clone();
        let previous = p.page;
        let expected = p.build.clone();
        self.tex.running = true;
        cx.notify();
        let job = cx.background_executor().spawn(async move {
            let (target, spot, back) = if let Some(pos) = point {
                (page, Some(pos), Some(build.source_line(pos)?))
            } else if sync {
                let pos = build.locate(line)?;
                (pos.page - 1, Some(pos), None)
            } else {
                (page, None, None)
            };
            let image = if target != previous {
                Some(raster(&pdf, target)?)
            } else {
                None
            };
            Ok::<_, String>((target, spot, back, image))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |app, cx| {
                let (Some(p), Some(d)) = (&mut app.tex.preview, &app.tex.draft) else {
                    return;
                };
                if !Arc::ptr_eq(&expected, &p.build) {
                    return;
                }
                app.tex.running = false;
                if sync && d.field.text(cx) != p.text {
                    cx.notify();
                    return;
                }
                match result {
                    Ok((target, spot, back, image)) => {
                        if let Some(image) = image {
                            p.image = image
                        }
                        p.page = target;
                        p.spot = spot;
                        let viewport = p.scroll.bounds().size;
                        let y = spot.map_or(0., |pos| pos.y / p.pdf.pages()[target].width);
                        p.scroll.set_offset(gpui::point(
                            px(0.),
                            (viewport.height * 0.4 - (viewport.width - px(20.)) * p.zoom * y)
                                .min(px(0.)),
                        ));
                        if let Some(range) = back.and_then(|n| range_for(&p.text, n)) {
                            d.field
                                .state
                                .update(cx, |s, cx| s.set_selections(vec![(range, false)], cx));
                        }
                        cx.notify()
                    }
                    Err(e) => app.tex_message(e, Tone::Warn, cx),
                }
            });
        })
        .detach()
    }
    pub(in crate::app) fn tex_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(d) = &self.tex.draft else {
            return div().into_any_element();
        };
        let text = d.field.text(cx);
        let dirty = d.original != text || d.file.is_none();
        let triple = self.tex.widths;
        let panel = div()
            .flex_1()
            .min_h(px(0.))
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                row()
                    .flex_wrap()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(div().flex_1().truncate().child(format!(
                        "{}{}",
                        d.path,
                        if dirty { " · 未保存" } else { "" }
                    )))
                    .when(d.original != text || self.tex.error.is_some(), |bar| {
                        bar.child(tool(
                            "tex-discard",
                            "放弃改动",
                            false,
                            cx,
                            |a, _, cx| {
                                a.tex.discard = true;
                                cx.notify()
                            },
                        ))
                    })
                    .child(tool("tex-save", "保存", false, cx, |a, _, cx| {
                        a.save_tex(cx)
                    }))
                    .when(self.reading_pair.is_some(), |r| {
                        r.child(tool(
                            "tex-connect",
                            "关联代码",
                            self.tex.pair.is_some(),
                            cx,
                            |a, _, cx| a.bind_passage(cx),
                        ))
                    })
                    .child(tool(
                        "tex-engine",
                        if self.tex.xetex {
                            "XeLaTeX"
                        } else {
                            "pdfLaTeX"
                        },
                        false,
                        cx,
                        |a, _, cx| {
                            a.tex.xetex = !a.tex.xetex;
                            cx.notify()
                        },
                    ))
                    .child(tool(
                        "tex-build",
                        if self.tex.running {
                            "处理中…"
                        } else {
                            "编译"
                        },
                        true,
                        cx,
                        |a, _, cx| a.compile_tex(cx),
                    ))
                    .child(tool("tex-close", "× 关闭", false, cx, |a, w, cx| {
                        a.close_tex(w, cx)
                    })),
            )
            .when(self.tex.discard, |panel| {
                panel.child(
                    row()
                        .flex_wrap()
                        .bg(rgb(tokens::SIDEBAR))
                        .child("放弃本次未保存的改动及预览？")
                        .child(tool("tex-keep", "继续编辑", false, cx, |a, _, cx| {
                            a.tex.discard = false;
                            cx.notify()
                        }))
                        .child(tool("tex-drop", "确认放弃", false, cx, |a, w, cx| {
                            if a.tex.saving {
                                return;
                            }
                            a.close_tex(w, cx);
                            a.tex.running = false;
                            a.tex.draft = None;
                            a.tex.preview = None;
                            a.tex.error = None;
                        })),
                )
            })
            .when(
                self.tex.columns.enabled && triple.is_none() && self.reading_pair.is_some(),
                |panel| panel.child(row().child("空间不足，暂时上下排列")),
            );
        let editor = div()
            .debug_selector(|| "tex-source-pane".into())
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_hidden()
            .when_some(triple, |b, t| b.flex_none().w(t.source).h_full())
            .when(triple.is_none(), |b| b.flex_1().w_full())
            .child(d.field.view(
                "LaTeX 手稿",
                self.paired_code_size(),
                tokens::source_leading(self.paired_code_size()),
            ));
        let mut body = div()
            .flex()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_hidden()
            .when(triple.is_none(), |b| b.flex_col())
            .child(editor);
        let mut preview = div()
            .debug_selector(|| "tex-pdf-pane".into())
            .flex()
            .flex_col()
            .min_h(px(0.))
            .min_w(px(0.))
            .overflow_hidden()
            .when(triple.is_some() || self.tex.preview.is_some(), |p| {
                p.flex_1()
            })
            .when(triple.is_some(), |p| {
                p.h_full().border_l_1().border_color(rgb(BORDER))
            })
            .when(triple.is_none(), |p| {
                p.w_full().border_t_1().border_color(rgb(BORDER))
            });
        if let Some(e) = &self.tex.error {
            preview = preview.child(
                div()
                    .flex_none()
                    .min_w(px(0.))
                    .id("tex-error")
                    .w_full()
                    .max_h(px(3. * tokens::ROW))
                    .overflow_y_scroll()
                    .bg(rgb(tokens::DANGER_SOFT))
                    .border_l_2()
                    .border_color(rgb(tokens::DANGER))
                    .px(px(tokens::GRID * 2.))
                    .py(px(tokens::GRID))
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::DANGER))
                    .child(div().w_full().child(e.clone())),
            )
        }
        if let Some(p) = &self.tex.preview {
            let count = p.pdf.page_count();
            let index = p.page;
            let stale = p.text != text || self.tex.error.is_some();
            let info = p.pdf.pages()[index];
            let image = div()
                .relative()
                .w(relative(p.zoom))
                .aspect_ratio(info.width / info.height)
                .bg(rgb(PANEL))
                .child(
                    img(p.image.clone())
                        .absolute()
                        .size_full()
                        .object_fit(gpui::ObjectFit::Fill),
                )
                .when_some(p.spot, |page, pos| {
                    page.child(
                        div()
                            .absolute()
                            .top(relative(pos.y / info.height))
                            .left(relative(pos.x / info.width))
                            .size(px(9.))
                            .rounded_full()
                            .bg(rgb(ACCENT)),
                    )
                })
                .when(!stale, |page| {
                    page.child(
                        gpui::canvas(|bounds, _, _| bounds, {
                            let entity = cx.entity();
                            move |_, bounds: Bounds<Pixels>, w, _| {
                                let entity = entity.clone();
                                let visible = bounds.intersect(&w.content_mask().bounds);
                                w.on_mouse_event(move |e: &gpui::MouseDownEvent, phase, _, cx| {
                                    if phase.bubble()
                                        && e.button == MouseButton::Left
                                        && visible.contains(&e.position)
                                    {
                                        let x = (e.position.x - bounds.left()) / bounds.size.width
                                            * info.width;
                                        let y = (e.position.y - bounds.top()) / bounds.size.height
                                            * info.height;
                                        entity.update(cx, |a, cx| {
                                            a.navigate_tex(
                                                index,
                                                Some(Location {
                                                    page: index + 1,
                                                    x,
                                                    y,
                                                }),
                                                true,
                                                cx,
                                            )
                                        });
                                    }
                                })
                            }
                        })
                        .absolute()
                        .size_full(),
                    )
                });
            preview = preview
                .child(
                    row()
                        .flex_wrap()
                        .bg(rgb(tokens::SIDEBAR))
                        .child(
                            div()
                                .when(stale, |d| {
                                    d.text_color(rgb(tokens::WARN))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                })
                                .child(if stale {
                                    "PDF 已过期，请重新编译"
                                } else {
                                    "PDF · 点击回源"
                                }),
                        )
                        .child(tool("tex-sync", "定位选区", false, cx, |a, _, cx| {
                            a.navigate_tex(0, None, true, cx)
                        }))
                        .when(index > 0, |b| {
                            b.child(tool("tex-prev", "‹", false, cx, move |a, _, cx| {
                                a.navigate_tex(index - 1, None, false, cx)
                            }))
                        })
                        .child(format!("{} / {count}", index + 1))
                        .when(index + 1 < count, |b| {
                            b.child(tool("tex-next", "›", false, cx, move |a, _, cx| {
                                a.navigate_tex(index + 1, None, false, cx)
                            }))
                        })
                        .child(div().flex_1())
                        .children(
                            [
                                ("tex-smaller", "−".to_string(), -0.25),
                                (
                                    "tex-fit",
                                    if p.zoom == 1. {
                                        "适宽".into()
                                    } else {
                                        format!("{:.0}%", p.zoom * 100.)
                                    },
                                    0.,
                                ),
                                ("tex-larger", "＋".to_string(), 0.25),
                            ]
                            .into_iter()
                            .map(|(id, label, change)| {
                                tool(id, label, false, cx, move |a, _, cx| {
                                    if let Some(p) = &mut a.tex.preview {
                                        let old = p.zoom;
                                        p.zoom = if change == 0. {
                                            1.
                                        } else {
                                            (p.zoom + change).clamp(1., 3.)
                                        };
                                        let off = p.scroll.offset();
                                        p.scroll.set_offset(point(
                                            if p.zoom == 1. {
                                                px(0.)
                                            } else {
                                                off.x * (p.zoom / old)
                                            },
                                            off.y * (p.zoom / old),
                                        ));
                                        cx.notify()
                                    }
                                })
                            }),
                        ),
                )
                .child(
                    div()
                        .id("tex-preview")
                        .track_scroll(&p.scroll)
                        .flex_1()
                        .min_h(px(0.))
                        .overflow_scroll()
                        .bg(rgb(tokens::PAPER_DESK))
                        .p(px(10.))
                        .child(image),
                )
        } else {
            preview = preview
                .bg(rgb(tokens::PAPER_DESK))
                .child(
                    row()
                        .flex_wrap()
                        .bg(rgb(tokens::SIDEBAR))
                        .child("本机 TeX · 仅编译可信的单文件手稿"),
                )
                .when(triple.is_some(), |b| {
                    b.child(
                        div()
                            .flex_1()
                            .min_h(px(0.))
                            .p(px(tokens::PAGE_PAD))
                            .text_size(px(tokens::CAPTION))
                            .text_color(rgb(MUTED))
                            .child(if self.tex.running {
                                crate::app::design::motion::appear(
                                    div().id("tex-preview-running").child("正在编译…"),
                                    "tex-preview-running-fade",
                                    cx,
                                )
                            } else {
                                crate::app::design::motion::appear(
                                    div().id("tex-preview-empty").child("编译后在这里查看 PDF"),
                                    "tex-preview-empty-fade",
                                    cx,
                                )
                            }),
                    )
                })
        }
        body = body.child(preview);
        panel
            .child(body)
            .children(self.tex_targets(cx))
            .into_any_element()
    }
}
