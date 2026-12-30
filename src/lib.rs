//! Lifecycle contracts and the optional in-process Mihomo backend.

pub mod core;
#[cfg(feature = "mihomo")]
pub mod mihomo;
