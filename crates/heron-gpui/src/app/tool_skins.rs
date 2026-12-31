//! Tool skin icons decoded from a transparent PNG image.
//!
//! Builtin atlases hold a 2x2 grid of cells read row-major: scissors, buckle,
//! blank folded tab, paperclip. Imported images may also be a single icon,
//! which is shown for every tool. Each cell (or the single icon) is
//! alpha-trimmed and decoded into a GPUI `RenderImage`; the settings UI and
//! the runtime tool flourishes consume the result.

pub(super) mod library;

use std::io::Cursor;
use std::sync::Arc;

use gpui::RenderImage;
use image::{ImageFormat, ImageReader, RgbaImage};

const MAX_BYTES: usize = 8 * 1024 * 1024;
const ALPHA_THRESHOLD: u8 = 24;
const MAX_ICON_SIDE: u32 = 192;
const CELL_NAMES: [&str; 4] = ["剪刀", "卡扣", "空白折页", "回形针"];

#[derive(Clone)]
pub(super) struct Pack {
    pub(super) icons: [Arc<RenderImage>; 4],
}

impl Pack {
    pub(super) fn paint(
        &self,
        index: usize,
        window: &mut gpui::Window,
        bounds: gpui::Bounds<gpui::Pixels>,
    ) -> bool {
        window
            .paint_image(
                bounds,
                bounds,
                Default::default(),
                self.icons[index].clone(),
                0,
                false,
            )
            .is_ok()
    }
}

fn check_bytes(bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Err("皮肤图片为空".to_string());
    }
    if bytes.len() > MAX_BYTES {
        return Err("皮肤图片超过 8 MiB".to_string());
    }
    Ok(())
}

pub(super) fn decode(bytes: &[u8]) -> Result<Pack, String> {
    check_bytes(bytes)?;
    let (width, height) = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png)
        .into_dimensions()
        .map_err(|error| format!("无法读取皮肤图片：{error}"))?;
    if width != height {
        return Err("皮肤图必须是正方形".to_string());
    }
    if width % 2 != 0 {
        return Err("皮肤图边长必须是偶数".to_string());
    }
    if !(256..=2048).contains(&width) {
        return Err("皮肤图边长需在 256 到 2048 像素之间".to_string());
    }
    let decoded = image::load_from_memory_with_format(bytes, ImageFormat::Png)
        .map_err(|error| format!("无法解码皮肤图片：{error}"))?;
    let atlas = decoded.to_rgba8();
    if atlas.width() != width || atlas.height() != height {
        return Err("皮肤图尺寸与声明的图片不一致".to_string());
    }
    if !atlas.pixels().any(|pixel| pixel[3] > ALPHA_THRESHOLD) {
        return Err("皮肤图没有可见图案".to_string());
    }
    if !atlas.pixels().any(|pixel| pixel[3] < ALPHA_THRESHOLD) {
        return Err("皮肤图背景不透明，请使用透明背景".to_string());
    }
    let cell = width / 2;
    Ok(Pack {
        icons: [
            quadrant(&atlas, 0, cell)?,
            quadrant(&atlas, 1, cell)?,
            quadrant(&atlas, 2, cell)?,
            quadrant(&atlas, 3, cell)?,
        ],
    })
}

/// Decode an imported image. A valid 2x2 atlas is used as before; otherwise a
/// single transparent PNG (square or rectangular) becomes one icon shared by
/// every tool. The size bound is checked before the full image is decoded.
pub(super) fn decode_import(bytes: &[u8], index: usize) -> Result<Pack, String> {
    if let Ok(pack) = decode(bytes) {
        return Ok(pack);
    }
    check_bytes(bytes)?;
    let (width, height) = ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png)
        .into_dimensions()
        .map_err(|error| format!("无法读取皮肤图片：{error}"))?;
    if !(32..=2048).contains(&width) || !(32..=2048).contains(&height) {
        return Err("单图皮肤每边需在 32 到 2048 像素之间".to_string());
    }
    let decoded = image::load_from_memory_with_format(bytes, ImageFormat::Png)
        .map_err(|error| format!("无法解码皮肤图片：{error}"))?;
    let atlas = decoded.to_rgba8();
    if atlas.width() != width || atlas.height() != height {
        return Err("皮肤图尺寸与声明的图片不一致".to_string());
    }
    if !atlas.pixels().any(|pixel| pixel[3] > ALPHA_THRESHOLD) {
        return Err("皮肤图没有可见图案".to_string());
    }
    if !atlas.pixels().any(|pixel| pixel[3] < ALPHA_THRESHOLD) {
        return Err("皮肤图背景不透明，请使用透明背景".to_string());
    }
    let icon = trim_icon(&atlas, index, 0, 0, width, height)?;
    Ok(Pack {
        icons: std::array::from_fn(|_| icon.clone()),
    })
}

