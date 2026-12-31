use super::*;
use heron_domain::links::{CodeBlock, FrameEndpoint, FrameOwner, LinksFile};
use ports::{CustomPortSelection, Port};
pub(in crate::app::reading_pair::anchors) use ports::{FrameKey, PortKey};
pub(in crate::app::reading_pair::anchors) use route::Route;

mod actions;
mod bundle;
mod bundle_geometry;
mod bundle_input;
mod code_resize;
mod commands;
mod commit;
mod connections;
mod density;
mod drag;
mod frame_links;
mod hit;
mod overlay;
mod paths;
mod planner;
pub(super) mod ports;
mod ports_edit;
mod queue;
mod removal;
mod reviewed;
mod route;
mod source_hit;
#[cfg(test)]
mod tests;

/// 含注释 / 含证据的线不许就地断开：拒绝，不走确认框。
pub(super) const WIRE_CONTENT_REFUSAL: &str = "含注释 · 先清除再断开";

pub(super) use frame_links::FrameEnd;
pub(super) use overlay::Overlay;
pub(super) use paths::WirePaths;
pub(in crate::app::reading_pair) use planner::Side;
pub(super) use ports::SpreadCache;
pub(super) use queue::PaperQueue;

#[derive(PartialEq, Eq, Hash)]
pub(super) struct CodeKey<'a>(&'a str, u32, u32, Option<u32>, Option<u32>, &'a str);

impl<'a> From<&'a CodeAnchor> for CodeKey<'a> {
    fn from(anchor: &'a CodeAnchor) -> Self {
        Self(
            &anchor.path,
            anchor.start,
            anchor.end,
            anchor.start_column,
            anchor.end_column,
            &anchor.hash,
        )
    }
}

impl HeronApp {
    /// 某点是否落在本帧任一启用端口的裁边 hit_area 内（seam_core 让位判定用）。
    pub(in crate::app) fn port_hit_at(&self, position: Point<Pixels>) -> bool {
        self.reading_pair.as_ref().is_some_and(|pair| {
            pair.anchors
                .blocks
                .painted_port_hits
                .borrow()
                .iter()
                .any(|area| area.contains(&position))
        })
    }
}

impl HeronApp {
    /// Load the persisted bundle layout for the current paper/source pair.
    pub(in crate::app::reading_pair) fn restore_wire_layout(&mut self) {
        let (Some(session), Some(document), Some(pair)) = (
            self.session.as_ref(),
            self.document.as_ref(),
            self.reading_pair.as_mut(),
        ) else {
            return;
        };
        if let Some(raw) = session.wire_layout(&document.path, &pair.path) {
            pair.anchors.blocks.bundle.load_layout(raw);
        }
    }

    /// Persist the current bundle layout; the session dedups unchanged state.
    pub(in crate::app::reading_pair) fn persist_wire_layout(&mut self, cx: &mut Context<Self>) {
        let (Some(session), Some(document), Some(pair)) = (
            self.session.as_mut(),
            self.document.as_ref(),
            self.reading_pair.as_ref(),
        ) else {
            return;
        };
        let request = session.request_wire_layout(
            &document.path,
            &pair.path,
            pair.anchors.blocks.bundle.encode_layout(),
        );
        self.dispatch_preference(request, cx);
    }
}

