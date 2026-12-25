use super::*;

fn clear_wire(raster: &RenderImage, obstacles: &[Rect], source: Rect, from: Pos, to: Pos) -> Route {
    let mut ink = routing::InkRows::default();
    let mut scene = Scene::new(layout(), Some(raster), &mut ink, obstacles, Some(source));
    let wire = scene.route(from, to);
    assert_eq!(wire.at(0.), Some(from));
    assert_eq!(wire.at(1.), Some(to));
    for step in 0..=512 {
        assert!(wire.at(step as f32 / 512.).is_some(), "gap at {step}");
    }
    let bands = wire.segment_bands();
    assert!(bands.len() > 16);
    for band in bands {
        let area = band.dilate(px(0.75));
        assert!(
            !obstacles
                .iter()
                .any(|other| other != &source && other.intersects(&area)),
            "{area:?}"
        );
        assert!(
            !source.inset(px(1.5)).intersects(&area),
            "source interior {area:?}"
        );
        assert!(
            ink.blank_band(raster, layout().page, area),
            "ink in {area:?}"
        );
    }
    assert!(wire.build(1.25, false).is_some());
    wire
}

#[test]
fn narrow_left_custom_port_never_draws_through_below_text_or_neighbor_frame() {
    let left = rect(60., 180., 294., 150.);
    let right = rect(360., 180., 307., 150.);
    let ink = [
        rect(58., 332., 296., 3.),
        rect(360., 332., 308., 3.),
        rect(60., 344., 608., 11.),
        rect(60., 362., 608., 11.),
        rect(60., 380., 608., 11.),
    ];
    let from = point(right.left(), right.top() + px(108.));
    let to = at(972., 260.);
    let raster = image(&ink);
    clear_wire(&raster, &[left, right], right, from, to);
}

#[test]
fn left_custom_port_with_border_ink_uses_a_clean_gap_corridor() {
    let left = rect(60., 180., 294., 150.);
    let right = rect(360., 180., 307., 150.);
    let ink = [
        rect(60., 180., 294., 1.5),
        rect(360., 180., 307., 1.5),
        rect(60., 329., 294., 1.5),
        rect(360., 329., 307., 1.5),
        rect(60., 342., 608., 12.),
        rect(60., 360., 608., 12.),
    ];
    let from = point(right.left(), right.top() + px(72.));
    let to = at(972., 252.);
    let raster = image(&ink);
    let wire = clear_wire(&raster, &[left, right], right, from, to);
    assert!(samples(&wire).map(Option::unwrap).any(|position| {
        (position.y < px(176.) || (position.y > px(331.) && position.y < px(340.)))
            && position.x > px(380.)
            && position.x < px(820.)
    }));
}

#[test]
fn four_sides_in_a_narrow_corridor_stay_continuous_and_clear() {
    let frame = rect(230., 160., 200., 120.);
    let neighbors = [
        rect(40., 196., 162., 96.),
        rect(456., 186., 164., 110.),
        rect(70., 30., 300., 92.),
        rect(70., 322., 300., 60.),
    ];
    let ink = [
        rect(60., 390., 540., 12.),
        rect(650., 340., 170., 14.),
        rect(640., 120., 150., 10.),
    ];
    let raster = image(&ink);
    let to = at(972., 220.);
    for (side, from) in [
        (Side::Top, point(px(330.), px(160.))),
        (Side::Bottom, point(px(330.), px(280.))),
        (Side::Left, point(px(230.), px(220.))),
        (Side::Right, point(px(430.), px(220.))),
    ] {
        let wire = clear_wire(&raster, &neighbors, frame, from, to);
        let delta = wire.at(0.0002).unwrap() - from;
        match side {
            Side::Top => assert!(delta.y < px(0.) && delta.x.abs() < px(0.05)),
            Side::Bottom => assert!(delta.y > px(0.) && delta.x.abs() < px(0.05)),
            Side::Left => assert!(delta.x < px(0.) && delta.y.abs() < px(0.05)),
            Side::Right => assert!(delta.x > px(0.) && delta.y.abs() < px(0.05)),
        }
    }
}

