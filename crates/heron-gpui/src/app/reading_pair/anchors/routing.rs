use super::*;
use blocks::PortKey as BindingKey;

#[cfg(test)]
mod tests;
mod tiles;

const MAX_PORTS: usize = 256;

#[derive(Clone, PartialEq)]
struct PortKey {
    image: gpui::ImageId,
    page: Bounds<Pixels>,
    frame: Bounds<Pixels>,
    limits: Option<(Pixels, Pixels)>,
    port: BindingKey,
}

#[derive(Default)]
pub(super) struct PortCache(Vec<(PortKey, Pixels)>);

impl PortCache {
    fn get_or_build(
        &mut self,
        index: usize,
        key: PortKey,
        build: impl FnOnce() -> Pixels,
    ) -> Pixels {
        if let Some((prior, position)) = self.0.get_mut(index) {
            if *prior != key {
                *position = build();
                *prior = key;
            }
            return *position;
        }
        let position = build();
        if index == self.0.len() && index < MAX_PORTS {
            self.0.push((key, position));
        }
        position
    }
}

#[derive(Default)]
pub(super) struct InkRows {
    image: Option<gpui::ImageId>,
    rightmost: Vec<Option<usize>>,
    tiles: tiles::Tiles,
}

fn has_ink(pixel: &[u8; 4]) -> bool {
    pixel[3] >= 40 && pixel[..3].iter().any(|channel| *channel < 220)
}

impl InkRows {
    fn select_image(&mut self, image: &RenderImage) {
        if self.image != Some(image.id) {
            self.image = Some(image.id);
            self.rightmost = vec![None; image.size(0).height.0 as usize];
            self.tiles = tiles::Tiles::default();
        }
    }

    fn clear_right(
        &mut self,
        image: &RenderImage,
        page: Bounds<Pixels>,
        bounds: Bounds<Pixels>,
    ) -> bool {
        let Some(bytes) = image.as_bytes(0) else {
            return false;
        };
        let dimensions = image.size(0);
        let width = dimensions.width.0 as usize;
        let height = dimensions.height.0 as usize;
        self.select_image(image);
        let left = ((bounds.left() - page.left()) / page.size.width * width as f32) as usize;
        let top = ((bounds.top() - page.top()) / page.size.height * height as f32) as usize;
        let bottom =
            ((bounds.bottom() - page.top()) / page.size.height * height as f32).ceil() as usize;
        (top..bottom.min(height)).all(|row| {
            let edge = self.rightmost[row].get_or_insert_with(|| {
                let line = &bytes[4 * row * width..4 * (row + 1) * width];
                line.as_chunks::<4>()
                    .0
                    .iter()
                    .rposition(has_ink)
                    .map_or(0, |column| column + 1)
            });
            *edge <= left
        })
    }
}

impl HeronApp {
    pub(super) fn blank_to_right(&self, layout: PageLayout, bounds: Bounds<Pixels>) -> bool {
        let Some(pair) = &self.reading_pair else {
            return false;
        };
        let Some(pdf) = self.document.as_ref().and_then(|doc| doc.pdf.as_ref()) else {
            return false;
        };
        let Some(image) = pdf.pages.get(&pdf.current_page) else {
            return false;
        };
        pair.anchors
            .ink
            .borrow_mut()
            .clear_right(image, layout.page, bounds)
    }

    fn port_limits(&self, layout: PageLayout, link: &Link) -> Option<(Pixels, Pixels)> {
        let anchors = &self.reading_pair.as_ref()?.anchors;
        let children = anchors.children.get(link.region_id.as_ref()?)?;
        let file = &self.session.as_ref()?.registry().file;
        let (start, end) = self.snapshot_ui.checkpoint_lines(link);
        let mut low = layout.visible.top();
        let mut high = layout.visible.bottom();
        for &(region_index, link_index) in children.iter().take(16) {
            let child = file.links.get(link_index)?;
            if self.snapshot_ui.checkpoint_blocks(&child.id)
                || anchors.parameters.mark(&child.id).is_some()
                || self.stale_parameter(&child.id)
            {
                continue;
            }
            let area = anchors.displayed_area(file.regions.get(region_index)?)?;
            let frame = layout.area(area).intersect(&layout.visible);
            if frame.is_empty() {
                continue;
            }
            let (first, last) = self.snapshot_ui.checkpoint_lines(child);
            // Reserve the same separation as the interactive dots. Otherwise
            // the final spread would move the parent again after navigation.
            if first > end {
                high = high.min(frame.center().y - px(26.));
            } else if last < start {
                low = low.max(frame.center().y + px(26.));
            }
        }
        Some((low, high))
    }

    pub(super) fn paper_port_router(
        &self,
        layout: PageLayout,
    ) -> impl FnMut(Bounds<Pixels>, &Link, &BindingKey) -> Pixels + '_ {
        let mut cache = self.frame_paper_ports().and_then(|ports| {
            let pdf = self.document.as_ref()?.pdf.as_ref()?;
            let image = pdf.pages.get(&pdf.current_page)?;
            Some((image.id, ports.borrow_mut()))
        });
        #[cfg(debug_assertions)]
        let probe = self.drag_cache_probe();
        let mut slot = 0;
        move |frame, link: &Link, binding: &BindingKey| {
            let limits = self.port_limits(layout, link);
            let build = || resolve_port(frame, limits, |band| self.blank_to_right(layout, band));
            let Some((image, ports)) = cache.as_mut() else {
                return build();
            };
            let key = PortKey {
                image: *image,
                page: layout.page,
                frame,
                limits,
                port: binding.clone(),
            };
            #[cfg(debug_assertions)]
            if let Some(probe) = probe {
                probe.port_cached.inc();
            }
            let index = slot;
            slot += 1;
            ports.get_or_build(index, key, || {
                #[cfg(debug_assertions)]
                if let Some(probe) = probe {
                    probe.port_builds.inc();
                }
                build()
            })
        }
    }

    pub(super) fn paper_port(
        &self,
        layout: PageLayout,
        frame: Bounds<Pixels>,
        link: &Link,
    ) -> Pixels {
        resolve_port(frame, self.port_limits(layout, link), |band| {
            self.blank_to_right(layout, band)
        })
    }
}

fn resolve_port(
    frame: Bounds<Pixels>,
    limits: Option<(Pixels, Pixels)>,
    mut blank: impl FnMut(Bounds<Pixels>) -> bool,
) -> Pixels {
    let middle = frame.center().y;
    let radius = ((frame.size.height / px(2.) - 6.).max(0.) as usize).min(if limits.is_some() {
        64
    } else {
        30
    });
    let mut fallback = None;
    for step in 0..=radius {
        for offset in [-(step as f32), step as f32] {
            let candidate = middle + px(offset);
            let separated = limits.is_none_or(|(low, high)| candidate >= low && candidate <= high);
            if !separated && fallback.is_some() {
                continue;
            }
            let band = Bounds::new(
                point(frame.right(), candidate - px(2.)),
                size(px(1.), px(4.)),
            );
            if blank(band) {
                if separated {
                    return candidate;
                }
                fallback = Some(candidate);
            }
        }
    }
    fallback.unwrap_or(middle)
}