fn quadrant(atlas: &RgbaImage, index: usize, cell: u32) -> Result<Arc<RenderImage>, String> {
    trim_icon(
        atlas,
        index,
        (index as u32 % 2) * cell,
        (index as u32 / 2) * cell,
        cell,
        cell,
    )
}

/// Alpha-trim one icon from `atlas`, bound it to `MAX_ICON_SIDE`, and swap
/// RGBA to the BGRA bytes GPUI reads.
fn trim_icon(
    atlas: &RgbaImage,
    index: usize,
    origin_x: u32,
    origin_y: u32,
    width: u32,
    height: u32,
) -> Result<Arc<RenderImage>, String> {
    let name = CELL_NAMES[index];
    let side = width.min(height);
    // The outer 1% ring is treated as padding: stray dust there is ignored,
    // while a meaningful amount of ink means the cell was cropped.
    let border = ((side as f32 * 0.01).ceil() as u32).max(1);
    let dust_limit = (side / 4).max(16);

    let mut visible = false;
    let mut transparent = false;
    let mut edge_ink = 0u32;
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (width, height, 0u32, 0u32);
    for y in 0..height {
        for x in 0..width {
            let alpha = atlas.get_pixel(origin_x + x, origin_y + y)[3];
            if alpha <= ALPHA_THRESHOLD {
                transparent = true;
                continue;
            }
            visible = true;
            if x < border || y < border || x >= width - border || y >= height - border {
                edge_ink += 1;
                continue;
            }
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if edge_ink > dust_limit {
        return Err(format!("{name}图案贴边，可能被裁切"));
    }
    if !visible {
        return Err(format!("{name}区域没有可见图案"));
    }
    if !transparent {
        return Err(format!("{name}区域背景不透明"));
    }
    if max_x < min_x || max_y < min_y {
        return Err(format!("{name}图案太小"));
    }

    let icon_width = max_x - min_x + 1;
    let icon_height = max_y - min_y + 1;
    let longest = icon_width.max(icon_height);
    if longest < (side / 8).max(8) {
        return Err(format!("{name}图案太小"));
    }

    let mut icon = image::imageops::crop_imm(
        atlas,
        origin_x + min_x,
        origin_y + min_y,
        icon_width,
        icon_height,
    )
    .to_image();
    if longest > MAX_ICON_SIDE {
        let scale = MAX_ICON_SIDE as f32 / longest as f32;
        let target_width = ((icon_width as f32 * scale).round() as u32).max(1);
        let target_height = ((icon_height as f32 * scale).round() as u32).max(1);
        icon = image::imageops::resize(
            &icon,
            target_width,
            target_height,
            image::imageops::FilterType::Lanczos3,
        );
    }
    // GPUI reads BGRA bytes.
    for pixel in icon.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new([image::Frame::new(icon)])))
}

