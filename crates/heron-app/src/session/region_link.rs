use super::{
    compare_links, compare_regions, insert_sorted, AppError, Link, ProjectSession, ProjectState,
    Region,
};
use heron_domain::links::Source;

fn nest_pdf_box(regions: &[Region], region: &mut Region) -> Result<Vec<usize>, AppError> {
    let Some(area) = &region.theory.area else {
        return Ok(Vec::new());
    };
    if region.source != Source::User
        || region.muted
        || !region.theory.start.text.is_empty()
        || !region.theory.end.text.is_empty()
    {
        return Ok(Vec::new());
    }
    let containers = regions.iter().filter(|other| {
        !other.muted
            && other.theory.path == region.theory.path
            && other
                .theory
                .area
                .as_ref()
                .is_some_and(|outer| outer.strictly_contains(area))
    });
    let parent = if let Some(id) = &region.parent_id {
        Some(
            containers
                .into_iter()
                .find(|other| other.id == *id)
                .ok_or_else(|| AppError::Validation("请在同一页的外框内创建子框。".into()))?,
        )
    } else {
        containers.min_by_key(|other| {
            let outer = other.theory.area.as_ref().unwrap();
            (
                u64::from(outer.right - outer.left) * u64::from(outer.bottom - outer.top),
                &other.id,
            )
        })
    };
    region.parent_id = parent.map(|outer| outer.id.clone());
    let mut avoid = [false; 8];
    if let Some(tone) = parent.and_then(|outer| outer.color) {
        avoid[tone as usize] = true;
    }
    let mut children = Vec::new();
    for (index, other) in regions.iter().enumerate() {
        if other.parent_id == region.parent_id
            && other.source == Source::User
            && other.theory.path == region.theory.path
            && other
                .theory
                .area
                .as_ref()
                .is_some_and(|inner| area.strictly_contains(inner))
        {
            children.push(index);
            if let Some(tone) = other.color {
                avoid[tone as usize] = true;
            }
        }
    }
    if region.color.is_some_and(|tone| avoid[tone as usize]) {
        region.color = Some(avoid.iter().position(|used| !used).map_or_else(
            || (parent.and_then(|outer| outer.color).unwrap_or_default() + 1) % 8,
            |index| index as u8,
        ));
    }
    Ok(children)
}

impl ProjectSession {
    pub(super) fn prepare_paper_region(&self, region: &mut Region) -> Result<Vec<usize>, AppError> {
        self.check_region_kind(region)?;
        region
            .validate()
            .map_err(heron_store::WorkspaceError::Validation)?;
        nest_pdf_box(&self.registry.file.regions, region)
    }

    pub(super) fn apply_paper_region(
        &mut self,
        region: Region,
        children: impl IntoIterator<Item = usize>,
        state: ProjectState,
    ) -> ProjectState {
        let regions = &mut self.registry.file.regions;
        for index in children {
            regions[index].parent_id = Some(region.id.clone());
        }
        insert_sorted(regions, region, compare_regions);
        self.finish_mutation(state)
    }

    pub fn create_region_link(
        &mut self,
        region: Region,
        link: Link,
    ) -> Result<ProjectState, AppError> {
        self.insert_paper_block(region, Some(link))
    }

    pub(super) fn insert_paper_block(
        &mut self,
        mut region: Region,
        link: Option<Link>,
    ) -> Result<ProjectState, AppError> {
        let children = self.prepare_paper_region(&mut region)?;
        let regions = &self.registry.file.regions;
        let ids = children
            .iter()
            .map(|&index| regions[index].id.as_str())
            .collect::<Vec<_>>();
        let revision = self.state.registry_revision;
        let state = match &link {
            Some(link) => self.database.create_region_link_with_children(
                &self.project_key,
                revision,
                &region,
                link,
                &ids,
            )?,
            None => self
                .database
                .create_pdf_block(&self.project_key, revision, &region, &ids)?,
        };
        if let Some(link) = link {
            insert_sorted(&mut self.registry.file.links, link, compare_links);
        }
        Ok(self.apply_paper_region(region, children, state))
    }
}
