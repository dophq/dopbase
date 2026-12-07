mod args;
mod handler;

pub use args::ClientCommand;
pub(crate) use args::{CLIENT_REMOVED, CONNECT_HELP, CONNECT_REMOVED, STATUS_HELP, STATUS_REMOVED};
pub(super) use handler::{connect, ensure_server_is_connected, show_status};
pub use handler::{insecure_transport_warning, server_switch_confirmed, status_document};
