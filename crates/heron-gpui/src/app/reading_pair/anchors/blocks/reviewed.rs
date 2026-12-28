//! A user-confirmed suggestion goes through the same verification, lock,
//! revision check, SQLite history and undo path as a manually drawn box.
use super::*;
use crate::app::mcp::ReviewedBox;

impl HeronApp {
    /// Only a fully released, unchanged paper draft can travel with a source
    /// preview. A new drag, the parameter tool and pending writes stay guarded.
    pub(in crate::app) fn same_review_draft(&self, area: &PageArea) -> bool {
        self.paper_draft_ready()
            && self.document.as_ref().is_some_and(|doc| {
                doc.pdf_digest.as_ref() == Some(&area.digest)
                    && doc
                        .pdf
                        .as_ref()
                        .is_some_and(|pdf| pdf.current_page + 1 == area.page as usize)
            })
            && self.reading_pair.as_ref().is_some_and(|pair| {
                pair.anchors.paper_queue.is_none()
                    && pair.anchors.draft_snapshot().is_some_and(|d| {
                        (d.left, d.top, d.right, d.bottom)
                            == (area.left, area.top, area.right, area.bottom)
                    })
            })
    }

    pub(in crate::app) fn load_review_source(
        &mut self,
        path: &str,
        line: u32,
        original: Option<&PageArea>,
        cx: &mut Context<Self>,
    ) -> bool {
        // Switching files resets PageAnchors. Detach only the rectangle that
        // the user sent, restoring it on success and on failure.
        let held = original
            .filter(|area| self.same_review_draft(area))
            .and_then(|_| self.reading_pair.as_mut()?.anchors.draft.take());
        let loaded = self.load_paired_source(path, Some(line), cx);
        if let (Some(draft), Some(pair)) = (held, self.reading_pair.as_mut()) {
            pair.anchors.draft = Some(draft);
        }
        loaded
    }

    pub(in crate::app) fn commit_reviewed_box(
        &mut self,
        proposal: ReviewedBox,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.guard_paper_note("采纳建议", cx)
            || self.guard_paper_queue(cx)
            || self.guard_component_composition(cx)
            || self.research_copy_open()
            || self.picking_parameter()
            || self.editor_marked_range.is_some()
        {
            return Err("请先完成当前编辑，再采纳建议。".into());
        }
        let pair = self
            .reading_pair
            .as_ref()
            .ok_or("请先打开论文与代码对照。")?;
        if pair.anchors.blocks.busy()
            || pair.anchors.adjustment.is_some()
            || pair.anchors.paper_pending.is_some()
            || pair.anchors.draft.is_some_and(|d| d.dragging)
        {
            return Err("请等待当前操作完成。".into());
        }
        let doc = self.document.as_ref().ok_or("论文已关闭。")?;
        let file = &self.session.as_ref().ok_or("项目已关闭。")?.registry().file;
        let area = &proposal.area;
        let existing = file
            .regions
            .iter()
            .find(|r| {
                r.theory.path == doc.path
                    && r.theory.area.as_ref() == Some(area)
                    && proposal.parent.as_ref() == Some(&r.id)
            })
            .or_else(|| {
                file.regions
                    .iter()
                    .find(|r| r.theory.path == doc.path && r.theory.area.as_ref() == Some(area))
            });
        if let Some(target) = existing {
            if target.muted || proposal.code.is_none() {
                return Err("这里已有原文框，未重复创建。".into());
            }
        }
        if existing.is_none()
            && file.regions.iter().any(|r| {
                r.theory.path == doc.path
                    && r.source == heron_domain::links::Source::User
                    && r.theory
                        .area
                        .as_ref()
                        .is_some_and(|inner| area.strictly_contains(inner))
            })
        {
            return Err("这个范围包含已有框。为保留原有层级，请改选更小的范围。".into());
        }
        let draft = Draft {
            start: Point {
                x: area.left,
                y: area.top,
            },
            end: Point {
                x: area.right,
                y: area.bottom,
            },
            parameter: false,
            dragging: false,
        };
        let tone = commit::next_tone(file);
        let (mut region, link) = if let Some(code) = proposal.code {
            let (region, link) = draft.records(doc, code, tone)?;
            (region, Some(link))
        } else {
            (draft.region(doc, tone)?, None)
        };
        if region.theory.area.as_ref() != Some(area) {
            return Err("论文已变化，请重新选择。".into());
        }
        // This is an explicit local decision. Preserve both the proposal's
        // provenance and the user's acceptance on the resulting region.
        region.parent_id = proposal.parent;
        region.summary = proposal.summary;
        region.label = proposal.title;
        if let Some(mut link) = link {
            if let Some(target) = existing {
                if proposal.bindings.is_empty()
                    && file.links.iter().any(|l| {
                        l.region_id.as_ref() == Some(&target.id)
                            && l.role == link.role
                            && l.code.path == link.code.path
                            && l.code.start == link.code.start
                            && l.code.end == link.code.end
                            && l.code.hash == link.code.hash
                    })
                {
                    return Err("已有这条关联，未重复创建。".into());
                }
                link.region_id = Some(target.id.clone());
                link.theory.path = target.theory.path.clone();
                link.theory.heading = target.theory.heading.clone();
                link.theory.quote = target.theory.start.clone();
                link.note = format!("{}\n{}", region.label, region.summary);
            }
            let mut bindings = Vec::new();
            for (i, (child_area, code, symbol)) in proposal.bindings.into_iter().enumerate() {
                let child_draft = Draft {
                    start: Point {
                        x: child_area.left,
                        y: child_area.top,
                    },
                    end: Point {
                        x: child_area.right,
                        y: child_area.bottom,
                    },
                    parameter: true,
                    dragging: false,
                };
                let color = ((usize::from(tone) + 1 + i) % PALETTE.len()) as u8;
                let (mut child, pair) = child_draft.records(doc, code, color)?;
                child.parent_id = link.region_id.clone();
                child.label = symbol;
                if let Some((_, provenance)) = region.summary.rsplit_once("\n\n") {
                    child.summary =
                        format!("{} → {}\n\n{}", child.label, pair.code.snippet, provenance);
                }
                bindings.push((child, pair));
            }
            self.start_block_change(
                commit::Action::Reviewed(existing.is_none().then_some(&region), &link, bindings),
                cx,
            );
        } else {
            self.enqueue_paper_region(region, cx);
        }
        Ok(())
    }
}
