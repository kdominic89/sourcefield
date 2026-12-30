//! Go proxy paths and module directives. No module archive or package code is required.

use std::collections::{BTreeMap, btree_map::Entry};

use super::{Failure, Provider, Selection, Transport, text};
use sourcefield_core::package_policies::{
    go_compatibility_probe, go_pseudo_version, select_go, valid_selector,
};

/// Decode only the version. Duplicate or non-string version fields are ambiguous.
#[derive(serde::Deserialize)]
struct Info {
    #[serde(rename = "Version")]
    version: String,
}

async fn info(ctx: &Transport, url: &str) -> Result<String, Failure> {
    let record: Info =
        serde_json::from_slice(&ctx.get(url).await?).map_err(|_| Failure::Invalid)?;

    Ok(record.version)
}

/// Only a validated version may become a proxy path. The endpoint can
/// already return a new tag if it appeared after the empty list response.
async fn latest(ctx: &Transport, url: &str, name: &str) -> Result<Option<String>, Failure> {
    match info(ctx, &format!("{url}/@latest")).await {
        Ok(head)
            if head.starts_with('v') && valid_selector(Provider::GoModules, name, &head, None) =>
        {
            Ok(Some(head))
        }
        Err(Failure::Missing) => Ok(None),
        // A removed auxiliary endpoint does not withdraw the selected pin.
        Ok(_) | Err(Failure::Withdrawn) => Err(Failure::Invalid),
        Err(error) => Err(error),
    }
}

/// Resolve the retraction authority before considering an exact or floating selector.
pub(super) async fn fetch(
    ctx: &Transport,
    name: &str,
    selector: &str,
    retractions: &mut Vec<(String, String)>,
) -> Result<Selection, Failure> {
    let url = format!("https://proxy.golang.org/{}", escaped(name));
    let listing = ctx.get(&format!("{url}/@v/list")).await?;
    let mut versions = Vec::new();
    let mut compatible = 0;

    for line in text(&listing)?.lines() {
        // The proxy may append a timestamp. Revisions never compete as tags.
        let Some(version) = line.split_ascii_whitespace().next() else {
            continue;
        };

        if version.len() > 128 || versions.len() >= 65536 {
            return Err(Failure::Invalid);
        }

        if go_pseudo_version(version) {
            continue;
        }

        // Keep compatible tags in a prefix so either pass can restrict its view
        // without cloning the list or discarding explicitly pinned legacy tags.
        let end = versions.len();
        versions.push(version.to_owned());

        if !version.ends_with("+incompatible") {
            versions.swap(compatible, end);
            compatible += 1;
        }
    }

    drop(listing);

    let tip = if versions.is_empty() && go_pseudo_version(selector) {
        latest(ctx, &url, name).await?
    } else {
        None
    };

    let mut index = Index {
        ctx,
        url: &url,
        name,
        selector,
        tip: tip.as_deref(),
        versions: &versions,
        compatible,
        modules: BTreeMap::new(),
    };

    let (version, evidence) = index.resolve(retractions).await?;
    let selected_info = info(ctx, &format!("{url}/@v/{}.info", escaped(version))).await?;

    if selected_info != version {
        return Err(Failure::Invalid);
    }

    let mut selected = Selection::new(version);
    selected.facts.evidence.push(evidence.into());

    Ok(selected)
}

/// A compatibility probe, retraction authority and final release can be the
/// same tag. Keep only parsed metadata and never request one .mod twice.
struct Index<'a> {
    ctx: &'a Transport,
    url: &'a str,
    name: &'a str,
    selector: &'a str,
    tip: Option<&'a str>,
    versions: &'a [String],
    compatible: usize,
    modules: BTreeMap<&'a str, Option<Module>>,
}

