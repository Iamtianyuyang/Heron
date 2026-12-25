use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Handle {
    Move,
    Corner { left: bool, top: bool },
    Edge { side: FrameEdge },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FrameEdge {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Clone, Copy)]
struct Edges {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl From<&PageArea> for Edges {
    fn from(area: &PageArea) -> Self {
        Self {
            left: area.left as i32,
            top: area.top as i32,
            right: area.right as i32,
            bottom: area.bottom as i32,
        }
    }
}

pub(super) struct Geometry {
    outer: Edges,
    inner: Edges,
    pub(super) page: Bounds<Pixels>,
    pub(super) handle: Handle,
    pub(super) start: Point<Pixels>,
    pub(super) original: PageArea,
}

impl Geometry {
    pub(super) fn new<'a>(
        page: Bounds<Pixels>,
        handle: Handle,
        start: Point<Pixels>,
        original: PageArea,
        parent: Option<&PageArea>,
        children: impl Iterator<Item = &'a PageArea>,
    ) -> Self {
        let outer = parent.map(Edges::from).unwrap_or(Edges {
            left: 0,
            top: 0,
            right: UNIT as i32,
            bottom: UNIT as i32,
        });
        let frame = Edges::from(&original);
        let width = ((px(8.) / page.size.width * UNIT).ceil() as i32).min(frame.right - frame.left);
        let height =
            ((px(8.) / page.size.height * UNIT).ceil() as i32).min(frame.bottom - frame.top);
        let mut inner = Edges {
            left: frame.right - width,
            top: frame.bottom - height,
            right: frame.left + width,
            bottom: frame.top + height,
        };
        for child in children {
            let child = Edges::from(child);
            inner.left = inner.left.min(child.left);
            inner.top = inner.top.min(child.top);
            inner.right = inner.right.max(child.right);
            inner.bottom = inner.bottom.max(child.bottom);
        }
        Self {
            outer,
            inner,
            page,
            handle,
            start,
            original,
        }
    }

    pub(super) fn target(&self, position: Point<Pixels>) -> PageArea {
        let delta = position - self.start;
        let dx = ((delta.x / self.page.size.width).clamp(-1., 1.) * UNIT).round() as i32;
        let dy = ((delta.y / self.page.size.height).clamp(-1., 1.) * UNIT).round() as i32;
        let mut frame = Edges::from(&self.original);
        let outer = self.outer;
        let inner = self.inner;
        match self.handle {
            Handle::Move => {
                let dx = dx.clamp(outer.left - frame.left, outer.right - frame.right);
                let dy = dy.clamp(outer.top - frame.top, outer.bottom - frame.bottom);
                frame.left += dx;
                frame.right += dx;
                frame.top += dy;
                frame.bottom += dy;
            }
            Handle::Corner { left, top } => {
                if left {
                    frame.left = (frame.left + dx).clamp(outer.left, inner.left);
                } else {
                    frame.right = (frame.right + dx).clamp(inner.right, outer.right);
                }
                if top {
                    frame.top = (frame.top + dy).clamp(outer.top, inner.top);
                } else {
                    frame.bottom = (frame.bottom + dy).clamp(inner.bottom, outer.bottom);
                }
            }
            Handle::Edge { side } => match side {
                FrameEdge::Left => {
                    frame.left = (frame.left + dx).clamp(outer.left, inner.left);
                }
                FrameEdge::Right => {
                    frame.right = (frame.right + dx).clamp(inner.right, outer.right);
                }
                FrameEdge::Top => {
                    frame.top = (frame.top + dy).clamp(outer.top, inner.top);
                }
                FrameEdge::Bottom => {
                    frame.bottom = (frame.bottom + dy).clamp(inner.bottom, outer.bottom);
                }
            },
        }
        PageArea {
            left: frame.left as u32,
            top: frame.top as u32,
            right: frame.right as u32,
            bottom: frame.bottom as u32,
            ..self.original.clone()
        }
    }
}
