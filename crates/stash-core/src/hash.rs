/// Normalise content for duplicate comparison: unify line endings and trim
/// outer whitespace. Internal whitespace is preserved because it is
/// significant in code and terminal commands.
pub fn normalize_content(content: &str) -> String {
    content
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_string()
}

/// BLAKE3 hash of normalised content. Empty content has no hash.
pub fn content_hash(content: &str) -> Option<Vec<u8>> {
    let normalised = normalize_content(content);
    if normalised.is_empty() {
        return None;
    }
    Some(blake3::hash(normalised.as_bytes()).as_bytes().to_vec())
}