pub(super) const BUILTINS: [(&str, &str, &[u8]); 3] = [
    (
        "brass",
        "黄铜",
        include_bytes!("../../../../assets/tools/brass.png"),
    ),
    (
        "sage",
        "青瓷",
        include_bytes!("../../../../assets/tools/sage.png"),
    ),
    (
        "titanium",
        "钛灰",
        include_bytes!("../../../../assets/tools/titanium.png"),
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageEncoder, Rgba};

    fn encode(image: &RgbaImage) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(
                image.as_raw(),
                image.width(),
                image.height(),
                image::ExtendedColorType::Rgba8,
            )
            .expect("encode png");
        bytes
    }

    fn atlas_rect(width: u32, height: u32, fill: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut image = RgbaImage::new(width, height);
        for y in 0..height {
            for x in 0..width {
                image.put_pixel(x, y, Rgba(fill(x, y)));
            }
        }
        encode(&image)
    }

    fn atlas(size: u32, fill: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        atlas_rect(size, size, fill)
    }

    fn single_icon(width: u32, height: u32) -> Vec<u8> {
        atlas_rect(width, height, |x, y| {
            let inside = (width / 4..width * 3 / 4).contains(&x)
                && (height / 4..height * 3 / 4).contains(&y);
            if inside {
                [20, 90, 200, 255]
            } else {
                [0, 0, 0, 0]
            }
        })
    }

    fn interior(cell: u32, x: u32, y: u32) -> bool {
        (cell / 4..cell * 3 / 4).contains(&x) && (cell / 4..cell * 3 / 4).contains(&y)
    }

    fn icons_at(size: u32) -> Vec<u8> {
        let cell = size / 2;
        atlas(size, |x, y| {
            if interior(cell, x % cell, y % cell) {
                [20, 90, 200, 255]
            } else {
                [0, 0, 0, 0]
            }
        })
    }

    fn cropped_icons_at(size: u32) -> Vec<u8> {
        let cell = size / 2;
        atlas(size, |x, y| {
            if x < cell {
                return [20, 90, 200, 255];
            }
            if interior(cell, x % cell, y % cell) {
                [20, 90, 200, 255]
            } else {
                [0, 0, 0, 0]
            }
        })
    }

    #[test]
    fn decodes_every_builtin_pack() {
        for (id, label, bytes) in BUILTINS {
            decode(bytes).unwrap_or_else(|error| panic!("{id} ({label}): {error}"));
        }
    }

    #[test]
    fn decodes_a_transparent_atlas() {
        decode(&icons_at(256)).expect("valid transparent atlas");
    }

    #[test]
    fn rejects_malformed_bytes() {
        assert!(decode(b"\x89PNG\r\n\x1a\nnope").is_err());
        assert!(decode(b"not a png").is_err());
    }

    #[test]
    fn rejects_oversized_input() {
        let error = decode(&vec![0u8; MAX_BYTES + 1])
            .err()
            .expect("oversized input");
        assert!(error.contains("8 MiB"), "{error}");
    }

    #[test]
    fn rejects_wrong_dimensions() {
        assert!(decode(&encode(&RgbaImage::new(256, 300))).is_err());
        assert!(decode(&encode(&RgbaImage::new(257, 257))).is_err());
        assert!(decode(&encode(&RgbaImage::new(128, 128))).is_err());
    }

    #[test]
    fn rejects_blank_atlas() {
        let error = decode(&atlas(256, |_, _| [0, 0, 0, 0]))
            .err()
            .expect("blank atlas");
        assert!(error.contains("没有可见图案"), "{error}");
    }

    #[test]
    fn rejects_opaque_background() {
        let error = decode(&atlas(256, |_, _| [10, 20, 30, 255]))
            .err()
            .expect("opaque atlas");
        assert!(error.contains("背景不透明"), "{error}");
    }

    #[test]
    fn rejects_cropped_cells() {
        let error = decode(&cropped_icons_at(256)).err().expect("cropped cell");
        assert!(error.contains("裁切"), "{error}");
    }

    #[test]
    fn imports_a_single_transparent_icon() {
        let bytes = single_icon(200, 120);
        assert!(decode(&bytes).is_err());
        let pack = decode_import(&bytes, 2).expect("single transparent icon");
        assert!(Arc::ptr_eq(&pack.icons[0], &pack.icons[1]));
        assert!(Arc::ptr_eq(&pack.icons[0], &pack.icons[3]));
    }

    #[test]
    fn import_prefers_a_valid_atlas_over_a_single_icon() {
        let pack = decode_import(&icons_at(256), 0).expect("valid atlas");
        assert!(!Arc::ptr_eq(&pack.icons[0], &pack.icons[1]));
    }

    #[test]
    fn single_import_rejects_sizes_outside_32_to_2048() {
        let small = decode_import(&single_icon(24, 200), 0)
            .err()
            .expect("too narrow");
        assert!(small.contains("32 到 2048"), "{small}");
        assert!(decode_import(&single_icon(200, 3000), 0).is_err());
    }

    #[test]
    fn single_import_rejects_an_opaque_image() {
        let error = decode_import(&atlas_rect(96, 96, |_, _| [10, 20, 30, 255]), 0)
            .err()
            .expect("opaque single icon");
        assert!(error.contains("背景不透明"), "{error}");
    }
}
