use super::*;
use heron_editor::{Position, TextRange};

impl HeronApp {
    /// Resolve the same PDF lines and source revision checked for the parent.
    /// Never derive a child from a model-supplied rectangle or column.
    pub(super) fn resolve_bindings(
        &self,
        job: &SelectionTask,
        part: &SelectionPart,
        parent: &PageArea,
    ) -> Result<Vec<(PageArea, CodeAnchor, String)>, String> {
        if part.bindings.is_empty() {
            return Ok(vec![]);
        }
        let source = part.source.as_ref().ok_or("编号需要对应源码。")?;
        let selection = job
            .selection
            .theory_ranges
            .first()
            .and_then(|r| r.area.as_ref())
            .ok_or("原文选区已失效。")?;
        let pdf = self
            .document
            .as_ref()
            .and_then(|d| d.pdf.as_ref())
            .ok_or("请回到原论文。")?;
        let page = pdf.texts.get(&pdf.current_page).ok_or("请等待原文加载。")?;
        let editor = self.editor.as_ref().ok_or("请先打开对应代码。")?;
        let spans = part
            .bindings
            .iter()
            .map(|pair| {
                let span = pair
                    .paper_span(&job.paper_lines)
                    .map_err(|_| format!("无法唯一定位符号 {}。", pair.symbol))?;
                Ok(((pair.paper_line - 1) as usize, span))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let glyphs = page.symbols_in_rect(area_rect(selection), &spans);
        part.bindings
            .iter()
            .zip(glyphs)
            .map(|(pair, glyph)| {
                let invalid = || {
                    format!(
                        "无法核对 {} → {}，请重新提问或仅连线。",
                        pair.symbol, pair.variable
                    )
                };
                let glyph = glyph
                    .filter(|g| g.text == pair.symbol)
                    .ok_or_else(invalid)?;
                let area = crate::app::mcp_selection::text_bounds(parent, &[glyph], 1000)?;
                if area.left >= area.right || !parent.strictly_contains(&area) {
                    return Err(invalid());
                }
                let cols = pair.code_span(source).map_err(|_| invalid())?;
                let line = (pair.code_line - 1) as usize;
                let range = TextRange {
                    start: Position {
                        line,
                        column: cols.start,
                    },
                    end: Position {
                        line,
                        column: cols.end,
                    },
                };
                if !editor.is_identifier(range) {
                    return Err(invalid());
                }
                let mut code = self.code_anchor_for_range(range).ok_or_else(invalid)?;
                if code.snippet != pair.variable {
                    return Err(invalid());
                }
                code.symbol = Some(pair.variable.clone());
                Ok((area, code, pair.symbol.clone()))
            })
            .collect()
    }
}
