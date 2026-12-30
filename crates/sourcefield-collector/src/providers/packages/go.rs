//! Go proxy paths and module directives. No module archive or package code is required.

use std::collections::{BTreeMap, btree_map::Entry};

use super::{Failure, Provider, Selection, Transport, text};
use sourcefield_core::package_policies::{go_compatibility_probe, select_go};

/// Resolve the retraction authority before considering an exact or floating selector.
pub(super) async fn fetch(
    ctx: &Transport,
    name: &str,
    selector: &str,
    retractions: &mut Vec<(String, String)>,
) -> Result<Selection, Failure> {
    let url = format!("https://proxy.golang.org/{}/@v", escaped(name));
    let listing = ctx.get(&format!("{url}/list")).await?;
    let mut versions = Vec::new();
    let mut compatible = 0;

    for version in text(&listing)?.lines() {
        if version.is_empty() || version.len() > 128 || versions.len() >= 65536 {
            return Err(Failure::Invalid);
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

    let mut index = Index {
        ctx,
        url: &url,
        name,
        versions: &versions,
        compatible,
        modules: BTreeMap::new(),
    };

    let version = index.resolve(selector, retractions).await?;
    let info = ctx
        .json(&format!("{url}/{}.info", escaped(version)))
        .await?;

    if info["Version"] != version {
        return Err(Failure::Invalid);
    }

    Ok(Selection::new(version))
}

/// A compatibility probe, retraction authority and final release can be the
/// same tag. Keep only parsed metadata and never request one .mod twice.
struct Index<'a> {
    ctx: &'a Transport,
    url: &'a str,
    name: &'a str,
    versions: &'a [String],
    compatible: usize,
    modules: BTreeMap<&'a str, Module>,
}

impl<'a> Index<'a> {
    /// Read retractions even from a renamed head. Only the selected release
    /// must declare the requested identity, including when it is the head.
    async fn resolve(
        &mut self,
        selector: &'a str,
        ranges: &mut Vec<(String, String)>,
    ) -> Result<&'a str, Failure> {
        let version = if self.versions.is_empty() {
            // An untagged module can still supply an explicit pseudo-version.
            select_go(self.name, selector, self.versions, &[])?
        } else {
            let authority = self.choose("latest", &[]).await?;
            *ranges = std::mem::take(&mut self.module(authority).await?.retractions);

            if selector == "latest" && ranges.is_empty() {
                authority
            } else {
                // A self-retraction can move the compatibility probe to an
                // older tag that predates the module transition.
                self.choose(selector, ranges).await?
            }
        };

        if !self.module(version).await?.matches {
            return Err(Failure::Invalid);
        }

        Ok(version)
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
        match self.modules.entry(version) {
            Entry::Occupied(entry) => Ok(entry.into_mut()),
            Entry::Vacant(entry) => {
                let url = format!("{}/{}.mod", self.url, escaped(version));
                let body = self.ctx.get(&url).await?;

                Ok(entry.insert(parse_module(text(&body)?, self.name)?))
            }
        }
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
        let line = raw.split("//").next().unwrap_or_default().trim();

        if line.is_empty() {
            continue;
        }

        if block && line == ")" {
            block = false;
            continue;
        }

        let (key, value) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let value = value.trim();
        let range = match key {
            _ if block => line,
            "module" => {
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
            "retract" if value == "(" => {
                block = true;
                continue;
            }
            "retract" => value,
            _ => continue,
        };

        let (lo, hi) = if let Some(start) = range.strip_prefix('[') {
            start
                .strip_suffix(']')
                .and_then(|v| v.split_once(','))
                .ok_or(Failure::Invalid)?
        } else {
            (range, range)
        };

        if lo.len() > 128 || hi.len() > 128 || ranges.len() >= 65536 {
            return Err(Failure::Invalid);
        }

        ranges.push((lo.trim().into(), hi.trim().into()));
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
