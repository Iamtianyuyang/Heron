use super::*;

fn rect(left: f32, top: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(left), px(top)), size(px(width), px(height)))
}

fn page_image(ink: bool) -> RenderImage {
    let mut rgba = vec![255; 4 * 1200];
    if ink {
        for row in (360usize..1200).step_by(36) {
            rgba[4 * row..4 * row + 3].fill(0);
        }
    }
    let buffer = image::RgbaImage::from_raw(1, 1200, rgba).unwrap();
    RenderImage::new([image::Frame::new(buffer)])
}

fn binding(id: &str) -> BindingKey {
    BindingKey::auto(blocks::FrameKey::Region(id.to_owned()))
}

fn uncached(key: &PortKey, image: &RenderImage, ink: &mut InkRows) -> Pixels {
    resolve_port(key.frame, key.limits, |band| {
        ink.clear_right(image, key.page, band)
    })
}

#[test]
fn dense_drag_matches_uncached_ink_routes_and_reuses_98_static_ports() {
    let image = page_image(true);
    let page = rect(16., 168., 927., 1200.);
    let layout = PageLayout {
        page,
        visible: rect(16., 168., 927., 886.),
    };
    let mut cache = PortCache::default();
    let mut ink = InkRows::default();
    let mut reference = InkRows::default();
    let mut draw = |step: f32| {
        let mut rebuilt = Vec::new();
        for index in 0..100 {
            let bounds = match index {
                0 => rect(480. + step, 289. - step, 307., 150.),
                1 => rect(508. + step, 370. - step, 256., 28.),
                _ => {
                    let left = 66. + 119. * ((index - 2) % 7) as f32;
                    let top = 516. + 36. * ((index - 2) / 7) as f32;
                    rect(left, top, 90., 24.)
                }
            };
            let frame = layout
                .rect(
                    layout.normalized(bounds.origin),
                    layout.normalized(bounds.bottom_right()),
                )
                .intersect(&layout.visible);
            let key = PortKey {
                image: image.id,
                page,
                frame,
                limits: (index == 0).then_some((layout.visible.top(), px(377. - step))),
                port: binding("frame"),
            };
            let expected = uncached(&key, &image, &mut reference);
            if index >= 2 {
                assert_ne!(expected, frame.center().y);
            }
            let actual = cache.get_or_build(index, key.clone(), || {
                rebuilt.push(index);
                uncached(&key, &image, &mut ink)
            });
            assert_eq!(actual, expected);
        }
        rebuilt
    };
    assert_eq!(draw(0.), (0..100).collect::<Vec<_>>());
    for step in [1., 2., 1., 0.] {
        assert_eq!(draw(step), [0, 1]);
        assert!(draw(step).is_empty());
    }
    assert_eq!(cache.0.len(), 100);
}

#[test]
fn invalidates_slots_on_raster_scroll_zoom_clipping_child_limits_and_reordering() {
    let blank = page_image(false);
    let inked = page_image(true);
    let mut key = PortKey {
        image: blank.id,
        page: rect(16., 168., 927., 1200.),
        frame: rect(66., 516., 90., 24.),
        limits: None,
        port: binding("frame"),
    };
    let mut cache = PortCache::default();
    let mut ink = InkRows::default();
    let mut check = |index, key: &PortKey, image: &RenderImage| {
        let mut built = false;
        let actual = cache.get_or_build(index, key.clone(), || {
            built = true;
            uncached(key, image, &mut ink)
        });
        assert!(built);
        assert_eq!(actual, uncached(key, image, &mut InkRows::default()));
        assert_eq!(
            cache.get_or_build(index, key.clone(), || panic!("cache miss")),
            actual
        );
        actual
    };
    assert_eq!(check(0, &key, &blank), px(528.));
    key.image = inked.id;
    assert_ne!(check(0, &key, &inked), px(528.));
    key.page.origin.y -= px(12.);
    assert_eq!(check(0, &key, &inked), px(528.));
    key.page.size = size(px(1854.), px(2400.));
    check(0, &key, &inked);
    let whole = key.clone();
    key.frame = key.frame.intersect(&rect(16., 520., 927., 300.));
    assert_eq!(check(0, &key, &inked), px(530.));
    key.limits = Some((px(533.), px(550.)));
    assert_eq!(check(0, &key, &inked), px(533.));
    key.limits = Some((px(500.), px(550.)));
    assert_eq!(check(0, &key, &inked), px(530.));
    key.limits = Some((px(500.), px(527.)));
    assert_eq!(check(0, &key, &inked), px(527.));
    check(1, &whole, &inked);
    check(0, &whole, &inked);
    check(1, &key, &inked);
    key.port = binding("other-port");
    check(0, &key, &inked);
}

#[test]
fn overflow_still_resolves_ports_without_displacing_the_first_slot() {
    let key = PortKey {
        image: page_image(false).id,
        page: rect(16., 168., 927., 1200.),
        frame: rect(66., 516., 90., 24.),
        limits: None,
        port: binding("frame"),
    };
    let mut cache = PortCache::default();
    for index in 0..MAX_PORTS {
        cache.get_or_build(index, key.clone(), || px(528.));
    }
    for index in [MAX_PORTS, MAX_PORTS + 1, MAX_PORTS] {
        let mut built = false;
        cache.get_or_build(index, key.clone(), || {
            built = true;
            px(528.)
        });
        assert!(built);
    }
    assert_eq!(cache.0.len(), MAX_PORTS);
    assert_eq!(cache.get_or_build(0, key, || panic!("evicted")), px(528.));
}

impl HeronApp {
    pub(in crate::app::reading_pair::anchors) fn assert_drag_ports_match(
        &self,
        count: usize,
        numbered: usize,
    ) {
        let ports = self.frame_paper_ports().unwrap().borrow();
        let pair = self.reading_pair.as_ref().unwrap();
        let layout = pair.anchors.layout.get().unwrap();
        let pdf = self.document.as_ref().unwrap().pdf.as_ref().unwrap();
        let outer: Vec<_> = self
            .page_links()
            .filter(|(_, link, _)| !pair.anchors.parameters.numbered(&link.id))
            .collect();
        assert_eq!(ports.0.len(), count - numbered);
        assert_eq!(outer.len(), count - numbered);
        assert_eq!(self.page_links().count(), count);
        for ((key, cached), (area, link, _)) in ports.0.iter().zip(outer) {
            let frame = layout.area(area).intersect(&layout.visible);
            assert!(key.image == pdf.pages[&pdf.current_page].id);
            assert_eq!(key.page, layout.page);
            assert_eq!(key.frame, frame);
            assert_eq!(key.limits, self.port_limits(layout, link));
            assert_eq!(*cached, self.paper_port(layout, frame, link));
        }
    }
}
