//! Single-colour 20 unit strokes. Icons supplement labels, and never set hit sizes.
use gpui::{px, rgb, Styled};

macro_rules! path {
    ($d:literal) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" fill="none" stroke="black" stroke-width="1.55" stroke-linecap="round" stroke-linejoin="round"><path d=""#,
            $d,
            r#""/></svg>"#
        ).as_bytes()
    };
}

#[derive(Clone, Copy)]
pub(in crate::app) enum Icon {
    Document,
    Functions,
    History,
    Write,
    Settings,
    Window,
    Info,
    Project,
    Search,
    Network,
    Canvas,
    Code,
    Note,
    Branch,
    Back,
    Arrow,
    More,
    Chevron,
}

impl Icon {
    pub(in crate::app) fn draw(self, size: f32, color: u32) -> gpui::Svg {
        let data = match self {
            Self::Document => path!("M5 2.5h7l4 4v10a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1v-13a1 1 0 0 1 1-1ZM11.5 2.8V7h4M7 10h6M7 13h4"),
            Self::Functions => path!("M8 3h4v4H8zM3 13h5v4H3zM12 13h5v4h-5zM10 7v3M5.5 13v-3h9v3"),
            Self::History => path!("M3 4v4h4M3.3 7.7a7 7 0 1 1 .6 6M10 6v4l3 2"),
            Self::Write => path!("M13.5 3.5a2.1 2.1 0 0 1 3 3l-9.6 9.6L3 17l.9-3.9zM12 5l3 3M11 17h6"),
            Self::Settings => path!("M3 6h3m4 0h7M3 14h7m4 0h3M10 6a2 2 0 1 1-4 0 2 2 0 0 1 4 0ZM14 14a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z"),
            Self::Project => path!("M2.5 5a1 1 0 0 1 1-1h4l2 2h7a1 1 0 0 1 1 1v8a1 1 0 0 1-1 1h-13a1 1 0 0 1-1-1zM3 8.5h14"),
            Self::Search => path!("M14 8.4A5.6 5.6 0 1 1 2.8 8.4a5.6 5.6 0 0 1 11.2 0ZM12.5 12.5l4.6 4.6"),
            Self::Network => path!("M4 10h4m1.8-2V4h4M10 12v4h4M4 10a1.25 1.25 0 1 1-2.5 0A1.25 1.25 0 0 1 4 10ZM12 10a2 2 0 1 1-4 0 2 2 0 0 1 4 0ZM17 4a1.5 1.5 0 1 1-3 0 1.5 1.5 0 0 1 3 0ZM17 16a1.5 1.5 0 1 1-3 0 1.5 1.5 0 0 1 3 0Z"),
            Self::Window => path!("M4 3.5h12A1.5 1.5 0 0 1 17.5 5v10a1.5 1.5 0 0 1-1.5 1.5H4A1.5 1.5 0 0 1 2.5 15V5A1.5 1.5 0 0 1 4 3.5ZM3 7.5h14"),
            Self::Info => path!("M17.5 10A7.5 7.5 0 1 1 2.5 10A7.5 7.5 0 0 1 17.5 10ZM10 9.5V14M10 6v.3"),
            Self::Canvas => path!("M3 3h5v5H3zM12 12h5v5h-5zM8 5.5h5a1.5 1.5 0 0 1 1.5 1.5v5M3 12h5v5H3z"),
            Self::Code => path!("m6 5-5 5 5 5m8-10 5 5-5 5M11.7 3l-3.4 14"),
            Self::Note => path!("M3 4.5A1.5 1.5 0 0 1 4.5 3h11A1.5 1.5 0 0 1 17 4.5v7a1.5 1.5 0 0 1-1.5 1.5H9l-5 4v-4a1.5 1.5 0 0 1-1-1.5zM6.5 6.7h7M6.5 9.7H11"),
            Self::Branch => path!("M6 10h2c3 0 1-5 5-5h1M8 10c3 0 1 5 5 5h1M6 10a2 2 0 1 1-4 0 2 2 0 0 1 4 0ZM18 5a2 2 0 1 1-4 0 2 2 0 0 1 4 0ZM18 15a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z"),
            Self::Arrow => path!("M2 10h15M12 5l5 5-5 5"),
            Self::Back => path!("M18 10H3m6-6-6 6 6 6"),
            Self::More => path!("M4 9.4a.6.6 0 1 0 0 1.2.6.6 0 0 0 0-1.2ZM10 9.4a.6.6 0 1 0 0 1.2.6.6 0 0 0 0-1.2ZM16 9.4a.6.6 0 1 0 0 1.2.6.6 0 0 0 0-1.2Z"),
            Self::Chevron => path!("m5 8 5 5 5-5"),
        };
        gpui::svg()
            .data(data)
            .size(px(size))
            .flex_none()
            .text_color(rgb(color))
    }
}