impl<'a> Index<'a> {
    /// Read retractions even from a renamed head. Only the selected release
    /// must declare the requested identity, including when it is the head.
    async fn resolve(
        &mut self,
        ranges: &mut Vec<(String, String)>,
    ) -> Result<(&'a str, &'static str), Failure> {
        let selector = self.selector;
        let mut evidence = super::go_policy(selector);
        let version = match self.authority(ranges).await {
            Ok(head) if selector == "latest" && ranges.is_empty() => head,
            Ok(_) => {
                // A self-retraction can move the probe to a pre-module tag.
                self.choose(selector, ranges).await?
            }
            Err(Failure::Missing) if !matches!(selector, "latest" | "prerelease") => {
                // A missing auxiliary source cannot replace the pin's own
                // module and info checks, or undo a known withdrawal.
                evidence = crate::GO_RETRACTIONS_UNCHECKED;
                select_go(self.name, selector, self.versions, ranges)?
            }
            Err(error) => return Err(error),
        };

        let name = self.name;
        let versions = self.versions;
        let selected = self.module(version).await?;

        if !selected.matches {
            return Err(Failure::Invalid);
        }

        if evidence == crate::GO_RETRACTIONS_UNCHECKED && !selected.retractions.is_empty() {
            // A pin can explicitly retract itself even when the head is missing.
            select_go(name, version, versions, &selected.retractions)?;
        }

        Ok((version, evidence))
    }

    /// Keep a missing compatibility probe or head distinct from missing pin metadata.
    async fn authority(&mut self, ranges: &mut Vec<(String, String)>) -> Result<&'a str, Failure> {
        // @latest supplies retractions only. Never add it to the tag list
        // or substitute its version for the requested revision.
        let head = match self.tip {
            Some(tip) => tip,
            None => self.choose("latest", &[]).await?,
        };

        *ranges = std::mem::take(&mut self.module(head).await?.retractions);

        Ok(head)
    }

    /// The highest compatible version, even a prerelease, determines whether
    /// automatic selection may cross into a legacy major. Pins bypass this test.
    async fn choose(
        &mut self,
        selector: &'a str,
        ranges: &[(String, String)],
    ) -> Result<&'a str, Failure> {
        let mut versions = self.versions;

        if matches!(selector, "latest" | "prerelease")
            && self.compatible < versions.len()
            && let Some(probe) = go_compatibility_probe(self.name, versions, ranges)?
            && !self.module(probe).await?.synthetic
        {
            versions = &versions[..self.compatible];
        }

        Ok(select_go(self.name, selector, versions, ranges)?)
    }

    /// Share a decoded module across both passes without retaining the response buffer.
    async fn module(&mut self, version: &'a str) -> Result<&mut Module, Failure> {
        // Cache 404s within this selection too. If the missing file belongs
        // to the pin itself, it cannot become optional or be queried twice.
        let module = match self.modules.entry(version) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let url = format!("{}/@v/{}.mod", self.url, escaped(version));
                let value = match self.ctx.get(&url).await {
                    Ok(body) => Some(parse_module(text(&body)?, self.name)?),
                    Err(Failure::Missing) => None,
                    // HTTP 410 applies only to the requested file. A probe or
                    // retraction source cannot withdraw a different exact pin.
                    Err(Failure::Withdrawn)
                        if self.selector.starts_with('v') && version != self.selector =>
                    {
                        return Err(Failure::Invalid);
                    }
                    Err(error) => return Err(error),
                };

                entry.insert(value)
            }
        };

        module.as_mut().ok_or(Failure::Missing)
    }
}

/// Go proxy paths encode uppercase letters as an exclamation mark and lowercase letter.
fn escaped(value: &str) -> String {
    let mut path = String::new();

    for ch in value.chars() {
        if ch.is_ascii_uppercase() {
            path.push('!');
        }

        path.push(ch.to_ascii_lowercase());
    }

    path
}

struct Module {
    matches: bool,
    synthetic: bool,
    retractions: Vec<(String, String)>,
}

