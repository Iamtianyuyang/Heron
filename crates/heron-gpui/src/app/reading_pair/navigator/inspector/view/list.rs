use super::*;

#[derive(Default)]
pub(in crate::app::reading_pair::navigator::inspector) struct Links {
    version: Option<(u64, u64, u64, bool)>,
    indices: Vec<(usize, usize)>,
}

impl Links {
    fn refresh(&mut self, app: &HeronApp, notes_only: bool) -> usize {
        let (Some(session), Some(pair), Some(paper)) =
            (&app.session, &app.reading_pair, &app.document)
        else {
            return 0;
        };
        let version = (
            session.generation(),
            session.state().registry_revision,
            app.pdf_generation,
            notes_only,
        );
        if self.version != Some(version) {
            let file = &session.registry().file;
            let regions: HashMap<_, _> = file
                .regions
                .iter()
                .enumerate()
                .filter(|(_, region)| !region.muted && region.theory.path == paper.path)
                .map(|(index, region)| (region.id.as_str(), index))
                .collect();
            self.indices.clear();
            for (index, link) in file.links.iter().enumerate() {
                if link.muted
                    || link.code.path != pair.path
                    || link.theory.path != paper.path
                    || (notes_only && link.note.trim().is_empty())
                {
                    continue;
                }
                if let Some(region) = link.region_id.as_deref().and_then(|id| regions.get(id)) {
                    self.indices.push((index, *region));
                }
            }
            self.version = Some(version);
        }
        self.indices.len()
    }
}

impl Controls<'_> {
    pub(super) fn list(&self, cx: &mut Context<HeronApp>) -> Option<AnyElement> {
        let event = self.event.clone()?;
        let cache = &self.app.reading_pair.as_ref()?.navigator.inspector;
        let count = cache.links.borrow_mut().refresh(self.app, cache.notes_only);
        if count == 0 && !cache.notes_only {
            return None;
        }
        let filter = event.clone();
        let heading = row()
            .bg(rgb(tokens::BG))
            .px(px(tokens::PAGE_PAD))
            .h(px(9. * GRID))
            .child(label("当前论文 ↔ 当前源码").flex_1())
            .child(caption(count.to_string()))
            .child(
                keyboard(button(
                    "有批注",
                    "pair-inspector-filter",
                    move |app, window, cx| {
                        if !app.inspector_event_current(&filter) || app.guard_panel_toggle(cx) {
                            return;
                        }
                        if let Some(pair) = &mut app.reading_pair {
                            let cache = &mut pair.navigator.inspector;
                            cache.entrance.get_mut().sample(&[], window, cx);
                            cache.notes_only = !cache.notes_only;
                            cache.scope = Arc::default();
                            cache
                                .scroll
                                .scroll_to_item_strict(0, gpui::ScrollStrategy::Top);
                            cx.notify();
                        }
                    },
                    cx,
                ))
                .aria_label("仅显示有批注的关联")
                .accessibility_id("pair-inspector-filter")
                .aria_selected(cache.notes_only)
                .when(cache.notes_only, |button| {
                    button
                        .bg(rgb(tokens::ACCENT_SOFT))
                        .text_color(rgb(tokens::ACCENT))
                }),
            );
        let mut panel = div()
            .debug_selector(|| "pair-inspector-list".into())
            .flex_none()
            .w_full()
            .border_t_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .child(heading);
        if count == 0 {
            panel = panel.child(caption("暂无关联批注").px(px(4. * GRID)).pb(px(3. * GRID)));
        } else {
            let processor = cx.processor(move |app, range: Range<usize>, window, cx| {
                app.inspector_rows(&event, range, window, cx)
            });
            panel = panel.child(
                uniform_list("pair-inspector-links", count, processor)
                    .w_full()
                    .h(px(10. * GRID * count.min(5) as f32))
                    .track_scroll(&cache.scroll),
            );
        }
        Some(panel.into_any_element())
    }
}

impl HeronApp {
    pub(in crate::app::reading_pair::navigator::inspector) fn inspector_visible_keys(
        &self,
        range: Range<usize>,
    ) -> Vec<ElementId> {
        range
            .take(8)
            .filter_map(|index| self.inspector_row(index))
            .map(|(link, _)| link.id.clone().into())
            .collect()
    }

    fn inspector_row(&self, index: usize) -> Option<(&Link, &Region)> {
        let pair = self.reading_pair.as_ref()?;
        let paper = self.document.as_ref()?;
        let cache = &pair.navigator.inspector;
        let (slot, block) = *cache.links.borrow().indices.get(index)?;
        let file = &self.session.as_ref()?.registry().file;
        let link = file.links.get(slot)?;
        let region = file.regions.get(block)?;
        (!link.muted
            && !region.muted
            && link.region_id.as_ref() == Some(&region.id)
            && link.code.path == pair.path
            && link.theory.path == paper.path
            && region.theory.path == paper.path
            && (!cache.notes_only || !link.note.trim().is_empty()))
        .then_some((link, region))
    }