#[derive(Default)]
pub(super) struct Blocks {
    bundle: bundle::State,
    bundle_input: bundle_input::Input,
    /// 最近一帧每条线的绘制几何。测试用它找点击点；S3b 的断线回缩要拿它当
    /// 「线离场前长什么样」的快照——线一删就没有别的来源了。
    painted_routes: RefCell<HashMap<String, Route>>,
    #[cfg(test)]
    painted_readonly_end: Cell<Option<Point<Pixels>>>,
    /// 与 `painted_routes` 同帧的线色，回缩动画要按原色画。
    painted_tones: RefCell<HashMap<String, u32>>,
    /// 本帧已启用端口裁边后的 hit_area（不含计数徽标），给 seam_core 让位用。
    painted_port_hits: RefCell<Vec<Bounds<Pixels>>>,
    planner: RefCell<planner::Cache>,
    pub(super) selected_port: Cell<Option<Point<Pixels>>>,
    regions: Vec<usize>,
    parents: HashMap<String, String>,
    connections: connections::Index,
    choosing_stroke: bool,
    code: Vec<(u32, u32, usize)>,
    valid: RefCell<HashMap<String, bool>>,
    editor: Option<(u64, bool)>,
    file_hash: String,
    pending: Option<commit::Pending>,
    drag: Option<drag::WireDrag>,
    pub(super) callout: RefCell<overlay::Callout>,
    pub(super) refusal: Option<String>,
    operation: Option<commands::Operation>,
    selected_code: Option<String>,
    selected_source_link: Option<String>,
    selected_custom_port: Option<CustomPortSelection>,
    code_resize: Option<code_resize::CodeResize>,
    actions: Option<Arc<actions::Menu>>,
}

impl Blocks {
    pub(super) fn crosses_wire(&self, bounds: Bounds<Pixels>) -> bool {
        self.painted_routes
            .borrow()
            .values()
            .any(|route| route.crosses(bounds))
    }

    pub(super) fn refresh_editor(&mut self, editor: &EditorDocument) {
        let key = (editor.revision(), editor.dirty());
        if self.editor != Some(key) || self.file_hash != editor.file_hash() {
            self.valid.get_mut().clear();
            self.drag = None;
            self.operation = None;
            self.editor = Some(key);
            editor.file_hash().clone_into(&mut self.file_hash);
        }
    }

    pub(super) fn refresh_page(
        &mut self,
        session: &ProjectSession,
        standalone: HashSet<usize>,
        path: &str,
    ) {
        let file = &session.registry().file;
        let key = (session.generation(), session.state().registry_revision);
        self.connections.refresh(file, key);
        self.regions = standalone.into_iter().collect();
        self.regions.sort_unstable();
        self.code = file
            .code_blocks
            .iter()
            .enumerate()
            .filter_map(|(index, block)| {
                (block.code.path == path).then_some((block.code.start, block.code.end, index))
            })
            .collect();
        self.code.sort_unstable();
        let mut longest = 0;
        for (_, end, _) in &mut self.code {
            longest = longest.max(*end);
            *end = longest;
        }
        self.valid.get_mut().clear();
        if let Some(selected) = self.selected_custom_port.take() {
            let owner = if selected.endpoint.paper {
                Some(FrameOwner::region(selected.endpoint.id.clone()))
            } else {
                file.frame_owner(&FrameEndpoint::Code(selected.endpoint.id.clone()))
            };
            self.selected_custom_port = owner.and_then(|owner| {
                let port = selected
                    .key
                    .port
                    .filter(|port| file.frame_port(&owner, port).is_some())?;
                Some(CustomPortSelection {
                    key: PortKey {
                        frame: FrameKey::from_owner(&owner),
                        port: Some(port),
                    },
                    endpoint: selected.endpoint,
                })
            });
        }
        self.cancel();
    }

    #[allow(dead_code)]
    pub(super) fn shared_count(&self, id: &str, paper: bool) -> usize {
        self.connections.shared_count(id, paper)
    }

    pub(super) fn shared_count_key(&self, key: &PortKey) -> usize {
        self.connections.count_key(key)
    }

    pub(super) fn shared_count_link(
        &self,
        file: &LinksFile,
        link: &heron_domain::links::Link,
        paper: bool,
    ) -> usize {
        self.connections
            .count_key(&ports::link_port_key(file, link, paper))
    }

    pub(super) fn index_parents(&mut self, file: &LinksFile, regions: &HashMap<&str, usize>) {
        self.parents.clear();
        self.parents
            .extend(regions.iter().filter_map(|(&id, &index)| {
                let parent = file.regions[index].parent_id.as_ref()?;
                Some((id.to_owned(), parent.clone()))
            }));
    }

    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(super) fn code_resizing(&self) -> bool {
        self.code_resize.is_some()
    }

