use super::*;

const HEIGHT: f32 = 16. * tokens::GRID;

impl HeronApp {
    pub(in crate::app) fn association_results(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let count = self.search_results.len();
        if self.search_mode != SearchMode::Associations || count == 0 {
            return None;
        }
        let generation = self.search_generation;
        let processor = cx.processor(move |app, range: Range<usize>, _, cx| {
            range
                .filter_map(|row| app.render_association(row, generation, cx))
                .collect::<Vec<_>>()
        });
        Some(
            uniform_list("association-results", count, processor)
                .track_scroll(&self.desk.associations.scroll)
                .w_full()
                .h(px(HEIGHT * count.min(5) as f32))
                .into_any_element(),
        )
    }

    fn render_association(
        &self,
        row: usize,
        generation: u64,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let SearchResult::Association(hit) = self.search_results.get(row)? else {
            return None;
        };
        let session = self.session.as_ref()?;
        let (link, region) = hit.resolve(session)?;
        let version = Version::current(session);
        let hit = hit.clone();
        let current = self.search_selected == row;
        let code = &link.code;
        let page = region
            .theory
            .area
            .as_ref()
            .map(|a| format!("第 {} 页", a.page));
        let label = self
            .passage_caption(region)
            .or_else(|| page.clone())
            .unwrap_or_else(|| {
                region
                    .theory
                    .path
                    .rsplit('/')
                    .next()
                    .unwrap_or("原文")
                    .to_owned()
            });
        let symbol = self
            .selected_source_symbol(&link.id)
            .or(code.symbol.as_deref())
            .filter(|name| !name.trim().is_empty())
            .or_else(|| code.snippet.lines().find(|line| !line.trim().is_empty()))
            .unwrap_or_else(|| code.path.rsplit('/').next().unwrap_or("源码"));
        let symbol = truncate_text(symbol.trim(), 96).replace(['\r', '\n', '\t'], " ");
        let note = truncate_text(link.note.trim(), 128).replace(['\r', '\n', '\t'], " ");
        let role = role_label(link.role);
        let lines = line_range(self.displayed_source_lines(link));
        let description = format!(
            "{label} → {symbol} · {lines}\n{} {}\n{} · {role}\n{}编号 {}",
            region.theory.path,
            page.as_deref().unwrap_or_default(),
            code.path,
            if note.is_empty() {
                String::new()
            } else {
                format!("{note}\n")
            },
            link.id
        );
        let selector = format!("association-{}", link.id);
        let path = |kind: &'static str, text: &str, meta: &str| {
            div()
                .w_full()
                .min_w(px(0.))
                .flex()
                .gap(px(2. * tokens::GRID))
                .text_color(rgb(tokens::MUTED))
                .child(div().flex_none().child(kind))
                .child(
                    div()
                        .min_w(px(0.))
                        .flex_1()
                        .truncate()
                        .text_ellipsis_middle()
                        .child(text.to_owned()),
                )
                .child(div().flex_none().child(meta.to_owned()))
        };
        // GPUI retains a pending mouse-down by element ID across renders.
        let identity = format!(
            "pair-{}-{}-{generation}-{}",
            version.generation, version.revision, link.id
        );
        let select = cx.listener(move |app, _: &gpui::ClickEvent, window, cx| {
            let Some(SearchResult::Association(now)) = app.search_results.get(row) else {
                return;
            };
            if app.search_generation == generation
                && app.search_marked_range.is_none()
                && now == &hit
                && app
                    .session
                    .as_ref()
                    .is_some_and(|session| hit.resolve(session).is_some())
            {
                app.activate_search_result(row, window, cx);
            }
        });
        let heading = div()
            .w_full()
            .min_w(px(0.))
            .flex()
            .items_center()
            .text_size(px(tokens::BODY))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .gap(px(2. * tokens::GRID))
            .child(
                div()
                    .min_w(px(0.))
                    .max_w(relative(0.45))
                    .truncate()
                    .child(label),
            )
            .child(crate::app::design::icons::Icon::Arrow.draw(
                16.,
                if current {
                    tokens::ACCENT
                } else {
                    tokens::MUTED
                },
            ))
            .child(
                div()
                    .min_w(px(0.))
                    .max_w(relative(0.45))
                    .font_family(code_font())
                    .truncate()
                    .text_ellipsis_middle()
                    .child(symbol),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(tokens::CAPTION))
                    .text_color(rgb(tokens::MUTED))
                    .font_weight(gpui::FontWeight::NORMAL)
                    .child(note),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(tokens::CAPTION))
                    .font_family(code_font())
                    .font_features(self.numerals.features())
                    .child(lines),
            );
        let row = div()
            .id(ElementId::from(identity))
            .accessibility_id(selector.clone())
            .debug_selector(move || selector.clone())
            .role(gpui::Role::Button)
            .aria_label(description.clone())
            .aria_selected(current)
            .tooltip(move |_, cx| {
                cx.new(|_| sidebar::NavigationTip(description.clone()))
                    .into()
            })
            .w_full()
            .h(px(HEIGHT))
            .px(px(3. * tokens::GRID))
            .bg(rgb(tokens::PANEL))
            .border_b_1()
            .border_color(rgba(tokens::BORDER_RGBA))
            .flex()
            .flex_col()
            .justify_center()
            .overflow_hidden()
            .line_height(px(5. * tokens::GRID))
            .text_size(px(tokens::CAPTION))
            .text_color(rgb(tokens::TEXT))
            .when(current, |item| {
                item.bg(rgb(tokens::ACCENT_SOFT))
                    .text_color(rgb(tokens::ACCENT))
            })
            .when(!current, |item| {
                item.hover(|style| style.bg(rgb(tokens::BG)))
            })
            .cursor_pointer()
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .child(heading)
            .child(path(
                "原文",
                &region.theory.path,
                page.as_deref().unwrap_or_default(),
            ))
            .child(path("源码", &code.path, role));
        Some(crate::app::design::controls::press_button(row, select).into_any_element())
    }
}
