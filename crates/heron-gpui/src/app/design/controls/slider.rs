use gpui::{
    canvas, div, fill, point, prelude::*, px, rgb, size, AnimationExt, App, Bounds, Window,
};

use super::super::{motion, tokens};

pub(in crate::app) const TOOL_WIDTH: f32 = 11. * tokens::GRID;
pub(in crate::app) const TOOL_HEIGHT: f32 = 6. * tokens::GRID;

#[derive(IntoElement)]
struct Slider {
    selected: usize,
    count: usize,
    tint: u32,
}

pub(in crate::app) fn tool_slider(index: Option<usize>, count: usize) -> impl IntoElement {
    tinted_tool_slider(index, count, tokens::ACCENT_SOFT)
}

/// 同一个滑动底板，换个底色：分段控件选中项反白时用主色，标签用浅色底。
pub(in crate::app) fn tinted_tool_slider(
    index: Option<usize>,
    count: usize,
    tint: u32,
) -> impl IntoElement {
    div()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .size_full()
        .when_some(index.filter(|index| *index < count), |track, selected| {
            track.child(Slider {
                selected,
                count,
                tint,
            })
        })
}

impl RenderOnce for Slider {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let last = (self.count - 1) as f32 * TOOL_WIDTH;
        let target = self.selected as f32 * TOOL_WIDTH;
        let animate = !cx.reduce_motion() && window.is_visible();
        let animation = motion::spring(target, animate).with_epsilon(0.1);
        let tint = self.tint;
        div().size_full().with_spring(
            ("pdf-tool-slider", self.count),
            animation,
            move |layer, position| {
                let offset = point(px(position.clamp(0., last)), px(0.));
                layer.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, _, window, _| {
                            let rect = Bounds::new(
                                bounds.origin + offset,
                                size(px(TOOL_WIDTH), px(TOOL_HEIGHT)),
                            );
                            window.paint_quad(
                                fill(rect, rgb(tint)).corner_radii(px(tokens::CONTROL_RADIUS)),
                            );
                        },
                    )
                    .size_full(),
                )
            },
        )
    }
}
