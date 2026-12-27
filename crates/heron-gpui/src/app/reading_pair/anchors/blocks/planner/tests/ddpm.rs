//! Exercise the real text-layer citation geometry against printed ink.
use super::*;
use crate::app::mcp_selection::{area_rect, cited_area};
use heron_domain::links::PageArea;
use heron_pdf::{PdfDocument, RenderOptions};

#[test]
#[ignore = "requires the public DDPM paper via HERON_DDPM_SAMPLE"]
fn left_column_training_step_reaches_the_code_without_crossing_sampling() {
    let doc =
        PdfDocument::open(std::env::var_os("HERON_DDPM_SAMPLE").expect("set HERON_DDPM_SAMPLE"))
            .unwrap();
    let training = PageArea {
        page: 4,
        left: 170552,
        top: 101422,
        right: 493252,
        bottom: 222749,
        digest: String::new(),
    };
    let page = doc.page_text(3).unwrap();
    let lines = page.lines_in_rect(area_rect(&training));
    assert_eq!(lines.len(), 8);
    let step = cited_area(&training, &lines[4..5]).unwrap();
    for width in [628., 525., 800.] {
        let info = doc.page(3).unwrap();
        let scale = (width * 2.) / info.width;
        let pdf = doc
            .render_page(
                3,
                RenderOptions {
                    scale,
                    ..Default::default()
                },
            )
            .unwrap();
        let image = RenderImage::new([image::Frame::new(
            image::RgbaImage::from_raw(pdf.width, pdf.height, pdf.rgba).unwrap(),
        )]);
        let layout = PageLayout {
            page: rect(240., 105., width, width * info.height / info.width),
            visible: rect(240., 105., width, 980.),
        };
        let mut ink = routing::InkRows::default();
        let frame = layout.area(&step);
        let sampling = layout.rect(point(500614, 101422), point(829448, 221801));
        let mut scene = Scene::new(
            layout,
            Some(&image),
            &mut ink,
            &[layout.area(&training), sampling],
            Some(frame),
        );
        let from = Side::Right.center(frame);
        let to = point(layout.visible.right() + px(26.), from.y);
        let preview = scene.review_route(frame, from, to);
        let start = scene.automatic_port(frame, from, to, true);
        let saved = scene.route(start, to);
        assert_eq!(
            preview, saved,
            "preview and saved connection differ at {width}"
        );
        assert!(preview.continuous_between(start, to), "gap at {width}");
        assert!(!preview.crosses(sampling), "crosses Algorithm 2 at {width}");
        assert!(scene.route_clear(&preview), "overlaps print at {width}");
        assert!(preview.build(1.75, true).is_some());
        assert!(saved.build(1.75, false).is_some());
    }
}
