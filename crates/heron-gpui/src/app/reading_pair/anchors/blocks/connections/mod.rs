use super::*;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Index {
    key: Option<(u64, u64)>,
    paper: HashMap<PortKey, usize>,
    code: HashMap<PortKey, usize>,
    code_aliases: HashMap<String, PortKey>,
}

impl Index {
    pub(super) fn refresh(&mut self, file: &LinksFile, key: (u64, u64)) {
        if self.key == Some(key) {
            return;
        }
        let regions: HashSet<_> = file
            .regions
            .iter()
            .filter(|region| !region.muted)
            .map(|region| region.id.as_str())
            .collect();
        self.paper.clear();
        self.code.clear();
        self.code_aliases.clear();
        for link in file.links.iter().filter(|link| !link.muted) {
            let Some(region) = link.region_id.as_deref() else {
                continue;
            };
            if !regions.contains(region) {
                continue;
            }
            let paper = ports::link_port_key(file, link, true);
            let code = ports::link_port_key(file, link, false);
            *self.paper.entry(paper.clone()).or_default() += 1;
            *self.code.entry(code.clone()).or_default() += 1;
            self.code_aliases.insert(link.id.clone(), code);
        }
        for block in &file.code_blocks {
            self.code_aliases.insert(
                block.id.clone(),
                PortKey::auto(FrameKey::from_anchor(&block.code)),
            );
        }
        self.key = Some(key);
    }

    #[allow(dead_code)]
    pub(super) fn shared_count(&self, id: &str, paper: bool) -> usize {
        let key = if paper {
            PortKey::auto(FrameKey::Region(id.to_owned()))
        } else {
            self.code_aliases.get(id).cloned().unwrap_or_else(|| {
                PortKey::auto(FrameKey::Code {
                    path: String::new(),
                    start: 0,
                    end: 0,
                    start_column: None,
                    end_column: None,
                    hash: id.to_owned(),
                })
            })
        };
        self.count_key(&key)
    }

    pub(super) fn count_key(&self, key: &PortKey) -> usize {
        let counts = if key.paper() { &self.paper } else { &self.code };
        counts
            .get(key)
            .copied()
            .filter(|count| *count > 1)
            .unwrap_or_default()
    }
}
