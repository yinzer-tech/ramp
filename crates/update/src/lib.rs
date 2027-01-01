//! Updates: finding a newer release on GitHub, fetching it, and putting it on the
//! card so that losing power at any moment leaves a version that starts.

mod card;
mod names;
mod web;

pub use card::{confirm, install, needed, version};
pub use web::{Web, fetch};

/// A released version of Yinz.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    /// Its tag, such as 0.1.0-6.
    pub version: String,
    /// What the release says about itself.
    pub notes: String,
    pub size: u64,
    pub(crate) url: String,
    /// In hexadecimal, from GitHub.
    pub(crate) sha256: String,
}

/// 0.1.0-6 as numbers to compare. One without the last number is the finished
/// version, so it comes after those.
pub(crate) fn order(version: &str) -> Option<[u32; 4]> {
    let version = version.strip_prefix('v').unwrap_or(version);
    let (main, build) = match version.split_once('-') {
        Some((main, build)) => (main, build.parse().ok()?),
        None => (version, u32::MAX),
    };
    let mut parts = main.split('.').map(|n| n.parse().ok());
    let order = [parts.next()??, parts.next()??, parts.next()??, build];
    parts.next().is_none().then_some(order)
}

#[cfg(test)]
mod tests;
