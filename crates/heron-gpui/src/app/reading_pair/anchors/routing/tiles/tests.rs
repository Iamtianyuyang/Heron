use super::*;

fn rect(left: f32, top: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(left), px(top)), size(px(width), px(height)))
}

#[test]
fn checks_both_sides_of_tile_edges_at_fractional_scale_and_resets_on_new_image() {
    let mut ink = InkRows::default();
    let page = rect(10., -20., 97.5, 97.5);
    let mut raster = image::RgbaImage::from_pixel(65, 65, image::Rgba([255; 4]));
    raster.put_pixel(31, 32, image::Rgba([0, 0, 0, 39]));
    raster.put_pixel(32, 31, image::Rgba([220, 220, 220, 255]));
    raster.put_pixel(32, 32, image::Rgba([219, 220, 220, 40]));
    raster.put_pixel(64, 64, image::Rgba([0, 0, 0, 255]));
    let image = RenderImage::new([image::Frame::new(raster)]);
    assert!(ink.blank_band(&image, page, rect(56., 28., 1.9, 1.)));
    assert!(ink.blank_band(&image, page, rect(58., 26., 1., 1.9)));
    let crossing = rect(57., 27., 1.1, 1.1);
    assert!(!ink.blank_band(&image, page, crossing));
    assert!(!ink.blank_band(&image, page, rect(107., 77., 5., 5.)));
    let blank = image::RgbaImage::from_pixel(65, 65, image::Rgba([255; 4]));
    let replacement = RenderImage::new([image::Frame::new(blank)]);
    assert!(ink.blank_band(&replacement, page, crossing));
    assert!(ink.blank_band(&replacement, page, rect(107., 77., 5., 5.)));
}

#[test]
fn small_probe_only_decodes_its_own_tile_and_known_blank_rows_need_none() {
    let mut ink = InkRows::default();
    let raster = image::RgbaImage::from_pixel(1024, 1024, image::Rgba([255; 4]));
    let image = RenderImage::new([image::Frame::new(raster)]);
    let page = rect(0., 0., 4096., 4096.);
    let band = rect(900., 8., 4., 8.);
    assert!(ink.clear_right(&image, page, band));
    assert!(ink.blank_band(&image, page, band));
    assert_eq!(ink.tiles.0.iter().flatten().count(), 0);
    assert!(ink.blank_band(&image, page, rect(900., 1024., 4., 8.)));
    assert_eq!(ink.tiles.0.iter().flatten().count(), 1);
}
