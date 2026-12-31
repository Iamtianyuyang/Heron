use super::*;
use gpui_component::highlighter::ThemeStyle;
use std::sync::LazyLock;

fn token(color: &str) -> Option<ThemeStyle> {
    Some(serde_json::from_value(serde_json::json!({"color": color})).expect("editor theme color"))
}

pub(in crate::app::editor) fn editor_theme() -> &'static Arc<HighlightTheme> {
    static THEME: LazyLock<Arc<HighlightTheme>> = LazyLock::new(|| {
        let mut theme = HighlightTheme::default_light();
        let style = &mut Arc::make_mut(&mut theme).style;
        style.editor_foreground = Some(rgb(TEXT).into());
        style.editor_background = Some(rgb(PANEL).into());
        let syntax = &mut style.syntax;
        syntax.keyword = token("#784337");
        syntax.variable = token("#222421");
        syntax.function = token("#285961");
        syntax.number = token("#814A1C");
        syntax.string = token("#406036");
        syntax.comment = token("#626660");
        syntax.comment_doc = syntax.comment;
        syntax.type_ = token("#50516A");
        syntax.boolean = token("#823D49");
        syntax.constant = syntax.boolean;
        syntax.constructor = syntax.function;
        syntax.preproc = syntax.keyword;
        syntax.property = syntax.variable;
        syntax.attribute = syntax.function;
        syntax.variable_special = syntax.keyword;
        syntax.operator = token("#494C48");
        syntax.punctuation = syntax.operator;
        syntax.punctuation_bracket = syntax.operator;
        syntax.punctuation_delimiter = syntax.operator;
        theme
    });
    &THEME
}

#[cfg(test)]
mod tests {
    use super::*;

    type Channels = (f32, f32, f32);

    fn channels(style: Option<ThemeStyle>) -> Channels {
        let style: gpui::HighlightStyle = style.expect("syntax token").into();
        let color: gpui::Rgba = style.color.expect("syntax token color").into();
        (color.r, color.g, color.b)
    }

    fn luminance(color: Channels) -> f32 {
        fn channel(value: f32) -> f32 {
            if value <= 0.040_45 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(color.0) + 0.7152 * channel(color.1) + 0.0722 * channel(color.2)
    }

    fn contrast(first: Channels, second: Channels) -> f32 {
        let (first, second) = (luminance(first), luminance(second));
        (first.max(second) + 0.05) / (first.min(second) + 0.05)
    }

    #[test]
    fn syntax_palette_separates_roles_and_stays_readable_on_white() {
        let syntax = &editor_theme().style.syntax;
        let tokens = [
            ("keyword", syntax.keyword),
            ("variable", syntax.variable),
            ("function", syntax.function),
            ("number", syntax.number),
            ("string", syntax.string),
            ("comment", syntax.comment),
            ("type", syntax.type_),
            ("boolean", syntax.boolean),
            ("operator", syntax.operator),
        ];
        assert_eq!(PANEL, 0x00FF_FFFF, "readability is measured on white PANEL");
        let panel = rgb(PANEL);
        let panel = (panel.r, panel.g, panel.b);
        let mut colors = Vec::with_capacity(tokens.len());
        for (name, style) in tokens {
            let color = channels(style);
            let ratio = contrast(color, panel);
            assert!(ratio >= 4.5, "{name} contrast {ratio:.2}:1 against PANEL");
            colors.push((name, color));
        }
        let role = |name: &str| colors.iter().find(|(token, _)| *token == name).unwrap().1;
        for (first, second) in [
            ("keyword", "function"),
            ("keyword", "variable"),
            ("function", "variable"),
        ] {
            assert_ne!(
                role(first),
                role(second),
                "{first} and {second} must not share a color"
            );
        }
    }

    #[test]
    fn syntax_palette_keeps_derived_aliases_on_their_source_colors() {
        let syntax = &editor_theme().style.syntax;
        for (alias, source) in [
            (syntax.comment_doc, syntax.comment),
            (syntax.constant, syntax.boolean),
            (syntax.constructor, syntax.function),
            (syntax.preproc, syntax.keyword),
            (syntax.property, syntax.variable),
            (syntax.attribute, syntax.function),
            (syntax.variable_special, syntax.keyword),
            (syntax.punctuation, syntax.operator),
            (syntax.punctuation_bracket, syntax.operator),
            (syntax.punctuation_delimiter, syntax.operator),
        ] {
            assert_eq!(channels(alias), channels(source));
        }
    }
}
