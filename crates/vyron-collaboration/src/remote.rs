//! The address Git has of a project, as several people write it.

/// An address of Git as two people may both have it: without who opens it, nor
/// the way it is opened.
pub fn same_remote(a: &str, b: &str) -> bool {
    let bare = |text: &str| {
        let text = text.trim().trim_end_matches('/');
        let text = text.strip_suffix(".git").unwrap_or(text);
        let rest = text.split_once("://").map_or(text, |(_, rest)| rest);
        let (host, path) = match rest.split_once('/') {
            // `git@example.com:nora/shop`.
            Some((host, path)) if !host.contains(':') || text.contains("://") => (host, path),
            _ => rest.split_once(':').unwrap_or((rest, "")),
        };
        let host = host.rsplit('@').next().unwrap_or(host);
        let host = host.split(':').next().unwrap_or(host).to_ascii_lowercase();
        (host, path.trim_start_matches('/').to_ascii_lowercase())
    };
    bare(a) == bare(b)
}