    fn inspector_rows(
        &self,
        event: &Arc<Event>,
        range: Range<usize>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(pair) = &self.reading_pair else {
            return Vec::new();
        };
        let cache = &pair.navigator.inspector;
        let enabled = self.inspector_event_current(event) && self.inspector_rows_enabled(cx);
        let opacity = if range.len() > 1 {
            let keys = self.inspector_visible_keys(range.clone());
            cache.entrance.borrow_mut().sample(&keys, window, cx)
        } else {
            [1.; 8]
        };
        range
            .enumerate()
            .filter_map(|(slot, index)| {
                let (link, region) = self.inspector_row(index)?;
                let id = link.id.clone();
                let current = self.selected_code_id().is_none()
                    && self.selected_link.as_ref() == Some(&id)
                    && self.selected_region.as_ref() == Some(&region.id);
                let route = current.then(|| self.inspector_route()).flatten();
                let mut title = paper_title(region, route);
                if title == filename(&region.theory.path) {
                    if let Some(caption) = self
                        .passage_caption(region)
                        .filter(|value| content::meaningful(value, region))
                    {
                        title = caption;
                    }
                }
                // Only resolve the few visible rows. Rows outside the current
                // selection can also have verified symbols in this file.
                let mut target = Target::new(&link.code, route);
                if matches!(route, None | Some(Route::OffPage { .. })) {
                    if let Some(lines) = self.verified_source_lines(link) {
                        if lines != (link.code.start, link.code.end) {
                            target.range = line_range(lines);
                        }
                        if target.name == target.file {
                            if let Some(symbol) = self.route_symbol(link, lines) {
                                target.name = symbol;
                            }
                        }
                    }
                }
                let source = target.description(&link.code.path);
                let page = page_label(region);
                let paper = match &page {
                    Some(page) => format!("{}，{page}", region.theory.path),
                    None => region.theory.path.clone(),
                };
                let location = match page {
                    Some(page) => format!("{page} · {}", target.name),
                    None => target.name.to_owned(),
                };
                let name = row_name(&title, &paper, &source, &id, enabled);
                let tip = format!("{title}，{paper}，{source}");
                let selector = format!("pair-inspector-link-{id}");
                let element = div()
                    .id(ElementId::from(selector.clone()))
                    .accessibility_id(selector.clone())
                    .debug_selector(move || selector.clone())
                    .role(gpui::Role::Button)
                    .aria_label(name)
                    .aria_selected(current)
                    .aria_description(truncate_text(&link.note, 160))
                    .tooltip(move |_, cx| cx.new(|_| sidebar::NavigationTip(tip.clone())).into())
                    .w_full()
                    .min_w(px(0.))
                    .h(px(10. * GRID))
                    .bg(rgb(tokens::SIDEBAR))
                    .px(px(tokens::PAGE_PAD))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .overflow_hidden()
                    .opacity(opacity.get(slot).copied().unwrap_or(1.))
                    .when(current, |item| item.bg(rgb(tokens::ACCENT_SOFT)))
                    .child(
                        row()
                            .line_height(px(5. * GRID))
                            .when(current && enabled, |line| {
                                line.text_color(rgb(tokens::ACCENT))
                            })
                            .child(label(truncate_text(&title, 96)).flex_1())
                            .child(
                                caption(target.range)
                                    .max_w(relative(0.45))
                                    .when(current && enabled, |range| {
                                        range.text_color(rgb(tokens::ACCENT))
                                    }),
                            ),
                    )
                    .child(
                        caption(location)
                            .line_height(px(4. * GRID))
                            .text_ellipsis_middle(),
                    );
                let element = if enabled {
                    let event = event.clone();
                    controls::press_button(
                        element
                            .cursor_pointer()
                            .when(!current, |item| {
                                item.hover(|style| style.bg(rgb(tokens::ACCENT_SOFT)))
                            })
                            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            }),
                        cx.listener(move |app, _: &gpui::ClickEvent, _, cx| {
                            app.choose_inspector_link(&event, index, &id, cx);
                        }),
                    )
                    .into_any_element()
                } else {
                    element.text_color(rgb(tokens::DISABLED)).into_any_element()
                };
                Some(element)
            })
            .collect()
    }

    fn inspector_rows_enabled(&self, cx: &Context<Self>) -> bool {
        self.inspector_guard(cx).is_none()
            && !self.inspector_loading()
            && self.inspector_failure().is_none()
    }

    pub(in crate::app::reading_pair::navigator::inspector) fn choose_inspector_link(
        &mut self,
        event: &Event,
        index: usize,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        if !self.inspector_event_current(event)
            || !self.inspector_rows_enabled(cx)
            || !self
                .inspector_row(index)
                .is_some_and(|(link, _)| link.id == id)
            || self.guard_panel_toggle(cx)
            || self.guard_paper_navigation(cx)
        {
            return;
        }
        if let Some(pair) = &mut self.reading_pair {
            pair.navigator.inspector.scope = Arc::default();
        }
        self.select_link(id, cx);
        cx.notify();
    }
}

fn row_name(title: &str, paper: &str, source: &str, id: &str, enabled: bool) -> String {
    let state = if enabled { "" } else { "，当前不可用" };
    format!("{title}，{paper}，{source}，{id}{state}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessible_name_keeps_the_full_paths_and_unavailable_state() {
        let title = "噪声预测与参数更新".repeat(20);
        let paper = "论文/反向传播/推导.pdf";
        let source = "源码/训练过程/更新参数.py · L21–28";
        let name = row_name(&title, paper, source, "lnk_noise_65", false);
        assert!(name.starts_with(&title));
        assert!(name.contains(paper) && name.contains(source));
        assert!(name.ends_with("lnk_noise_65，当前不可用"));
        assert!(!row_name(&title, paper, source, "lnk_noise_65", true).contains("不可用"));
    }
}
