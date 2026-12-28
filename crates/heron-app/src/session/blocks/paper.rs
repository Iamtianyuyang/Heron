use heron_store::workspace::CustomPortsState;
use heron_store::WorkspaceError;

use super::{
    compare_links, file_stamp, insert_sorted, stale, Action, AppError, BlockEdit, Link, PageArea,
    ProjectSession, ProjectState, Region, SystemTime,
};
use crate::session::registry_write::RegistryWrite;

enum Mutation {
    Numbered {
        parent: Box<Region>,
        new_parent: bool,
        link: Link,
        add_main: bool,
        pairs: Vec<(Region, Link)>,
    },
    Create {
        region: Box<Region>,
        link: Option<Link>,
        children: Vec<(usize, String)>,
    },
    Connect {
        area: PageArea,
        code_id: Option<String>,
        link: Link,
        binding: Option<heron_domain::links::PortBinding>,
    },
}

#[must_use]
pub struct PaperBlockWrite {
    target: RegistryWrite,
    root: std::path::PathBuf,
    stamps: Vec<(String, (u64, SystemTime))>,
    mutation: Mutation,
}

#[must_use]
pub struct PaperBlockReceipt {
    write: PaperBlockWrite,
    state: ProjectState,
    custom_ports: Option<CustomPortsState>,
}

impl PaperBlockWrite {
    fn check_files(&self) -> Result<(), WorkspaceError> {
        self.target.check_live()?;
        for (path, expected) in &self.stamps {
            let stamp = file_stamp(&self.root, path)
                .map_err(|error| WorkspaceError::Validation(error.to_string()))?;
            if stamp != *expected {
                return Err(WorkspaceError::Validation(stale().to_string()));
            }
        }
        Ok(())
    }

    pub fn run(self) -> Result<PaperBlockReceipt, AppError> {
        let target = &self.target;
        let (state, custom_ports) = match &self.mutation {
            Mutation::Numbered {
                parent,
                new_parent,
                link,
                add_main,
                pairs,
            } => {
                let state = target.database.create_reviewed_links(
                    &target.key,
                    target.revision,
                    parent,
                    *new_parent,
                    add_main.then_some(link),
                    pairs,
                    || self.check_files(),
                )?;
                (state, None)
            }
            Mutation::Create {
                region,
                link,
                children,
            } => {
                let ids: Vec<_> = children.iter().map(|(_, id)| id.as_str()).collect();
                let state = target.database.create_checked_paper_region(
                    &target.key,
                    target.revision,
                    region,
                    link.as_ref(),
                    &ids,
                    || self.check_files(),
                )?;
                (state, None)
            }
            Mutation::Connect {
                area,
                code_id,
                link,
                binding,
            } => {
                let paper_port = binding
                    .as_ref()
                    .and_then(|binding| binding.paper_port.as_deref());
                let code_port = binding
                    .as_ref()
                    .and_then(|binding| binding.code_port.as_deref());
                let (state, custom) = target.database.connect_checked_blocks_with_ports(
                    &target.key,
                    target.revision,
                    area,
                    code_id.as_deref(),
                    link,
                    paper_port,
                    code_port,
                    || self.check_files(),
                )?;
                (state, Some(custom))
            }
        };
        Ok(PaperBlockReceipt {
            write: self,
            state,
            custom_ports,
        })
    }
}

impl ProjectSession {
    pub fn prepare_pdf_block_write(&self, edit: BlockEdit) -> Result<PaperBlockWrite, AppError> {
        self.accept_generation(edit.generation)?;
        if edit.revision != self.state.registry_revision {
            return Err(stale());
        }
        let stamps = edit.verified.ok_or_else(stale)?;
        let mutation = match edit.action {
            action if !edit.parameters.is_empty() => {
                let (parent, new_parent, link, add_main) = match action {
                    Action::Paper(mut parent, Some(quick)) => {
                        if !self.prepare_paper_region(&mut parent)?.is_empty() {
                            return Err(stale());
                        }
                        (parent, true, quick.link, true)
                    }
                    Action::Connect {
                        link,
                        code_id: None,
                        binding: None,
                        ..
                    } => {
                        let file = &self.registry.file;
                        let parent = file
                            .regions
                            .iter()
                            .find(|r| Some(&r.id) == link.region_id.as_ref() && !r.muted)
                            .ok_or_else(stale)?;
                        let existing = file.links.iter().find(|l| {
                            l.region_id == link.region_id
                                && l.role == link.role
                                && super::same_code_block(&l.code, &link.code)
                        });
                        if existing.is_some_and(|l| l.muted) {
                            return Err(stale());
                        }
                        (parent.clone(), false, link, existing.is_none())
                    }
                    _ => return Err(stale()),
                };
                Mutation::Numbered {
                    parent: Box::new(parent),
                    new_parent,
                    link,
                    add_main,
                    pairs: edit.parameters,
                }
            }
            Action::Paper(mut region, quick) => {
                let children = self
                    .prepare_paper_region(&mut region)?
                    .into_iter()
                    .map(|index| (index, self.registry.file.regions[index].id.clone()))
                    .collect();
                Mutation::Create {
                    region: Box::new(region),
                    link: quick.map(|item| item.link),
                    children,
                }
            }
            Action::Connect {
                area,
                code_id,
                link,
                binding,
                ..
            } => Mutation::Connect {
                area,
                code_id,
                link,
                binding,
            },
            _ => return Err(stale()),
        };
        let (paper, link) = match &mutation {
            Mutation::Create { region, link, .. } => (&region.theory.path, link.as_ref()),
            Mutation::Numbered { link, .. } | Mutation::Connect { link, .. } => {
                (&link.theory.path, Some(link))
            }
        };
        let paths = std::iter::once(paper).chain(link.map(|item| &item.code.path));
        if !paths.eq(stamps.iter().map(|(path, _)| path)) {
            return Err(stale());
        }
        Ok(PaperBlockWrite {
            target: RegistryWrite::new(self)?,
            root: edit.root,
            stamps,
            mutation,
        })
    }

    pub fn finish_pdf_block_write(
        &mut self,
        receipt: PaperBlockReceipt,
    ) -> Result<ProjectState, AppError> {
        let PaperBlockReceipt {
            write,
            state,
            custom_ports,
        } = receipt;
        write.target.check_receipt(self)?;
        match write.mutation {
            Mutation::Numbered {
                parent,
                new_parent,
                link,
                add_main,
                pairs,
            } => {
                use crate::session::compare_regions;
                let file = &mut self.registry.file;
                if new_parent {
                    insert_sorted(&mut file.regions, *parent, compare_regions);
                }
                if add_main {
                    insert_sorted(&mut file.links, link, compare_links);
                }
                for (region, link) in pairs {
                    insert_sorted(&mut file.regions, region, compare_regions);
                    insert_sorted(&mut file.links, link, compare_links);
                }
                Ok(self.finish_mutation(state))
            }
            Mutation::Connect { link, .. } => {
                insert_sorted(&mut self.registry.file.links, link, compare_links);
                if let Some(custom) = custom_ports {
                    self.registry.file.frame_ports = custom.frame_ports;
                    self.registry.file.port_bindings = custom.port_bindings;
                }
                Ok(self.finish_mutation(state))
            }
            Mutation::Create {
                region,
                children,
                link,
            } => {
                if let Some(link) = link {
                    insert_sorted(&mut self.registry.file.links, link, compare_links);
                }
                let children = children.into_iter().map(|(index, _)| index);
                Ok(self.apply_paper_region(*region, children, state))
            }
        }
    }
}
