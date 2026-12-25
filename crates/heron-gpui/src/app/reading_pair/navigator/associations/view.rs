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
        let label = if region.label.trim().is_empty() {
            &region.id
        } else {
            &region.label
        };
        let symbol = code
            .symbol
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .or_else(|| code.snippet.lines().next())
            .unwrap_or_default();
        let mut title = format!(
            "{} · {} · {}",
            truncate_text(label, 96),
            role_label(link.role),
            truncate_text(symbol, 96)
        );
        if !link.note.trim().is_empty() {
            title.push_str(" · ");
            title.push_str(&truncate_text(&link.note, 96));
        }
        let title = title.replace(['\r', '\n', '\t'], " ");
        let lines = if code.start == code.end {
            format!("L{}", code.start)
        } else {
            format!("L{}–{}", code.start, code.end)
        };
        let description = format!(
            "{title}，{lines}，{} → {}，{}",
            region.theory.path, code.path, link.id
        );
        let selector = format!("association-{}", link.id);
        let path = |text: &str| {
            div()
                .w_full()
                .truncate()
                .text_ellipsis_middle()
                .text_color(rgb(tokens::MUTED))
                .child(text.to_owned())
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
            .flex()
            .gap(px(2. * tokens::GRID))
            .child(
                div()
                    .min_w(px(0.))
                    .flex_1()
                    .truncate()
                    .text_ellipsis_middle()
                    .child(title),
            )
            .child(div().flex_none().child(lines))
            .child(
                div()
                    .max_w(relative(0.3))
                    .truncate()
                    .text_ellipsis_middle()
                    .child(link.id.clone()),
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
            .rounded(px(tokens::CONTROL_RADIUS))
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
            .hover(|style| style.bg(rgb(tokens::ACCENT_SOFT)))
            .cursor_pointer()
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| {
                window.prevent_default()
            })
            .child(heading)
            .child(path(&region.theory.path))
            .child(path(&code.path));
        Some(crate::app::design::controls::press_button(row, select).into_any_element())
    }
}
