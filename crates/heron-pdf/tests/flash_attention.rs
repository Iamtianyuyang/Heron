use std::fs;
use std::path::{Path, PathBuf};

use heron_pdf::{PdfDocument, PdfError, RenderOptions};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("examples/flash-attention/papers/flash-attention.pdf")
}

#[test]
fn opens_real_paper_and_exposes_pages() {
    let document = PdfDocument::open(fixture()).expect("open FlashAttention");
    assert!(document.page_count() >= 10);
    assert!(document.pages().iter().all(|page| {
        page.width.is_finite() && page.height.is_finite() && page.width > 0.0 && page.height > 0.0
    }));
    assert!(matches!(
        document.page(document.page_count()),
        Err(PdfError::PageOutOfBounds { .. })
    ));
}

#[test]
fn renders_first_page_to_bounded_opaque_rgba() {
    let document = PdfDocument::open(fixture()).expect("open FlashAttention");
    let page = document
        .render_page(
            0,
            RenderOptions {
                scale: 0.5,
                ..RenderOptions::default()
            },
        )
        .expect("render first page");
    assert!(page.width > 100 && page.height > 100);
    assert_eq!(page.rgba.len(), page.stride() * page.height as usize);
    assert!(page
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| pixel[3] == 255));
    assert!(page
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .any(|pixel| pixel[..3] != [255, 255, 255]));
}

#[test]
fn extracts_and_locates_title_text() {
    let document = PdfDocument::open(fixture()).expect("open FlashAttention");
    let page = document.page_text(0).expect("extract first page");
    assert!(!page.is_empty());
    let found = page.locate("Flash Attention").expect("locate title");
    assert!(!found.rects.is_empty());
    assert!(found.rects.iter().all(|rect| {
        rect.x.is_finite()
            && rect.y.is_finite()
            && rect.x >= 0.0
            && rect.y >= 0.0
            && rect.right() <= 1.0
            && rect.bottom() <= 1.0
    }));
}

#[test]
fn reconstructs_readable_title_and_body_text() {
    let document = PdfDocument::open(fixture()).expect("open FlashAttention");
    let text = document.page_text(0).expect("extract first page").text();

    assert!(text.starts_with(
        "FlashAttention: Fast and Memory-Efficient Exact Attention\nwith IO-Awareness\n"
    ));
    assert!(!text.contains("F l a s h"));
    assert!(!text
        .chars()
        .any(|character| { ('\u{FB00}'..='\u{FB06}').contains(&character) }));
    assert!(text.contains(
        "Transformers are slow and memory-hungry on long sequences, since the time and memory complexity\n\
         of self-attention are quadratic in sequence length."
    ));
}

#[test]
fn enforces_file_and_render_limits_without_writing_fixture() {
    let path = fixture();
    let before = fs::read(&path).expect("read original");
    let error = PdfDocument::open_with_limit(&path, 128).expect_err("size limit");
    assert!(matches!(error, PdfError::TooLarge { max_bytes: 128, .. }));
    let document = PdfDocument::open(&path).expect("open FlashAttention");
    assert!(matches!(
        document.render_page(
            0,
            RenderOptions {
                scale: 0.0,
                ..RenderOptions::default()
            }
        ),
        Err(PdfError::InvalidScale)
    ));
    assert!(matches!(
        document.render_page(
            0,
            RenderOptions {
                scale: 100.0,
                max_pixels: 1000,
                max_side: 100
            }
        ),
        Err(PdfError::RenderTooLarge { .. })
    ));
    assert_eq!(fs::read(path).expect("read after"), before);
}

#[test]
fn rejects_invalid_and_oversized_inputs() {
    assert!(PdfDocument::from_bytes(b"not a pdf".to_vec()).is_err());
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("oversized.pdf");
    fs::write(&path, vec![0; 1025]).expect("write fixture");
    assert!(matches!(
        PdfDocument::open_with_limit(path, 1024),
        Err(PdfError::TooLarge {
            size: 1025,
            max_bytes: 1024
        })
    ));
}
