use super::*;

impl ProjectSession {
    /// Reuse the normal review plan and its file/version guards. Child pairs
    /// must target identifiers in this exact citation, never another source.
    pub fn plan_reviewed_links(
        &self,
        region: Option<Region>,
        main: Link,
        hash: &str,
        parameters: Vec<(Region, Link)>,
    ) -> Result<BlockEdit, AppError> {
        let mut edit = match region {
            Some(parent) => self.plan_region_link(parent, main, hash)?,
            None => self.source_link_edit(main, hash, !parameters.is_empty())?,
        };
        if parameters.is_empty() {
            return Ok(edit);
        }
        let main = match &edit.action {
            Action::Paper(_, Some(quick)) => &quick.link,
            Action::Connect { link, .. } => link,
            _ => return Err(stale()),
        };
        for (i, (child, pair)) in parameters.iter().enumerate() {
            let code = &pair.code;
            if child.parent_id != main.region_id
                || child.theory.path != main.theory.path
                || child.theory.area.is_none()
                || child.muted
                || pair.muted
                || child.source != Source::User
                || pair.source != Source::User
                || child.review != Review::Confirmed
                || pair.review != Review::Confirmed
                || pair.role != Role::Implements
                || pair.region_id.as_ref() != Some(&child.id)
                || code.symbol.is_none()
                || code.path != main.code.path
                || code.start < main.code.start
                || code.end > main.code.end
            {
                return Err(stale());
            }
            self.check_region_kind(child)?;
            child.validate().map_err(AppError::Validation)?;
            pair.validate().map_err(AppError::Validation)?;
            if self
                .registry
                .file
                .regions
                .iter()
                .any(|r| r.theory.path == child.theory.path && r.theory.area == child.theory.area)
                || parameters[..i].iter().any(|(other, link)| {
                    other.theory.area == child.theory.area || same_code_block(&link.code, code)
                })
            {
                return Err(AppError::Validation(
                    "符号已有绑定或位置重复。请核对建议或仅保存主连线。".into(),
                ));
            }
        }
        edit.parameters = parameters;
        Ok(edit)
    }
}
