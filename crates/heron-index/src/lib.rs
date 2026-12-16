pub mod c_family;
pub mod implementation;
pub mod slug;
pub mod symbols;
mod walk;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexDiagnostic {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct IndexResult<T> {
    pub symbols: Vec<T>,
    pub diagnostics: Vec<IndexDiagnostic>,
}

pub use c_family::{index_c_family, CSymbol};
pub use slug::{heading_slugs, slugify};
pub use symbols::{index_plugin, LinkStatus, Symbol, TheoryLink, ValidationLink};
pub use walk::{plugin_signature, PluginSignature};
