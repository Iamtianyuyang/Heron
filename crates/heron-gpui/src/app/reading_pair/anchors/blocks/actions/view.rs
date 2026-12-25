use super::*;
use crate::app::design::tokens::{self, GRID};
use crate::app::reading_pair::navigator::button;
use commands::Item;

fn button_width(item: Item) -> Pixels {
    if let Item::Cycle { count, .. } = item {
        return px(24. * GRID + 14. * count.ilog10() as f32);
    }
    px(item.control().0.chars().count() as f32 * tokens::CAPTION + 4. * GRID)
}

fn placement(menu: &Menu, viewport: Bounds<Pixels>) -> (Bounds<Pixels>, bool) {
    let padding = px(2. * GRID + 2.);
    let spacing = px(GRID * 0.5);
    let button_height = px(7. * GRID);
    let separator = menu
        .items
        .windows(2)
        .any(|pair| !pair[0].dangerous() && pair[1].dangerous());
    let children = menu.items.len() + usize::from(separator);
    let total = menu.items.iter().copied().map(button_width).sum::<Pixels>()
        + if separator { px(1.) } else { px(0.) }
        + spacing * children.saturating_sub(1) as f32
        + padding;
    let vertical = menu.context || total > viewport.size.width;
    let widest = menu
        .items
        .iter()
        .copied()
        .map(button_width)
        .max()
        .unwrap_or_default();
    let width = if vertical {
        px(32. * GRID).max(widest + padding)
    } else {
        total
    };
    let height = if vertical {
        button_height * menu.items.len() as f32
            + if separator { px(1.) } else { px(0.) }
            + spacing * children.saturating_sub(1) as f32
            + padding
    } else {
        button_height + padding
    };
    let gap = px(if menu.context { GRID } else { 2. * GRID });
    let anchor = if menu.context {
        pointer_frame(menu.position)
    } else {
        menu.frame
    };
    let left = if menu.context {
        if anchor.right() + gap + width <= viewport.right() {
            anchor.right() + gap
        } else {
            anchor.left() - gap - width
        }
    } else {
        anchor.center().x - width * 0.5
    };
    let below = anchor.bottom() + gap;
    let above = anchor.top() - height - gap;
    let top = if below + height <= viewport.bottom() {
        below
    } else if above >= viewport.top() {
        above
    } else if menu.position.y < viewport.center().y {
        menu.position.y + gap
    } else {
        menu.position.y - height - gap
    };
    let origin = point(
        left.min(viewport.right() - width).max(viewport.left()),
        top.min(viewport.bottom() - height).max(viewport.top()),
    );
    (Bounds::new(origin, size(width, height)), vertical)
}

pub(super) fn highlighted(
    item: Item,
    target: Target,
    current_exit: Option<Side>,
    keyboard_focused: bool,
) -> bool {
    match item {
        Item::Exit(side) => side == current_exit || keyboard_focused,
        Item::SavePaper => target == Target::Draft || keyboard_focused,
        _ => keyboard_focused,
    }
}

impl HeronApp {
    pub(in crate::app) fn render_inline_actions(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let menu = self.inline_actions()?.clone();
        if !menu.current(self) {
            self.reading_pair.as_mut()?.anchors.blocks.actions = None;
            return None;
        }
        let window_bounds = Bounds::new(point(px(0.), px(0.)), window.viewport_size());
        let mut viewport = menu
            .stamp
            .viewport
            .intersect(&window_bounds)
            .dilate(px(-GRID));
        if !menu.context
            && !menu.target.paper()
            && viewport.size.width > px(EDITOR_GUTTER_WIDTH + 140.)
        {
            viewport.origin.x += px(EDITOR_GUTTER_WIDTH);
            viewport.size.width -= px(EDITOR_GUTTER_WIDTH);
        }
        let (bounds, vertical) = placement(&menu, viewport);
        let entity = cx.entity();
        let mut panel = tokens::overlay()
            .id("desk-inline-actions")
            .debug_selector(|| "desk-inline-actions".into())
            .absolute()
            .top(bounds.top())
            .left(bounds.left())
            .w(bounds.size.width)
            .h(bounds.size.height)
            .occlude()
            .p(px(GRID))
            .flex()
            .when(vertical, |panel| panel.flex_col())
            .gap(px(GRID * 0.5))
            .on_mouse_down_out(
                cx.listener(|app, _, window, cx| app.close_inline_actions(window, cx)),
            )
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        window.on_mouse_event(move |_: &gpui::ScrollEvent, phase, window, cx| {
                            if phase.capture() {
                                entity.update(cx, |app, cx| app.close_inline_actions(window, cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            );
        let current_exit = menu
            .stamp
            .region
            .as_ref()
            .and_then(|id| self.desk.paper_exits.get(id).copied());
        for (index, &item) in menu.items.iter().enumerate() {
            if index > 0 && item.dangerous() && !menu.items[index - 1].dangerous() {
                let divider = if vertical {
                    div().flex_none().w_full().h(px(1.))
                } else {
                    div().flex_none().w(px(1.)).h(px(4. * GRID))
                };
                let divider = divider.debug_selector(|| "desk-inline-actions-separator".into());
                panel = panel.child(divider.bg(rgba(tokens::BORDER_RGBA)).rounded(px(1.)));
            }
            let target = menu.clone();
            let (label, selector) = item.control();
            let focus = menu.focus(index).cloned().expect("inline action focus");
            let press_key: ElementId = (&focus).into();
            let keyboard_focused = window.last_input_was_keyboard() && focus.is_focused(window);
            let highlighted = highlighted(item, menu.target, current_exit, keyboard_focused);
            panel = panel.child(
                button(
                    label.clone(),
                    selector,
                    move |app, window, cx| app.run_inline_action(&target, item, window, cx),
                    cx,
                )
                .focusable()
                .tab_stop(true)
                .with_focus_handle(focus)
                .with_press_key(press_key)
                .focus_visible(|style| {
                    style.shadow(vec![gpui::BoxShadow::new(
                        px(0.),
                        px(0.),
                        rgb(tokens::ACCENT).into(),
                    )
                    .spread_radius(px(2.))
                    .inset()])
                })
                .aria_label(label)
                .whitespace_nowrap()
                .w(button_width(item))
                .when(vertical, |row| {
                    row.w_full().justify_start().pl(px(3. * GRID))
                })
                .when(highlighted, |row| {
                    row.bg(rgb(tokens::ACCENT_SOFT))
                        .text_color(rgb(tokens::ACCENT))
                })
                .when(item.dangerous(), |row| row.text_color(rgb(tokens::DANGER))),
            );
        }
        Some(panel.into_any_element())
    }
}
