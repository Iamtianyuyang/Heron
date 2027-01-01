use super::*;

fn is_false(value: &bool) -> bool {
    !value
}

/// A quoted passage as it appears in the saved registry format.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuoteView {
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub suffix: String,
}

/// Where a theory item came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum TheoryOrigin {
    /// An unsaved paper rectangle dragged on the current page.
    UnsavedDraft,
    /// An unsaved paper rectangle dragged on a parameter name.
    UnsavedParameterDraft,
    /// An unsaved text selection in the PDF text layer.
    PdfTextSelection,
    /// A saved, unmuted registry region the user has selected.
    SavedRegion,
}

/// Where a code item came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum CodeOrigin {
    /// A normal editor selection or caret line.
    EditorSelection,
    /// A gutter drag that covers whole lines.
    GutterLines,
    /// A saved, unmuted registry code block the user has selected.
    SavedCodeBlock,
}

/// Where a link item came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum LinkOrigin {
    /// The unsaved paper-to-code pairing the desktop is currently previewing.
    UnsavedDraftLink,
    /// A saved, unmuted registry link the user has selected.
    SelectedLink,
}

/// The paper document the snapshot was sampled from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectionPaperRef {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf_digest: Option<String>,
    /// One-based current page, when a PDF is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
}

/// The code document the snapshot was sampled from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectionCodeRef {
    pub path: String,
    pub buffer_dirty: bool,
    pub revision: u64,
}

/// One unsaved or saved paper rectangle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TheoryRangeItem {
    pub origin: TheoryOrigin,
    pub path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heading: Vec<String>,
    #[serde(rename = "startQuote")]
    pub start_quote: QuoteView,
    #[serde(rename = "endQuote")]
    pub end_quote: QuoteView,
    #[serde(default)]
    pub quote: QuoteView,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<PageArea>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub quote_truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_region_id: Option<String>,
    pub label: String,
}

/// A code anchor as it appears on links and pairings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodeAnchorView {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_column: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_column: Option<u32>,
    #[serde(default)]
    pub snippet: String,
    #[serde(default)]
    pub hash: String,
}

/// One code range in the current desktop selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodeRangeItem {
    pub origin: CodeOrigin,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub symbol: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_column: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_column: Option<u32>,
    pub snippet: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub snippet_truncated: bool,
    pub hash: String,
    pub buffer_dirty: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unresolved_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_block_id: Option<String>,
    pub label: String,
}

impl CodeRangeItem {
    /// The link-shaped projection of this range.
    pub fn view(&self) -> CodeAnchorView {
        CodeAnchorView {
            path: self.path.clone(),
            symbol: self.symbol.clone(),
            language: self.language.clone(),
            start: self.start,
            end: self.end,
            start_column: self.start_column,
            end_column: self.end_column,
            snippet: self.snippet.clone(),
            hash: self.hash.clone(),
        }
    }
}

impl CodeAnchorView {
    /// Label for a code anchor following the G2 rules.
    pub fn label(&self) -> String {
        code_anchor_label(
            &self.path,
            self.start,
            self.end,
            self.symbol.as_deref(),
            self.start_column,
        )
    }
}

/// Theory side of a link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TheoryAnchorView {
    pub path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heading: Vec<String>,
    #[serde(default)]
    pub quote: QuoteView,
}

/// One paper-to-code association.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinkItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region_id: Option<String>,
    pub origin: LinkOrigin,
    pub role: Role,
    #[serde(default)]
    pub note: String,
    pub theory: TheoryAnchorView,
    pub code: CodeAnchorView,
    pub label: String,
}

/// One saved frame-to-frame association.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FrameLinkItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub from_region_id: String,
    pub to_region_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_port: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_port: Option<String>,
    pub from_label: String,
    pub to_label: String,
    pub label: String,
}

/// One theory/code pairing by index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectionPairing {
    pub theory_index: usize,
    pub code_index: usize,
    pub label: String,
}

/// The whole read-only snapshot frozen at preview time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CurrentSelectionSnapshot {
    pub format: String,
    /// Epoch milliseconds, supplied by the sampler.
    pub captured_at: u64,
    pub registry_revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper: Option<SelectionPaperRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<SelectionCodeRef>,
    #[serde(default)]
    pub theory_ranges: Vec<TheoryRangeItem>,
    #[serde(default)]
    pub code_ranges: Vec<CodeRangeItem>,
    #[serde(default)]
    pub links: Vec<LinkItem>,
    #[serde(default)]
    pub frame_links: Vec<FrameLinkItem>,
    #[serde(default)]
    pub pairings: Vec<SelectionPairing>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub has_selected_saved_items: bool,
    #[serde(default)]
    pub empty: bool,
}

impl CurrentSelectionSnapshot {
    /// An empty snapshot for the given registry revision.
    pub fn empty(captured_at: u64, registry_revision: u64) -> Self {
        Self {
            format: SELECTION_FORMAT.to_string(),
            captured_at,
            registry_revision,
            paper: None,
            code: None,
            theory_ranges: Vec::new(),
            code_ranges: Vec::new(),
            links: Vec::new(),
            frame_links: Vec::new(),
            pairings: Vec::new(),
            has_selected_saved_items: false,
            empty: true,
        }
    }

    /// Recompute the `empty` marker from the collected arrays.
    pub fn refresh_empty(&mut self) {
        self.empty = self.theory_ranges.is_empty()
            && self.code_ranges.is_empty()
            && self.links.is_empty()
            && self.frame_links.is_empty();
    }

    /// Compact single-line JSON used as the shared material text.
    pub fn to_material_text(&self) -> Result<String, String> {
        serde_json::to_string(self).map_err(|error| error.to_string())
    }
}
