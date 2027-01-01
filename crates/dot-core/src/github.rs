//! The GitHub CLI's permission to add SSH keys: dot ssh asks for it briefly, and dot check
//! looks whether it was left in place.

use crate::step::{have, output, works};

/// The GitHub CLI's scopes that can add SSH keys to your account: dot ssh needs them
/// briefly. Left in place, a leaked gh token could add someone else's key.
pub const GH_KEY_SCOPES: &str = "admin:public_key,admin:ssh_signing_key";

/// The GitHub CLI's sign-in: Some(true) if it can add SSH keys, Some(false) if not, None if
/// gh isn't signed in.
pub fn gh_can_add_keys() -> Option<bool> {
    if !have("gh") || !works("gh", &["auth", "status"]) {
        return None;
    }
    let headers = output("gh", &["api", "-i", "user"]).unwrap_or_default();
    let scopes = headers
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("x-oauth-scopes:"))
        .unwrap_or_default()
        .to_owned();
    Some(scopes.contains("admin:public_key") || scopes.contains("admin:ssh_signing_key"))
}
