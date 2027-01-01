use super::*;

pub(super) fn is_blank_line_after(bytes: &[u8], start: usize) -> bool {
    let mut index = start;
    while index < bytes.len() && bytes[index] != b'\n' {
        if bytes[index] != b' ' && bytes[index] != b'\t' && bytes[index] != b'\r' {
            return false;
        }
        index += 1;
    }
    true
}

pub(super) fn convert_tag(tag: Tag<'_>) -> Element {
    match tag {
        Tag::Paragraph => Element::Paragraph,
        Tag::Heading {
            level, id, classes, ..
        } => Element::Heading {
            level: level.into(),
            id: id.map(String::from),
            classes: classes.into_iter().map(String::from).collect(),
        },
        Tag::BlockQuote(kind) => Element::BlockQuote(kind.map(Into::into)),
        Tag::CodeBlock(kind) => Element::CodeBlock(match kind {
            CmarkCodeBlockKind::Indented => CodeBlockKind::Indented,
            CmarkCodeBlockKind::Fenced(language) => {
                let language = language.trim();
                CodeBlockKind::Fenced((!language.is_empty()).then(|| language.to_string()))
            }
        }),
        Tag::HtmlBlock => Element::HtmlBlock,
        Tag::List(start) => Element::List(start),
        Tag::Item => Element::Item,
        Tag::FootnoteDefinition(label) => Element::FootnoteDefinition(String::from(label)),
        Tag::DefinitionList => Element::DefinitionList,
        Tag::DefinitionListTitle => Element::DefinitionListTitle,
        Tag::DefinitionListDefinition => Element::DefinitionListDefinition,
        Tag::Table(alignments) => Element::Table(alignments.into_iter().map(Into::into).collect()),
        Tag::TableHead => Element::TableHead,
        Tag::TableRow => Element::TableRow,
        Tag::TableCell => Element::TableCell,
        Tag::Emphasis => Element::Emphasis,
        Tag::Strong => Element::Strong,
        Tag::Strikethrough => Element::Strikethrough,
        Tag::Superscript => Element::Superscript,
        Tag::Subscript => Element::Subscript,
        Tag::Link {
            dest_url, title, ..
        } => Element::Link {
            target: LinkTarget::parse(&dest_url),
            title: title.into_string(),
        },
        Tag::Image {
            dest_url, title, ..
        } => Element::Image {
            target: LinkTarget::parse(&dest_url),
            title: title.into_string(),
        },
        Tag::MetadataBlock(kind) => Element::MetadataBlock(kind.into()),
    }
}

pub(super) fn is_block_end(end: TagEnd) -> bool {
    matches!(
        end,
        TagEnd::Paragraph
            | TagEnd::Heading(_)
            | TagEnd::BlockQuote(_)
            | TagEnd::CodeBlock
            | TagEnd::HtmlBlock
            | TagEnd::List(_)
            | TagEnd::Item
            | TagEnd::FootnoteDefinition
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::Table
            | TagEnd::TableHead
            | TagEnd::TableRow
            | TagEnd::TableCell
            | TagEnd::MetadataBlock(_)
    )
}

pub(super) fn normalize(text: &str) -> String {
    text.chars()
        .filter(|character| !character.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(super) fn append_normalized(
    output: &mut String,
    owners: &mut Vec<usize>,
    text: &str,
    owner: usize,
) {
    for character in text.chars().filter(|character| !character.is_whitespace()) {
        for lowercase in character.to_lowercase() {
            let mut buffer = [0; 4];
            output.push_str(lowercase.encode_utf8(&mut buffer));
            owners.resize(output.len(), owner);
        }
    }
}