    pub(super) fn busy(&self) -> bool {
        self.dragging()
            || self.code_resizing()
            || self.pending.is_some()
            || self.operation.is_some()
    }

    pub(super) fn saving_link(&self) -> bool {
        matches!(self.pending, Some(commit::Pending::Saving(_)))
    }

    pub(super) fn cancel_quick_link(&mut self) {
        if matches!(&self.pending,
            Some(commit::Pending::Verifying(change)) if matches!(**change, commit::Change::Quick(_)))
        {
            self.pending = None;
        }
    }

    pub(super) fn cancel(&mut self) -> bool {
        if self.saving_link() {
            return false;
        }
        let busy = self.busy();
        self.drag = None;
        self.code_resize = None;
        self.operation = None;
        self.pending = None;
        busy
    }

    pub(super) fn hint(&self) -> Option<&'static str> {
        if self.saving_link() {
            return Some("正在保存关联，请稍候");
        }
        if self.pending.is_some() {
            return Some("正在校验文件 · Esc 取消");
        }
        if let Some(resize) = &self.code_resize {
            return Some(if resize.error.is_some() {
                "目标范围不可用 · Esc 取消"
            } else {
                "拖动调整代码框 · 松手保存，Esc 取消"
            });
        }
        if matches!(
            self.operation,
            Some(commands::Operation::FrameRewire { .. })
        ) {
            return Some("改接框间关联 · 点击另一个框或圆点 · Esc 取消");
        }
        self.drag.as_ref().map(drag::WireDrag::hint)
    }
}

impl HeronApp {
    pub(in crate::app::reading_pair) fn cached_code_match(
        &self,
        id: &str,
        code: &CodeAnchor,
    ) -> bool {
        let Some(pair) = &self.reading_pair else {
            return false;
        };
        if pair.anchors.cache_key.is_none() {
            return self.matches_code_anchor(code);
        }
        let cache = &pair.anchors.blocks.valid;
        if let Some(&valid) = cache.borrow().get(id) {
            return valid;
        }
        let valid = self.matches_code_anchor(code);
        cache.borrow_mut().insert(id.to_owned(), valid);
        valid
    }

    pub(super) fn resume_unlinked_pair(&mut self, cx: &mut Context<Self>) {
        let (Some(session), Some(document)) = (&self.session, &self.document) else {
            return;
        };
        if self.reading_pair.is_some() {
            return;
        }
        let file = &session.registry().file;
        if self.selected_region.as_ref().is_none_or(|id| {
            !file.regions.iter().any(|region| {
                &region.id == id
                    && !region.muted
                    && region.theory.path == document.path
                    && region
                        .theory
                        .area
                        .as_ref()
                        .is_some_and(|area| Some(&area.digest) == document.pdf_digest.as_ref())
            })
        }) {
            return;
        }
        let Some(first) = file.code_blocks.first() else {
            return;
        };
        if file
            .code_blocks
            .iter()
            .any(|block| block.code.path != first.code.path)
        {
            return;
        }
        let path = first.code.path.clone();
        let code = first.code.clone();
        if self.load_paired_source(&path, None, cx) {
            self.restore_pair_sidebar();
            if self.matches_code_anchor(&code) {
                self.jump_to_source_line(code.start, cx);
            }
        }
    }

    pub(in crate::app) fn page_frames(&self) -> impl Iterator<Item = (&PageArea, &str, u32)> {
        self.reading_pair
            .as_ref()
            .zip(self.session.as_ref())
            .into_iter()
            .flat_map(move |(pair, session)| {
                let file = &session.registry().file;
                let mut seen = pair.anchors.regions_may_repeat.then(HashSet::new);
                let linked = self.page_links().filter_map(move |(area, link, color)| {
                    let id = link.region_id.as_deref()?;
                    seen.as_mut()
                        .is_none_or(|seen| seen.insert(id))
                        .then_some((area, id, color))
                });
                linked.chain(
                    pair.anchors
                        .blocks
                        .regions
                        .iter()
                        .filter_map(move |&index| {
                            let region = file.regions.get(index)?;
                            let color =
                                PALETTE[region.color.unwrap_or_default() as usize % PALETTE.len()];
                            Some((
                                pair.anchors.displayed_area(region)?,
                                region.id.as_str(),
                                color,
                            ))
                        }),
                )
            })
    }

