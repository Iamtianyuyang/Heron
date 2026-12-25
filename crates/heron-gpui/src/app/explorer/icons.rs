use super::*;

macro_rules! icon {
    ($body:literal) => {
        concat!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">"#, $body, "</svg>").as_bytes()
    };
}

const OPEN: &[u8] = icon!(
    r#"<path d="M4 8.5V6.8c0-.7.6-1.3 1.3-1.3h4l1.8 1.8h7.6c.7 0 1.3.6 1.3 1.3v1.4M4 8.5h16l-1.8 9.4c-.1.6-.6 1.1-1.3 1.1H6.2c-.6 0-1.2-.5-1.3-1.1z"/>"#
);
const CLOSED: &[u8] = icon!(
    r#"<path d="M4 7.3c0-.7.6-1.3 1.3-1.3h4l1.8 1.8h7.6c.7 0 1.3.6 1.3 1.3v8.6c0 .7-.6 1.3-1.3 1.3H5.3c-.7 0-1.3-.6-1.3-1.3z"/>"#
);
const CODE: &[u8] = icon!(r#"<path d="m9 8.5-4 3.5 4 3.5M15 8.5l4 3.5-4 3.5"/>"#);
const DOCUMENT: &[u8] = icon!(r#"<path d="M6 4.5h8l4 4v11H6zM14 4.5v4h4M9 12h6M9 15h6"/>"#);
const FILE: &[u8] = icon!(r#"<path d="M6 4.5h8l4 4v11H6zM14 4.5v4h4"/>"#);
const TEST: &[u8] = icon!(
    r#"<path d="M9 4.5h6M10 4.5v5l-4.2 8.2c-.5 1 .2 2.3 1.4 2.3h9.6c1.2 0 1.9-1.3 1.4-2.3L14 9.5v-5M8 15h8"/>"#
);
const EXPERIMENT: &[u8] =
    icon!(r#"<circle cx="12" cy="12" r="7.5"/><path d="M10.5 9.5l4 2.5-4 2.5z"/>"#);
const DATA: &[u8] = icon!(
    r#"<ellipse cx="12" cy="6.5" rx="6.5" ry="2.5"/><path d="M5.5 6.5v11c0 1.4 2.9 2.5 6.5 2.5s6.5-1.1 6.5-2.5v-11M5.5 12c0 1.4 2.9 2.5 6.5 2.5s6.5-1.1 6.5-2.5"/>"#
);

fn category(entry: &TreeEntry, expanded: bool) -> (&'static [u8], u32) {
    if entry.is_dir {
        return if expanded {
            (OPEN, ACCENT)
        } else {
            (CLOSED, 0x6F7F95)
        };
    }
    let path = entry.path.to_ascii_lowercase();
    let name = entry.name.to_ascii_lowercase();
    if path.split('/').any(|part| matches!(part, "tests" | "test"))
        || name.starts_with("test_")
        || name.contains(".test.")
        || name.contains("_test.")
        || name.contains(".spec.")
    {
        (TEST, 0x6D7F70)
    } else if path.starts_with("experiments/") {
        (EXPERIMENT, MUTED)
    } else if path.starts_with("theory/")
        || path.starts_with("papers/")
        || is_markdown_path(&name)
        || name.ends_with(".pdf")
    {
        (DOCUMENT, 0x64798A)
    } else if path.starts_with("data/") {
        (DATA, MUTED)
    } else if path.starts_with("code/") || heron_app::has_cbm_source_extension(&name) {
        (CODE, OK)
    } else {
        (FILE, MUTED)
    }
}

pub(super) fn render(entry: &TreeEntry, expanded: bool) -> impl IntoElement {
    let (svg, color) = category(entry, expanded);
    gpui::svg()
        .data(svg)
        .size(px(16.))
        .flex_none()
        .text_color(rgb(color))
}
