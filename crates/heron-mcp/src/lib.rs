pub mod channel;
pub mod crypto;
pub mod desktop;
pub mod desktop_worker;
pub mod identity;
pub mod project;
pub mod rpc;
pub mod selection_task;
pub mod server;
pub mod store;

pub use crypto::{channel_id, display_path, is_uuid_format};
pub use desktop::{inspect_pairing, DesktopChannel, DesktopMaterial, DesktopSnapshot};

pub use desktop::DesktopJobProgress;
pub use desktop_worker::{spawn, McpCommand, McpEvent, McpWorker};
pub use project::{area_quote, area_rect, project_path_parts};
pub use selection_task::{
    Intent, SelectionAnswer, SelectionPart, SelectionTask, SourceRange, MAX_PARTS,
};
pub use server::Server;
