//! 17-Provider Cloud Drive Link & Share-Code Smart Parser + Direct HTTP Prober (100% pure Rust).
mod catalog;
mod parser;
mod probe;
#[cfg(test)]
mod tests;

pub use catalog::{CloudWorkspaceDef, builtin_cloud_workspaces};
pub use parser::{ParsedCloudLink, parse_cloud_share_text};
pub use probe::{
    DirectLinkProbe, filename_from_content_disposition, filename_from_url, probe_direct_link,
    sanitize_filename,
};
