use std::time::{SystemTime, UNIX_EPOCH};

use super::*;

pub(super) fn new_id(prefix: &str) -> Result<String, String> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    Ok(format!("{prefix}_{stamp:x}"))
}

impl Draft {
    pub(super) fn region(self, document: &DocumentState, tone: u8) -> Result<Region, String> {
        let pdf = document.pdf.as_ref().ok_or("请等待 PDF 打开")?;
        let area = PageArea {
            page: pdf.current_page as u32 + 1,
            left: self.start.x.min(self.end.x),
            top: self.start.y.min(self.end.y),
            right: self.start.x.max(self.end.x),
            bottom: self.start.y.max(self.end.y),
            digest: document.pdf_digest.clone().ok_or("请等待 PDF 校验完成")?,
        };
        let bytes = serde_json::to_vec(&area).map_err(|error| error.to_string())?;
        let quote = QuoteAnchor {
            text: String::new(),
            prefix: String::new(),
            suffix: String::new(),
            ordinal: 1,
            hash: format!("sha256:{}", heron_store::sha256_hex(&bytes)),
        };
        Ok(Region {
            id: new_id("reg_gpui")?,
            parent_id: None,
            kind: RegionKind::Other,
            label: format!("第 {} 页 · 原文框", area.page),
            theory: TheoryRange {
                path: document.path.clone(),
                heading: Vec::new(),
                start: quote.clone(),
                end: quote,
                area: Some(area),
            },
            summary: String::new(),
            source: Source::User,
            review: Review::Confirmed,
            muted: false,
            color: Some(tone),
            created_at: String::new(),
            updated_at: String::new(),
        })
    }

    pub(super) fn records(
        self,
        document: &DocumentState,
        code: CodeAnchor,
        tone: u8,
    ) -> Result<(Region, Link), String> {
        let mut region = self.region(document, tone)?;
        let area = region.theory.area.as_ref().ok_or("请先在论文上拖框")?;
        region.label = format!("第 {} 页 · 第 {} 行", area.page, code.start);
        let link = Link {
            id: new_id("lnk_gpui")?,
            region_id: Some(region.id.clone()),
            role: Role::Implements,
            theory: TheoryAnchor {
                path: document.path.clone(),
                heading: Vec::new(),
                quote: region.theory.start.clone(),
            },
            code,
            note: String::new(),
            source: Source::User,
            review: Review::Confirmed,
            muted: false,
            created_at: String::new(),
            updated_at: String::new(),
        };
        Ok((region, link))
    }
}

pub(super) struct PendingLink {
    pub(super) id: String,
    draft: Option<Draft>,
    revision: u64,
    selection: TextRange,
    region: Option<String>,
    link: Option<String>,
}

impl PendingLink {
    pub(super) fn new(
        app: &HeronApp,
        editor: &EditorDocument,
        id: String,
        draft: Option<Draft>,
    ) -> Self {
        Self {
            id,
            draft,
            revision: editor.revision(),
            selection: editor.selection(),
            region: app.selected_region.clone(),
            link: app.selected_link.clone(),
        }
    }

    pub(super) fn matches_draft(&self, draft: Option<Draft>) -> bool {
        draft == self.draft
    }

    pub(super) fn is_current(&self, app: &HeronApp) -> bool {
        let draft = app
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.draft);
        self.matches_draft(draft)
            && app.selected_region == self.region
            && app.selected_link == self.link
            && app.editor_marked_range.is_none()
            && app.editor.as_ref().is_some_and(|editor| {
                editor.revision() == self.revision && editor.selection() == self.selection
            })
    }
}

impl HeronApp {
    pub(super) fn plan_paper_box(
        &self,
        parameter: Option<TextRange>,
        editor: &EditorDocument,
    ) -> Result<(heron_app::BlockEdit, PendingLink), String> {
        let draft = self
            .reading_pair
            .as_ref()
            .and_then(|pair| pair.anchors.draft)
            .filter(|draft| !draft.dragging && draft.parameter == parameter.is_some())
            .ok_or("请先在论文上拖框")?;
        if self.editor_marked_range.is_some() {
            return Err("请先完成输入法编辑".into());
        }
        let code = if let Some(range) = parameter {
            if !editor.is_identifier(range) {
                return Err("请选择完整的变量名".into());
            }
            let mut code = self
                .code_anchor_for_range(range)
                .ok_or("请选择完整的变量名")?;
            code.symbol = Some(code.snippet.clone());
            code
        } else {
            self.active_code_anchor()
                .ok_or("请先保存源码，再选择非空代码行或代码选区")?
        };
        let document = self.document.as_ref().ok_or("论文已关闭")?;
        let session = self.session.as_ref().ok_or("项目已关闭")?;
        let tone = (session.registry().file.regions.len() % PALETTE.len()) as u8;
        let (region, link) = draft.records(document, code, tone)?;
        let pending = PendingLink::new(self, editor, link.id.clone(), Some(draft));
        let edit = session
            .plan_region_link(region, link, editor.file_hash())
            .map_err(|error| error.to_string())?;
        Ok((edit, pending))
    }
}
