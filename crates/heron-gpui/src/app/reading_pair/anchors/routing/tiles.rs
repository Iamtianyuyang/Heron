use super::*;

#[cfg(test)]
mod tests;

const SIDE: usize = u32::BITS as usize;
const MAX_TILES: usize = 36 * 1024;

#[derive(Default)]
pub(super) struct Tiles(Vec<Option<Box<[u32; SIDE]>>>);

fn read_tile(
    bytes: &[u8],
    width: usize,
    height: usize,
    left: usize,
    top: usize,
) -> Box<[u32; SIDE]> {
    let mut tile = Box::new([0; SIDE]);
    let length = (width - left).min(SIDE);
    for (index, mask) in tile.iter_mut().take(height - top).enumerate() {
        let offset = (top + index) * width + left;
        let row = &bytes[4 * offset..4 * (offset + length)];
        for (column, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
            *mask |= u32::from(has_ink(pixel)) << column;
        }
    }
    tile
}

impl InkRows {
    pub(in crate::app::reading_pair::anchors) fn blank_band(
        &mut self,
        image: &RenderImage,
        page: Bounds<Pixels>,
        area: Bounds<Pixels>,
    ) -> bool {
        let area = page.intersect(&area);
        if area.is_empty() {
            return true;
        }
        let Some(bytes) = image.as_bytes(0) else {
            return false;
        };
        self.select_image(image);
        let dimensions = image.size(0);
        let width = dimensions.width.0 as usize;
        let height = dimensions.height.0 as usize;
        let columns = width.div_ceil(SIDE);
        let count = columns.saturating_mul(height.div_ceil(SIDE));
        if count == 0 || count > MAX_TILES || bytes.len() < 4 * width * height {
            return false;
        }
        let horizontal = |value: Pixels| (value - page.left()) / page.size.width * width as f32;
        let vertical = |value: Pixels| (value - page.top()) / page.size.height * height as f32;
        let left = horizontal(area.left()) as usize;
        let right = (horizontal(area.right()).ceil() as usize).min(width);
        let top = vertical(area.top()) as usize;
        let bottom = (vertical(area.bottom()).ceil() as usize).min(height);
        if left >= right || top >= bottom {
            return true;
        }
        if self.tiles.0.is_empty() {
            self.tiles.0.resize_with(count, || None);
        }
        for row in top / SIDE..bottom.div_ceil(SIDE) {
            let origin = row * SIDE;
            let rows = top.saturating_sub(origin)..(bottom - origin).min(SIDE);
            if self.rightmost[origin + rows.start..origin + rows.end]
                .iter()
                .all(|edge| edge.is_some_and(|edge| edge <= left))
            {
                continue;
            }
            for column in left / SIDE..right.div_ceil(SIDE) {
                let start = column * SIDE;
                let bits = (u32::MAX << left.saturating_sub(start))
                    & (u32::MAX >> (start + SIDE).saturating_sub(right));
                let tile = self.tiles.0[row * columns + column]
                    .get_or_insert_with(|| read_tile(bytes, width, height, start, origin));
                if tile[rows.clone()].iter().any(|mask| mask & bits != 0) {
                    return false;
                }
            }
        }
        true
    }
}
