use crate::json::Json;

pub const VERSION: &str = env!("RUTOVA_VERSION");
pub const COMMIT: &str = env!("RUTOVA_COMMIT");
pub const CHANNEL: &str = "Release";
pub const AUTHOR: &str = env!("RUTOVA_AUTHOR");
pub const COPYRIGHT: &str = env!("RUTOVA_COPYRIGHT");
pub const REPOSITORY: &str = env!("RUTOVA_REPOSITORY");
pub const SUPPORT: &str = env!("RUTOVA_SUPPORT");
pub const UPDATE_URL: &str = env!("RUTOVA_UPDATE_URL");

/// Reject credentials, local targets, shell syntax and non-HTTPS protocols.
pub fn safe_link(value: &str) -> bool {
    if !value.starts_with("https://") || value.len() > 2048 {
        return false;
    }
    if value
        .chars()
        .any(|c| c.is_control() || matches!(c, '\\' | '"' | '<' | '>' | ' ' | '\'' | '&' | '|' | ';' | '$'))
    {
        return false;
    }
    let host = &value[8..];
    let host = host.split(['/', '?', '#']).next().unwrap_or("");
    let host_trimmed = host.trim_end_matches('.');
    if host.is_empty()
        || host_trimmed.is_empty()
        || host.contains('@')
        || host.contains(':')
        || !host_trimmed.contains('.')
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return false;
    }
    let lower = host_trimmed.to_ascii_lowercase();
    !(lower == "localhost"
        || lower.ends_with(".localhost")
        || lower.starts_with("127.")
        || lower == "0.0.0.0"
        || lower.starts_with("10.")
        || lower.starts_with("169.254.")
        || is_rfc1918_172(&lower)
        || lower.starts_with("192.168."))
}

fn is_rfc1918_172(host: &str) -> bool {
    let Some(rest) = host.strip_prefix("172.") else {
        return false;
    };
    let Some(octet) = rest.split('.').next().and_then(|p| p.parse::<u8>().ok()) else {
        return false;
    };
    (16..=31).contains(&octet) && rest.split('.').count() == 3
}

pub fn metadata() -> Json {
    let mut value = Json::object();
    value
        .set("version", VERSION)
        .set("commit", COMMIT)
        .set("channel", CHANNEL)
        .set("author", AUTHOR)
        .set("copyright", COPYRIGHT)
        .set("repository", REPOSITORY)
        .set("support_url", SUPPORT);
    value
}

pub fn version() -> &'static str {
    VERSION
}

pub fn short_version() -> String {
    crate::updates::short_version(VERSION)
}

pub fn commit() -> &'static str {
    COMMIT
}
