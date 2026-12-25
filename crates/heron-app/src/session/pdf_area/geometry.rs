use super::{AppError, PageArea, PdfAreaEdit, ProjectSession, Region};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Debug)]
pub(super) struct Member {
    pub index: usize,
    pub id: String,
    pub area: PageArea,
}

fn stale() -> AppError {
    AppError::Validation("原文或父子框已变化，请在同一页重新选择。".into())
}

impl ProjectSession {
    pub fn begin_pdf_area_edit(
        &self,
        region_id: &str,
        original: &PageArea,
    ) -> Result<PdfAreaEdit, AppError> {
        let regions = &self.registry.file.regions;
        let index = regions
            .iter()
            .position(|region| region.id == region_id)
            .ok_or_else(stale)?;
        let root = &regions[index];
        if self.lock.is_none() || root.muted || root.theory.area.as_ref() != Some(original) {
            return Err(stale());
        }
        let same_document = |region: &&Region| region.theory.path == root.theory.path;
        let parent = root
            .parent_id
            .as_ref()
            .map(|id| {
                regions
                    .iter()
                    .find(|other| other.id == *id)
                    .filter(same_document)
                    .and_then(|other| other.theory.area.as_ref())
                    .filter(|area| area.strictly_contains(original))
                    .cloned()
                    .ok_or_else(stale)
            })
            .transpose()?;
        let mut children: HashMap<&str, Vec<usize>> = HashMap::new();
        for (index, region) in regions.iter().enumerate() {
            if let Some(id) = &region.parent_id {
                children.entry(id).or_default().push(index);
            }
        }
        let direct_count = children.get(region_id).map_or(0, Vec::len);
        let mut family = vec![Member {
            index,
            id: root.id.clone(),
            area: original.clone(),
        }];
        let mut cursor = 0;
        while cursor < family.len() {
            if let Some(indices) = children.remove(family[cursor].id.as_str()) {
                for index in indices {
                    let child = &regions[index];
                    let area = child
                        .theory
                        .area
                        .as_ref()
                        .filter(|area| {
                            child.theory.path == root.theory.path
                                && family[cursor].area.strictly_contains(area)
                        })
                        .ok_or_else(stale)?;
                    family.push(Member {
                        index,
                        id: child.id.clone(),
                        area: area.clone(),
                    });
                }
            }
            cursor += 1;
        }
        Ok(PdfAreaEdit {
            generation: self.generation,
            revision: self.state.registry_revision,
            root: self.root.clone(),
            path: root.theory.path.clone(),
            stamp: None,
            parent,
            direct_count,
            family,
        })
    }
}

impl PdfAreaEdit {
    pub fn parent_area(&self) -> Option<&PageArea> {
        self.parent.as_ref()
    }

    pub fn children(&self) -> impl Iterator<Item = &PageArea> {
        self.family
            .iter()
            .skip(1)
            .take(self.direct_count)
            .map(|child| &child.area)
    }

    pub fn preview(&self, next: &PageArea) -> Result<BTreeMap<String, PageArea>, AppError> {
        let root = &self.family[0];
        let original = &root.area;
        if next.page != original.page
            || next.digest != original.digest
            || next.left >= next.right
            || next.top >= next.bottom
            || next.right > 1_000_000
            || next.bottom > 1_000_000
            || self
                .parent_area()
                .is_some_and(|parent| !parent.strictly_contains(next))
        {
            return Err(AppError::Validation("请将框留在原页和外框内。".into()));
        }
        let mut result = BTreeMap::from([(root.id.clone(), next.clone())]);
        if next.right - next.left == original.right - original.left
            && next.bottom - next.top == original.bottom - original.top
        {
            for member in &self.family[1..] {
                let area = &member.area;
                result.insert(
                    member.id.clone(),
                    PageArea {
                        left: area.left - original.left + next.left,
                        right: area.right - original.left + next.left,
                        top: area.top - original.top + next.top,
                        bottom: area.bottom - original.top + next.top,
                        ..area.clone()
                    },
                );
            }
        } else if self.children().any(|child| !next.strictly_contains(child)) {
            return Err(AppError::Validation("外框需要包含所有子框。".into()));
        }
        Ok(result)
    }
}
