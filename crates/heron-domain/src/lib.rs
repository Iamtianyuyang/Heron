pub mod discovery;
pub mod manifest;
pub mod parameters;
pub mod paths;
pub mod protocol;

pub use discovery::{discover_modules, DiscoveredModule, DiscoveryReport, ModuleLoadError};
pub use manifest::{
    CheckOp, CheckSpec, ModuleManifest, OutputSpec, Runner, Science, ValidationIssue,
    ValidationSpec, DEFAULT_TIMEOUT_SECONDS, SUPPORTED_SCHEMA_VERSION,
};
pub use parameters::{BooleanSpec, EnumSpec, FileSpec, NumericSpec, ParameterSpec, StringSpec};
pub use paths::is_safe_relative;
pub use protocol::{
    validate_event_sequence, ArtifactRef, EventLine, EventType, ResultManifest, RunConfig,
    PROTOCOL_SCHEMA_VERSION,
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
