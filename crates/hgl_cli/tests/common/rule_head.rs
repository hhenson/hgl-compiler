//! Canonical heading syntax shared by the Markdown index and raw source check.

/// Splits a rule ID into its family and number, e.g. `LEX-8` into `("LEX", 8)`.
pub fn rule_parts(text: &str) -> Option<(&str, u32)> {
    let (family, number) = text.split_once('-')?;
    if family.is_empty()
        || !family.bytes().all(|b| b.is_ascii_uppercase())
        || !number.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some((family, number.parse().ok()?))
}

/// Return the exact spelling, including any leading zeros, for duplicate checks.
pub fn canonical(line: &str) -> Option<&str> {
    let (id, body) = line.strip_prefix("- **")?.split_once(".** ")?;
    rule_parts(id)?;
    body.starts_with(|c: char| !c.is_whitespace()).then_some(id)
}