#[test]
fn adjacent_six_pixel_gap_left_midpoint_port_reaches_code_and_survives_reopen() {
    let left = rect(180., 150., 205., 126.);
    let right = rect(391., 150., 212., 126.);
    let ink = [
        rect(182., 158., 200., 2.),
        rect(393., 158., 208., 2.),
        rect(182., 274., 200., 2.),
        rect(393., 274., 208., 2.),
        rect(170., 280., 470., 10.),
        rect(170., 298., 470., 10.),
        rect(170., 316., 470., 10.),
    ];
    let from = point(right.left(), right.top() + right.size.height * 0.5);
    let to = at(972., 214.);
    let draw = |ink_rects: &[Rect]| {
        let raster = image(ink_rects);
        clear_wire(&raster, &[left, right], right, from, to)
    };
    let wire = draw(&ink);
    assert!(!wire.is_direct());
    for position in samples(&wire).map(Option::unwrap) {
        assert!(!left.contains(&position), "left neighbor {position:?}");
        assert!(
            !right.inset(px(1.2)).contains(&position),
            "interior {position:?}"
        );
    }
    assert!(samples(&wire).map(Option::unwrap).any(|position| {
        position.y < px(148.) && position.x > px(410.) && position.x < px(820.)
    }));
    let reopened = draw(&ink);
    assert_eq!(reopened, wire);
}

fn page_image(page: Rect, ink: &[Rect]) -> RenderImage {
    let scale = 2.0;
    let width = f32::from(page.size.width * scale).ceil() as u32;
    let height = f32::from(page.size.height * scale).ceil() as u32;
    let mut raster = image::RgbaImage::from_pixel(width, height, image::Rgba([255; 4]));
    for area in ink {
        let left = f32::from((area.left() - page.left()) * scale)
            .max(0.)
            .min(width as f32) as u32;
        let right = f32::from((area.right() - page.left()) * scale)
            .max(0.)
            .min(width as f32)
            .ceil() as u32;
        let top = f32::from((area.top() - page.top()) * scale)
            .max(0.)
            .min(height as f32) as u32;
        let bottom = f32::from((area.bottom() - page.top()) * scale)
            .max(0.)
            .min(height as f32)
            .ceil() as u32;
        for row in top..bottom {
            for column in left..right {
                raster.put_pixel(column, row, image::Rgba([0, 0, 0, 255]));
            }
        }
    }
    RenderImage::new([image::Frame::new(raster)])
}

#[test]
fn left_custom_port_in_real_narrow_gap_over_text_routes_above_and_draws() {
    let custom_layout = PageLayout {
        page: rect(16., 64., 820., 1061.3334),
        visible: rect(16., 64., 820., 976.66675),
    };
    let left_box = rect(160.18552, 171.01743, 261.8342, 131.78256);
    let blue_box = rect(426.442, 171.01743, 271.5643, 132.66666);
    let ink_rects = [
        rect(160.18552, 175.8, 423.5 - 160.18552, 1.6),
        rect(426.5, 175.8, 698.0 - 426.5, 1.6),
        rect(160.18552, 298.8, 423.5 - 160.18552, 1.6),
        rect(426.5, 298.8, 698.0 - 426.5, 1.6),
        rect(40., 313.3, 700., 19.3),
        rect(40., 335.3, 700., 12.),
        rect(40., 352., 700., 14.),
        rect(40., 370., 700., 668.),
    ];
    for start_y in [204.05142_f32, 237.33] {
        let raster = page_image(custom_layout.page, &ink_rects);
        let mut mask = routing::InkRows::default();
        let mut scene = Scene::new(
            custom_layout,
            Some(&raster),
            &mut mask,
            &[left_box, blue_box],
            Some(blue_box),
        );
        let from = point(px(426.442), px(start_y));
        let to = point(px(864.6667), px(256.53345));
        let wire = scene.route(from, to);
        assert_eq!(wire.at(0.), Some(from));
        assert_eq!(wire.at(1.), Some(to));
        let positions = (0..=1024)
            .map(|step| {
                let position = wire.at(step as f32 / 1024.);
                assert!(position.is_some(), "gap at {step}");
                position.unwrap()
            })
            .collect::<Vec<_>>();
        assert!(wire.build(1.5, false).is_some());
        let next = positions
            .iter()
            .copied()
            .find(|position| *position != from)
            .expect("non-start sample");
        assert!(
            next.x < from.x && (next.y - from.y).abs() < px(1.),
            "{next:?}"
        );
        assert!(
            positions.iter().any(|position| position.y < px(175.)),
            "expected route through the margin above both boxes"
        );
        for raw in wire.segment_bands() {
            let band = raw.dilate(px(0.75));
            assert!(!band.intersects(&left_box), "left box {band:?}");
            assert!(
                !band.intersects(&blue_box.inset(px(1.5))),
                "source interior {band:?}"
            );
            assert!(
                mask.blank_band(&raster, custom_layout.page, band),
                "ink in {band:?}"
            );
        }
    }
}
