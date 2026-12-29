//! Resolve one immutable repository revision before enumerating or reading opam files.

use super::{Failure, Provider, Selection, Transport, digest, string, text};
use sourcefield_core::package_policies::{Candidate, select};

const REPO: &str = "ocaml/opam-repository";

pub(super) async fn fetch(
    ctx: &Transport,
    name: &str,
    selector: &str,
) -> Result<Selection, Failure> {
    let identity = ctx.authenticated_identity(REPO).await?;
    let root = format!("https://api.github.com/repos/{REPO}");
    let head = ctx.json(&format!("{root}/commits/master")).await?;
    let revision = string(&head, "sha")?;
    digest(revision, 40)?;
    let dir = format!("packages/{name}");
    let list = ctx
        .json(&format!("{root}/contents/{dir}?ref={revision}"))
        .await?;
    let dirs = list.as_array().ok_or(Failure::Invalid)?;
    // The GitHub Contents endpoint truncates large directories at 1,000 entries.
    if dirs.len() >= 1000 {
        return Err(Failure::Invalid);
    }
    let mut versions = Vec::new();
    let prefix = format!("{name}.");
    for item in dirs {
        let entry = string(item, "name")?;
        if item["type"] != "dir" || item["path"] != format!("{dir}/{entry}") {
            return Err(Failure::Invalid);
        }
        let version = entry.strip_prefix(&prefix).ok_or(Failure::Invalid)?;
        versions.push(Candidate::new(version, false));
    }
    let version = select(Provider::Opam, name, selector, versions)?;
    if let Some(expected) = identity {
        ctx.confirm_repository(REPO, expected).await?;
    }

    let url =
        format!("https://raw.githubusercontent.com/{REPO}/{revision}/{dir}/{name}.{version}/opam");
    let body = ctx.get(&url).await?;
    let mut result = Selection::new(version);
    result.facts.digest = metadata(text(&body)?, name, version)?;
    result.facts.revision = Some(revision.into());
    Ok(result)
}

// Ignore comments and quoted prose. Only the main url stanza describes the source archive.
fn metadata(input: &str, name: &str, version: &str) -> Result<Option<String>, Failure> {
    let mut rest = input;
    let mut format = false;
    let mut url = false;
    let mut stack = Vec::new();
    let mut checksum = None;
    let mut algorithms = std::collections::BTreeSet::new();
    while let Some(token) = next(&mut rest)? {
        let depth = stack.len();
        match token {
            "opam-version" | "name" | "version" if depth == 0 => {
                if next(&mut rest)? != Some(":") {
                    return Err(Failure::Invalid);
                }
                let value = quoted(&mut rest)?;
                match token {
                    "opam-version" if !format && matches!(value, "2.0" | "2.1" | "2.2" | "1.2") => {
                        format = true
                    }
                    "name" if value == name => (),
                    "version" if value == version => (),
                    _ => return Err(Failure::Invalid),
                }
            }
            "url" if depth == 0 => {
                if next(&mut rest)? != Some("{") {
                    return Err(Failure::Invalid);
                }
                url = true;
                stack.push("}");
            }
            "{" => stack.push("}"),
            "[" => stack.push("]"),
            "(" => stack.push(")"),
            "}" | "]" | ")" => {
                if stack.pop() != Some(token) {
                    return Err(Failure::Invalid);
                }
                if stack.is_empty() {
                    url = false;
                }
            }
            "checksum" if url && depth == 1 => {
                if next(&mut rest)? != Some(":") || checksum.is_some() {
                    return Err(Failure::Invalid);
                }
                let list = rest.trim_start().starts_with('[');
                if list {
                    next(&mut rest)?;
                }
                loop {
                    let value = quoted(&mut rest)?;
                    let (algo, hash) = value.split_once('=').ok_or(Failure::Invalid)?;
                    if !algorithms.insert(algo) {
                        return Err(Failure::Invalid);
                    }
                    let size = match algo {
                        "sha512" => 128,
                        "sha256" => 64,
                        "md5" => 32,
                        _ => return Err(Failure::Invalid),
                    };
                    digest(hash, size)?;
                    if checksum
                        .as_ref()
                        .is_none_or(|old: &String| old.len() < value.len())
                    {
                        checksum = Some(format!("{algo}:{hash}"));
                    }
                    if !list {
                        break;
                    }
                    if rest.trim_start().starts_with(']') {
                        next(&mut rest)?;
                        break;
                    }
                }
            }
            _ => (),
        }
        if stack.len() > 128 {
            return Err(Failure::Invalid);
        }
    }
    if !format || !stack.is_empty() {
        return Err(Failure::Invalid);
    }
    Ok(checksum)
}

fn quoted<'a>(input: &mut &'a str) -> Result<&'a str, Failure> {
    next(input)?
        .and_then(|v| v.strip_prefix('"')?.strip_suffix('"'))
        .ok_or(Failure::Invalid)
}

fn next<'a>(input: &mut &'a str) -> Result<Option<&'a str>, Failure> {
    loop {
        *input = input.trim_start();
        if input.starts_with('#') {
            *input = input.split_once('\n').map_or("", |(_, rest)| rest);
        } else if let Some(comment) = input.strip_prefix("(*") {
            *input = comment.split_once("*)").ok_or(Failure::Invalid)?.1;
        } else {
            break;
        }
    }
    let Some(first) = input.chars().next() else {
        return Ok(None);
    };
    let end = if first == '"' {
        let quote = if input.starts_with("\"\"\"") {
            "\"\"\""
        } else {
            "\""
        };
        let mut start = quote.len();
        loop {
            let at = input[start..].find(quote).ok_or(Failure::Invalid)? + start;
            if input[..at]
                .bytes()
                .rev()
                .take_while(|&b| b == b'\\')
                .count()
                % 2
                == 0
            {
                break at + quote.len();
            }
            start = at + 1;
        }
    } else {
        let separator = |c: char| c.is_whitespace() || "{}[]():\"#".contains(c);
        if separator(first) {
            first.len_utf8()
        } else {
            input.find(separator).unwrap_or(input.len())
        }
    };
    let (token, rest) = input.split_at(end);
    *input = rest;
    Ok(Some(token))
}
