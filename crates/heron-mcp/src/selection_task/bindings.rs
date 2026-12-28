//! A binding is a pair of textual references. Only the desktop chooses
//! coordinates, columns, IDs and display numbers.
use super::{readable, SelectionPart, SourceRange};
use crate::project::{is_identifier_continue, is_identifier_start};
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SymbolBinding {
    pub paper_line: u32,
    pub symbol: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper_occurrence: Option<u32>,
    pub code_line: u32,
    pub variable: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_occurrence: Option<u32>,
}

impl SelectionPart {
    pub(super) fn check_binding_shape(&self) -> Result<(), String> {
        if self.bindings.len() > 16 {
            return Err("Use at most 16 bindings per part.".into());
        }
        for pair in &self.bindings {
            let (Some(start), Some(end), Some(source)) =
                (self.first_line, self.last_line, &self.source)
            else {
                return Err("Bindings require both paper lines and a source citation.".into());
            };
            let mut name = pair.variable.chars();
            if !(start..=end).contains(&pair.paper_line)
                || !(source.start..=source.end).contains(&pair.code_line)
                || pair.code_line == 0
                || pair.code_occurrence == Some(0)
                || pair.paper_occurrence == Some(0)
                || !readable(&pair.symbol, 96)
                || pair.symbol.trim() != pair.symbol
                || pair.symbol.chars().any(char::is_control)
                || !readable(&pair.variable, 128)
                || !name.next().is_some_and(is_identifier_start)
                || !name.all(is_identifier_continue)
            {
                return Err("Use literal symbols and whole variable names within the cited paper and code lines. Occurrences start at 1.".into());
            }
        }
        Ok(())
    }
}

fn select(
    mut offsets: impl Iterator<Item = usize>,
    occurrence: Option<u32>,
    name: &str,
    field: &str,
) -> Result<usize, String> {
    let index = occurrence
        .unwrap_or(1)
        .checked_sub(1)
        .ok_or("Occurrences start at 1")?;
    let offset = offsets.nth(index as usize).ok_or_else(|| {
        format!("No match for {name} on that line. Copy exact text or omit this binding.")
    })?;
    if occurrence.is_none() && offsets.next().is_some() {
        return Err(format!(
            "Multiple matches for {name}. Specify {field} (1-based)."
        ));
    }
    Ok(offset)
}

impl SymbolBinding {
    /// UTF-8 byte span in the exact trimmed line sent to the peer.
    pub fn paper_span(&self, lines: &[String]) -> Result<Range<usize>, String> {
        let line = lines
            .get(self.paper_line.checked_sub(1).ok_or("Invalid paper line")? as usize)
            .ok_or("Invalid paper line")?;
        let offset = select(
            line.match_indices(&self.symbol).map(|(i, _)| i),
            self.paper_occurrence,
            &self.symbol,
            "paperOccurrence",
        )?;
        Ok(offset..offset + self.symbol.len())
    }

    /// Editor positions count Unicode scalars, not bytes or UTF-16 units.
    pub fn code_span(&self, source: &SourceRange) -> Result<Range<usize>, String> {
        let line = source
            .excerpt
            .split('\n')
            .nth(
                self.code_line
                    .checked_sub(source.start)
                    .ok_or("Invalid code line")? as usize,
            )
            .ok_or("Invalid code line")?;
        let hits = line.match_indices(&self.variable).filter_map(|(i, name)| {
            (!line[..i]
                .chars()
                .next_back()
                .is_some_and(is_identifier_continue)
                && !line[i + name.len()..]
                    .chars()
                    .next()
                    .is_some_and(is_identifier_continue))
            .then_some(i)
        });
        let offset = select(hits, self.code_occurrence, &self.variable, "codeOccurrence")?;
        let column = line[..offset].chars().count();
        Ok(column..column + self.variable.chars().count())
    }
}

#[cfg(test)]
mod tests {
    use super::super::SelectionAnswer;
    use serde_json::json;
    #[test]
    fn numbered_review_ranges_occurrences_and_legacy_replies() {
        let mut reply = json!({"answer":"ok","parts":[{"title":"test","detail":"x","firstLine":1,"lastLine":1,
           "source":{"file":"code/model.py","start":30,"end":30,"revision":"1234567890abcdef","excerpt":"🚀 pp = p + p"}}]});
        assert!(SelectionAnswer::parse(&reply, 1).unwrap().parts[0]
            .bindings
            .is_empty());
        let binding = json!({"paperLine":1,"symbol":"α","codeLine":30,"variable":"p"});
        reply["parts"][0]["bindings"] = json!([binding.clone()]);
        let part = &SelectionAnswer::parse(&reply, 1).unwrap().parts[0];
        let lines = vec!["α α".into()];
        let pair = &part.bindings[0];
        assert!(pair.paper_span(&lines).is_err());
        assert!(pair.code_span(part.source.as_ref().unwrap()).is_err());
        let mut pair = pair.clone();
        pair.paper_occurrence = Some(2);
        pair.code_occurrence = Some(2);
        assert_eq!(pair.paper_span(&lines).unwrap(), 3..5);
        assert_eq!(
            pair.code_span(part.source.as_ref().unwrap()).unwrap(),
            11..12
        );
        for (name, val) in [
            ("paperLine", 2),
            ("codeLine", 31),
            ("codeOccurrence", 0),
            ("left", 10),
        ] {
            let mut bad = reply.clone();
            bad["parts"][0]["bindings"][0][name] = json!(val);
            assert!(SelectionAnswer::parse(&bad, 1).is_err());
        }
        reply["parts"][0]["bindings"] = json!(vec![binding; 17]);
        assert!(SelectionAnswer::parse(&reply, 1).is_err());
    }
}