    pub(in crate::app::reading_pair) fn paper_summaries(
        &self,
    ) -> impl Iterator<Item = (&Region, u32)> {
        self.reading_pair
            .as_ref()
            .zip(self.session.as_ref())
            .into_iter()
            .flat_map(move |(pair, session)| {
                let file = &session.registry().file;
                let anchors = &pair.anchors;
                let mut seen = HashSet::new();
                let linked = anchors.links.iter().filter_map(move |&(region, link)| {
                    (!self
                        .snapshot_ui
                        .checkpoint_paper_stale(&file.links.get(link)?.id))
                    .then_some(region)
                });
                linked
                    .chain(anchors.blocks.regions.iter().copied())
                    .filter_map(move |index| {
                        let region = file.regions.get(index)?;
                        if region.summary.trim().is_empty() || !seen.insert(index) {
                            return None;
                        }
                        Some((
                            region,
                            PALETTE[region.color.unwrap_or_default() as usize % PALETTE.len()],
                        ))
                    })
            })
    }

    pub(super) fn paper_block_at(
        &self,
        layout: PageLayout,
        position: Point<Pixels>,
    ) -> Option<String> {
        self.page_frames()
            .filter(|(area, _, _)| layout.area(area).contains(&position))
            .min_by_key(|(area, _, _)| {
                u64::from(area.right - area.left) * u64::from(area.bottom - area.top)
            })
            .map(|(_, id, _)| id.to_owned())
    }

    fn pick_paper_block(
        &mut self,
        region: &str,
        cycle: bool,
        cx: &mut Context<Self>,
    ) -> Option<(String, Option<u32>)> {
        let target = {
            let mut links = self
                .page_links()
                .filter(|(_, link, _)| link.region_id.as_deref() == Some(region));
            let first = links.next();
            let chosen = if let Some(id) = &self.selected_link {
                first
                    .into_iter()
                    .chain(links)
                    .skip_while(|(_, link, _)| link.id != *id)
                    .nth(usize::from(cycle))
                    .or(first)
            } else {
                first
            };
            chosen.map(|(_, link, _)| (link.id.clone(), legacy_source_line(link)))
        };
        if target.is_none() {
            self.select_region(region, cx);
        }
        target
    }

    pub(in crate::app) fn selected_code_id(&self) -> Option<&str> {
        self.reading_pair
            .as_ref()?
            .anchors
            .blocks
            .selected_code
            .as_deref()
    }

    pub(in crate::app::reading_pair) fn same_code_endpoint(
        first: &CodeAnchor,
        second: &CodeAnchor,
    ) -> bool {
        CodeKey::from(first) == CodeKey::from(second)
    }

    pub(in crate::app) fn select_code_block(&mut self, id: Option<String>) {
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.blocks.selected_code = id;
            pair.anchors.blocks.selected_source_link = None;
        }
    }

    pub(super) fn select_custom_port(&mut self, selection: Option<CustomPortSelection>) {
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.blocks.select_custom_port(selection);
        }
    }

    pub(in crate::app) fn set_selected_source_code_link(&mut self, id: Option<String>) {
        if let Some(pair) = &mut self.reading_pair {
            pair.anchors.blocks.selected_source_link = id;
        }
    }
}

impl Blocks {
    pub(super) fn clear_source_code_link(&mut self) {
        self.selected_source_link = None;
    }

    pub(super) fn select_custom_port(&mut self, selection: Option<CustomPortSelection>) {
        self.selected_custom_port = selection;
    }
}
