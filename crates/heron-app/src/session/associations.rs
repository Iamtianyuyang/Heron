use super::{AppError, Database, Link, ProjectSession, Region};
use heron_domain::links::{LinksFile, Role};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Version {
    pub generation: u64,
    pub revision: u64,
}

impl Version {
    pub fn current(session: &ProjectSession) -> Self {
        Self {
            generation: session.generation(),
            revision: session.state().registry_revision,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    version: Version,
    link: usize,
    region: usize,
    id: Arc<str>,
    region_id: Arc<str>,
}

impl Hit {
    /// Bind a paper index row to the same identities and revision as a search result.
    pub fn at(session: &ProjectSession, region: usize, link: usize) -> Option<Self> {
        let file = &session.registry().file;
        let hit = Self {
            version: Version::current(session),
            link,
            region,
            id: file.links.get(link)?.id.as_str().into(),
            region_id: file.regions.get(region)?.id.as_str().into(),
        };
        hit.resolve(session)?;
        Some(hit)
    }

    /// Indices accelerate visible-row lookup. Only the original identities may be activated.
    pub fn resolve<'a>(&self, session: &'a ProjectSession) -> Option<(&'a Link, &'a Region)> {
        if self.version != Version::current(session) {
            return None;
        }
        let file = &session.registry().file;
        let link = file.links.get(self.link)?;
        let region = file.regions.get(self.region)?;
        (!link.muted
            && !region.muted
            && link.id == self.id.as_ref()
            && region.id == self.region_id.as_ref()
            && link.region_id.as_ref() == Some(&region.id)
            && link.theory.path == region.theory.path)
            .then_some((link, region))
    }
}

struct Entry {
    hit: Hit,
    paper: Arc<str>,
    source: String,
    start: u32,
    end: u32,
}

type PassageText = dyn Fn(&Region) -> Option<String> + Send + Sync;

fn entries(
    file: &LinksFile,
    version: Version,
    label: fn(Role) -> &'static str,
    passage: &PassageText,
) -> Vec<Entry> {
    let regions: HashMap<_, _> = file
        .regions
        .iter()
        .enumerate()
        .filter(|(_, region)| !region.muted)
        .map(|(index, region)| {
            let mut text = format!(
                "{} {} {} {} {}",
                region.theory.path,
                region.label,
                region.summary,
                region.theory.start.text,
                region.theory.end.text
            );
            if let Some(excerpt) = passage(region) {
                text.push(' ');
                text.extend(excerpt.chars().take(512));
            }
            (
                region.id.as_str(),
                (index, Arc::<str>::from(text.to_lowercase())),
            )
        })
        .collect();
    file.links
        .iter()
        .enumerate()
        .filter_map(|(index, link)| {
            let id = link.region_id.as_deref()?;
            let (region, paper) = regions.get(id)?;
            if link.muted || file.regions[*region].theory.path != link.theory.path {
                return None;
            }
            let code = &link.code;
            let symbol = code
                .symbol
                .as_deref()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(&code.snippet);
            let source = format!(
                "{} {} {} {}",
                code.path,
                symbol,
                link.note,
                label(link.role)
            );
            Some(Entry {
                hit: Hit {
                    version,
                    link: index,
                    region: *region,
                    id: link.id.as_str().into(),
                    region_id: id.into(),
                },
                paper: paper.clone(),
                source: source.to_lowercase(),
                start: code.start,
                end: code.end,
            })
        })
        .collect()
}

/// A palette shares one immutable registry projection across successive queries.
/// The worker retains neither an editor nor a project lock.
pub struct Index {
    database: Database,
    project: String,
    version: Version,
    role_label: fn(Role) -> &'static str,
    rows: OnceLock<Result<Vec<Entry>, String>>,
    passage: Box<PassageText>,
}

impl Index {
    pub fn new(session: &ProjectSession, role_label: fn(Role) -> &'static str) -> Self {
        Self::with_passages(session, role_label, |_| None)
    }

    /// Optionally search text already available for PDF frames. Resolve each
    /// region once on the index worker, irrespective of its number of links.
    pub fn with_passages(
        session: &ProjectSession,
        role_label: fn(Role) -> &'static str,
        passage: impl Fn(&Region) -> Option<String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            passage: Box::new(passage),
            database: session.database.clone(),
            project: session.project_key().to_owned(),
            version: Version::current(session),
            role_label,
            rows: OnceLock::new(),
        }
    }

    pub fn version(&self) -> Version {
        self.version
    }

    fn load(&self) -> Result<Vec<Entry>, AppError> {
        let registry = self.database.load_registry(&self.project)?;
        let latest = self.database.project_state(&self.project)?;
        if registry.state.registry_revision != self.version.revision
            || latest.is_none_or(|state| state.registry_revision != self.version.revision)
        {
            return Err(AppError::Validation("关联已变化，请刷新项目后重试".into()));
        }
        Ok(entries(
            &registry.file,
            self.version,
            self.role_label,
            &*self.passage,
        ))
    }

    /// Run on a background executor. An empty query lists every eligible link.
    pub fn search(&self, query: &str) -> Result<Vec<Hit>, String> {
        self.search_at(query, None)
    }

    /// A research copy can locate one saved link on different rows. Apply the
    /// verified location to this query only, without modifying the shared index.
    pub fn search_at(
        &self,
        query: &str,
        located: Option<(&str, (u32, u32))>,
    ) -> Result<Vec<Hit>, String> {
        if query.chars().take(201).count() > 200 {
            return Err("搜索词过长".into());
        }
        let rows = self
            .rows
            .get_or_init(|| self.load().map_err(|error| error.to_string()))
            .as_ref()
            .map_err(Clone::clone)?;
        let query = query.to_lowercase().replace('\\', "/");
        let terms: Vec<_> = query
            .split_whitespace()
            .map(|term| {
                let number = term.strip_prefix('l').unwrap_or(term).parse::<u32>().ok();
                (term, number)
            })
            .collect();
        Ok(rows
            .iter()
            .filter(|row| {
                let (start, end) = match located {
                    Some((id, lines)) if row.hit.id.as_ref() == id => lines,
                    _ => (row.start, row.end),
                };
                terms.iter().all(|&(term, number)| {
                    let in_range = number.is_some_and(|line| (start..=end).contains(&line));
                    if term.starts_with('l') && number.is_some() {
                        return in_range;
                    }
                    in_range || row.paper.contains(term) || row.source.contains(term)
                })
            })
            .map(|row| row.hit.clone())
            .collect())
    }
}