/// Parse only the module identity and inclusive retraction directives.
fn parse_module(body: &str, name: &str) -> Result<Module, Failure> {
    let mut declared = None;
    let mut block = false;
    let mut ranges = Vec::new();

    for raw in body.lines() {
        let mut tokens = [""; 6];
        let count = module_tokens(raw, &mut tokens)?;
        let range = match &tokens[..count] {
            [] => continue,
            [")"] if block => {
                block = false;
                continue;
            }
            line if block => line,
            ["module", value] => {
                let path = value
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(value);

                if declared.is_some() || Provider::GoModules.canonical(path).is_none() {
                    return Err(Failure::Invalid);
                }

                declared = Some(path);
                continue;
            }
            ["module", ..] => return Err(Failure::Invalid),
            ["retract", "("] => {
                block = true;
                continue;
            }
            ["retract", rest @ ..] => rest,
            _ => continue,
        };

        // A dependency can use newer directive syntax. As in Go's ParseLax,
        // isolate an unreadable interval without discarding adjacent entries.
        if let Some(interval) = retract_interval(range) {
            if ranges.len() >= 65536 {
                return Err(Failure::Invalid);
            }

            ranges.push(interval);
        }
    }

    if block {
        return Err(Failure::Invalid);
    }

    // Go's versionHasGoMod compares the exact proxy-generated bytes. Even
    // extra whitespace or comments indicate a real, authored go.mod.
    Ok(Module {
        matches: declared.ok_or(Failure::Invalid)? == name,
        synthetic: body == format!("module {name}\n"),
        retractions: ranges,
    })
}

/// Six tokens cover a complete interval. Scan the rest for unclosed quotes
/// without allocating a token vector for every line of a large module file.
fn module_tokens<'a>(mut line: &'a str, tokens: &mut [&'a str; 6]) -> Result<usize, Failure> {
    let mut count = 0;

    loop {
        line = line.trim_start();

        if line.is_empty() || line.starts_with("//") {
            return Ok(count);
        }

        let length = match line.as_bytes()[0] {
            quote @ (b'"' | b'`') => {
                let mut bytes = line.bytes().enumerate().skip(1);

                loop {
                    match bytes.next() {
                        Some((i, byte)) if byte == quote => break i + 1,
                        Some((_, b'\\')) if quote == b'"' => {
                            bytes.next();
                        }
                        Some(_) => (),
                        None => return Err(Failure::Invalid),
                    }
                }
            }
            b'[' | b']' | b'(' | b')' | b'{' | b'}' | b',' => 1,
            _ => line
                .char_indices()
                .find(|&(i, c)| {
                    c.is_whitespace() || "[](){},".contains(c) || line[i..].starts_with("//")
                })
                .map_or(line.len(), |(i, _)| i),
        };

        if let Some(slot) = tokens.get_mut(count) {
            *slot = &line[..length];
            count += 1;
        }

        line = &line[length..];
    }
}

/// A dependency may append tokens after the first complete version or interval.
fn retract_interval(tokens: &[&str]) -> Option<(String, String)> {
    match tokens {
        ["[", low, ",", high, "]", ..] => Some((retract_version(low)?, retract_version(high)?)),
        [token, ..] => {
            let version = retract_version(token)?;

            Some((version.clone(), version))
        }
        [] => None,
    }
}

/// Go permits quoted tokens. Only numeric escapes can encode SemVer characters.
fn retract_version(token: &str) -> Option<String> {
    if matches!(token, "[" | "]" | "(" | ")" | "," | "{" | "}") {
        return None;
    }

    let Some(quoted) = token.strip_prefix('"') else {
        return (!token.contains(['"', '\'', '`'])).then(|| token.to_owned());
    };

    let mut rest = quoted.strip_suffix('"')?;
    let mut version = String::with_capacity(rest.len());

    while let Some((prefix, escaped)) = rest.split_once('\\') {
        version.push_str(prefix);
        let (digits, count, radix) = match escaped.as_bytes().first() {
            Some(b'x') => (&escaped[1..], 2, 16),
            Some(b'u') => (&escaped[1..], 4, 16),
            Some(b'U') => (&escaped[1..], 8, 16),
            Some(b'0'..=b'7') => (escaped, 3, 8),
            _ => return None,
        };

        let (code, tail) = digits.split_at_checked(count)?;
        let value = u32::from_str_radix(code, radix).ok()?;

        version.push(char::from_u32(value)?);
        rest = tail;
    }

    version.push_str(rest);

    Some(version)
}
