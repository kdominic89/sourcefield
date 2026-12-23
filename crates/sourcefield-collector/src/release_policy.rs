//! Read release declarations as bounded data, without evaluating build logic.

use serde::Deserialize;

/// Limit both transport and parsing work for public, repository-controlled files.
pub(super) const MAX_DOCUMENT_BYTES: usize = 64 * 1024;
/// Bound active release lines and the per-package version selection buffer together.
pub(super) const MAX_LINES: usize = sourcefield_core::MAX_RELEASE_LINES;

const MAX_MAJOR: u32 = sourcefield_core::MAX_RELEASE_MAJOR;
const SPACE: [char; 4] = [' ', '\t', '\r', '\n'];

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Policy<'a> {
    schema_version: u32,
    repository: &'a str,
    #[serde(borrow)]
    lines: Vec<Line<'a>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Line<'a> {
    state: &'a str,
    package_major: Option<u32>,
    source_ref: Option<&'a str>,
}

/// Bind a policy to its public repository and return the active branches, newest major first.
pub(super) fn active_lines(bytes: &[u8], repository: &str) -> Option<Vec<(u32, String)>> {
    if bytes.len() > MAX_DOCUMENT_BYTES || repository.is_empty() {
        return None;
    }

    let policy: Policy<'_> = serde_json::from_slice(bytes).ok()?;
    if policy.schema_version != 1 || !policy.repository.eq_ignore_ascii_case(repository) {
        return None;
    }

    let mut lines = Vec::with_capacity(MAX_LINES);
    for line in policy
        .lines
        .into_iter()
        .filter(|line| line.state == "active")
    {
        let major = line.package_major?;
        let branch = branch_name(line.source_ref?)?;

        // Two observations for one major or branch cannot identify a unique support line.
        if lines.len() == MAX_LINES
            || major > MAX_MAJOR
            || lines.iter().any(|(m, name)| *m == major || name == branch)
        {
            return None;
        }

        lines.push((major, branch.to_owned()));
    }

    lines.sort_unstable_by_key(|(major, _)| std::cmp::Reverse(*major));

    (!lines.is_empty()).then_some(lines)
}

/// Admit a narrow subset of branch names, never tags, revision expressions or URL syntax.
fn branch_name(reference: &str) -> Option<&str> {
    let branch = reference.strip_prefix("refs/heads/")?;
    if branch.len() > 128 || branch.starts_with('-') || branch.contains("..") {
        return None;
    }

    // After prefix removal the Contents API receives a bare ref, not a branch-only selector.
    if branch == "HEAD"
        || branch.starts_with("refs/")
        || (matches!(branch.len(), 40 | 64) && branch.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return None;
    }

    for part in branch.split('/') {
        if part.is_empty()
            || part.starts_with('.')
            || part.ends_with('.')
            || part.ends_with(".lock")
            || !part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return None;
        }
    }

    Some(branch)
}

/// Read one literal framework assignment from flat, scalar-only MSBuild property groups.
/// Reject other project structures because imports and nested conditions can change the result.
pub(super) fn frameworks(bytes: &[u8]) -> Option<Vec<u32>> {
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return None;
    }

    let source = std::str::from_utf8(bytes).ok()?;
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    if source
        .chars()
        .any(|c| (c < ' ' && !SPACE.contains(&c)) || matches!(c, '\u{fffe}' | '\u{ffff}'))
    {
        return None;
    }

    let mut rest = skip_trivia(source)?.strip_prefix("<Project>")?;
    let mut targets = None;
    loop {
        rest = skip_trivia(rest)?;
        if let Some(tail) = rest.strip_prefix("</Project>") {
            if !skip_trivia(tail)?.is_empty() {
                return None;
            }

            return targets;
        }

        rest = property_group(rest, &mut targets)?;
    }
}

/// Consume one flat group, retaining a single assignment across the entire project.
fn property_group<'a>(source: &'a str, targets: &mut Option<Vec<u32>>) -> Option<&'a str> {
    let (group, conditional, mut rest) = opening_tag(source)?;
    if group != "PropertyGroup" {
        return None;
    }

    loop {
        rest = skip_trivia(rest)?;
        if let Some(tail) = rest.strip_prefix("</PropertyGroup>") {
            return Some(tail);
        }

        let (property, guarded, body) = opening_tag(rest)?;
        let (text, close) = body.split_once('<')?;
        if text.contains('&') || text.contains("]]>") {
            return None;
        }

        rest = close
            .strip_prefix('/')?
            .strip_prefix(property)?
            .strip_prefix('>')?;

        // Property names ignore case, so alternate casing cannot hide overrides.
        let plural = property.eq_ignore_ascii_case("TargetFrameworks");
        if plural || property.eq_ignore_ascii_case("TargetFramework") {
            if conditional || guarded || targets.is_some() {
                return None;
            }

            *targets = Some(literal_targets(text, plural)?);
        }
    }
}

/// Only skip complete comments between elements, never splice a target out of partial text.
fn skip_trivia(mut source: &str) -> Option<&str> {
    source = source.trim_start_matches(SPACE);
    while let Some(comment) = source.strip_prefix("<!--") {
        // Two consecutive hyphens are valid only at the end of an XML comment.
        let (_, tail) = comment.split_once("--")?;
        source = tail.strip_prefix('>')?.trim_start_matches(SPACE);
    }

    Some(source)
}

/// Consume an opening tag with at most one label and one condition, leaving the body borrowed.
fn opening_tag(source: &str) -> Option<(&str, bool, &str)> {
    let (header, tail) = source.strip_prefix('<')?.split_once('>')?;
    if header.contains(['<', '&']) {
        return None;
    }

    let split = header.find(SPACE).unwrap_or(header.len());
    let (name, mut attributes) = header.split_at(split);
    if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
        || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return None;
    }

    let mut conditional = false;
    let mut labeled = false;
    while !attributes.is_empty() {
        let trimmed = attributes.trim_start_matches(SPACE);
        if trimmed.is_empty() {
            break;
        }

        if trimmed.len() == attributes.len() {
            return None;
        }

        let (key, value) = trimmed.split_once('=')?;
        match key.trim_end_matches(SPACE) {
            "Condition" if !conditional => conditional = true,
            "Label" if !labeled => labeled = true,
            _ => return None,
        }

        let value = value.trim_start_matches(SPACE);
        let quote = value.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
        attributes = value.strip_prefix(quote)?.split_once(quote)?.1;
    }

    Some((name, conditional, tail))
}

/// Accept only canonical netN.0 monikers, keeping package and runtime majors independent.
fn literal_targets(text: &str, plural: bool) -> Option<Vec<u32>> {
    let mut targets = Vec::with_capacity(sourcefield_core::MAX_RELEASE_FRAMEWORKS);
    for item in text.split(';') {
        let digits = item
            .trim_matches(SPACE)
            .strip_prefix("net")?
            .strip_suffix(".0")?;

        if digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }

        let major = digits.parse().ok()?;
        if major > MAX_MAJOR
            || targets.len() == sourcefield_core::MAX_RELEASE_FRAMEWORKS
            || (!plural && !targets.is_empty())
            || targets.contains(&major)
        {
            return None;
        }

        targets.push(major);
    }

    targets.sort_unstable();

    Some(targets)
}

#[cfg(test)]
mod tests;
