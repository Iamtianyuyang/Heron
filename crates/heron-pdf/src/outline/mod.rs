mod destinations;
#[cfg(test)]
mod tests;
mod title;

use std::collections::HashSet;
use std::panic::{catch_unwind, AssertUnwindSafe};

use hayro::hayro_syntax::object::{Dict, String as PdfString};

use crate::{PdfDocument, PdfError};

const MAX_DEPTH: usize = 32;
const MAX_NODES: usize = 2048;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PdfOutline {
    pub entries: Vec<PdfBookmark>,
    pub truncated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PdfBookmark {
    pub title: String,
    pub depth: usize,
    pub page_index: Option<usize>,
}

impl PdfDocument {
    pub fn outline(&self) -> Result<PdfOutline, PdfError> {
        catch_unwind(AssertUnwindSafe(|| self.read_outline()))
            .map_err(|_| PdfError::Processing("reading the document outline"))
    }

    fn read_outline(&self) -> PdfOutline {
        let mut outline = PdfOutline::default();
        let xref = self.inner.xref();
        let Some(catalog) = xref.get::<Dict<'_>>(xref.root_id()) else {
            return outline;
        };
        let Some(first) = catalog
            .get::<Dict<'_>>(b"Outlines")
            .and_then(|root| root.get::<Dict<'_>>(b"First"))
        else {
            return outline;
        };
        let mut pending = vec![(first, 0, 0)];
        let mut seen = HashSet::new();
        let mut targets = Vec::new();
        while let Some((item, level, depth)) = pending.pop() {
            if seen.len() == MAX_NODES {
                outline.truncated = true;
                break;
            }
            if !seen.insert(item.data().as_ptr()) {
                outline.truncated = true;
                continue;
            }
            if let Some(next) = item.get::<Dict<'_>>(b"Next") {
                pending.push((next, level, depth));
            }
            let target = destinations::Target::local(&item, &mut outline.truncated);
            if item.contains_key(b"First") && level + 1 >= MAX_DEPTH {
                outline.truncated = true;
            } else if let Some(child) = item.get::<Dict<'_>>(b"First") {
                pending.push((child, level + 1, depth + usize::from(target.is_some())));
            }
            if let Some(destination) = target {
                let title = item.get::<PdfString<'_>>(b"Title");
                outline.entries.push(PdfBookmark {
                    title: title::decode(
                        title.as_deref().unwrap_or_default(),
                        &mut outline.truncated,
                    ),
                    depth,
                    page_index: None,
                });
                targets.push(destination);
            }
        }
        destinations::resolve(&self.inner, &catalog, &targets, &mut outline);
        outline
    }
}
