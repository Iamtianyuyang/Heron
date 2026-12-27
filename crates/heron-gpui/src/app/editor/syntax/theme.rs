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
        syntax.keyword = token("#6737A0");
        syntax.variable = token("#23334A");
        syntax.function = token("#14549D");
        syntax.number = token("#9C430D");
        syntax.string = token("#086448");
        syntax.comment = token("#556374");
        syntax.comment_doc = syntax.comment;
        syntax.type_ = token("#206462");
        syntax.boolean = token("#8B3D48");
        syntax.constant = syntax.boolean;
        syntax.constructor = syntax.function;
        syntax.preproc = syntax.keyword;
        syntax.property = syntax.variable;
        syntax.attribute = syntax.function;
        syntax.variable_special = syntax.keyword;
        syntax.operator = token("#435167");
        syntax.punctuation = syntax.operator;
        syntax.punctuation_bracket = syntax.operator;
        syntax.punctuation_delimiter = syntax.operator;
        theme
    });
    &THEME
}
