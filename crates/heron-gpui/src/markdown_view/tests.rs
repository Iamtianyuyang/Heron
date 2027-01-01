use super::*;
use super::math::*;

#[test]
fn math_alphabets_preserve_special_glyphs_and_non_letters() {
    for (style, source, expected) in [
        (MathStyle::DoubleStruck, "CERZ01", "ℂ𝔼ℝℤ𝟘𝟙"),
        (MathStyle::Script, "LNg0", "ℒ𝒩ℊ0"),
        (MathStyle::Fraktur, "HRz中", "ℌℜ𝔷中"),
    ] {
        let rendered: String = source.chars().map(|ch| math_letter(style, ch)).collect();
        assert_eq!(rendered, expected);
    }
}

#[test]
fn block_ranges_cover_markdown_lines_for_scrolling() {
    let model = MarkdownModel::parse("# Title\n\npara\nsecond\n\n- one\n").unwrap();
    let ranges = block_line_ranges(&model);
    assert_eq!(ranges.len(), model.blocks().len());
    assert_eq!(block_index_for_line(&ranges, 1), Some(0));
    assert_eq!(block_index_for_line(&ranges, 3), Some(1));
    assert_eq!(block_index_for_line(&ranges, 6), Some(2));
    assert_eq!(block_index_for_line(&ranges, 99), Some(2));
    assert_eq!(block_index_for_line(&[], 1), None);
}
