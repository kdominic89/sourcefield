//! Go proxy paths and module directives. No module archive or package code is required.

use super::{Failure, Provider, Selection, Transport, text};
use sourcefield_core::package_policies::{Candidate, select, select_go};

pub(super) async fn fetch(
    ctx: &Transport,
    name: &str,
    selector: &str,
) -> Result<Selection, Failure> {
    let url = format!("https://proxy.golang.org/{}/@v", escaped(name));
    let listing = ctx.get(&format!("{url}/list")).await?;
    let mut versions = Vec::new();
    for version in text(&listing)?.lines() {
        if version.is_empty() || version.len() > 128 || versions.len() >= 65536 {
            return Err(Failure::Invalid);
        }
        versions.push(version.to_owned());
    }
    drop(listing);

    // The highest release is authoritative even when it retracts itself. Pseudo-versions
    // are not advertised by /list and may only enter the candidate set through a pin.
    let mut retracts = Vec::new();
    let mut head = None;
    if !versions.is_empty() {
        let release = select(
            Provider::GoModules,
            name,
            "latest",
            versions
                .iter()
                .map(|version| Candidate::new(version, false)),
        )?;
        retracts = module(ctx, &url, name, release).await?;
        head = Some(release.to_owned());
    }
    let version = select_go(name, selector, &versions, &retracts)?;
    if head.as_deref() != Some(version) {
        module(ctx, &url, name, version).await?;
    }

    let info = ctx
        .json(&format!("{url}/{}.info", escaped(version)))
        .await?;
    if info["Version"] != version {
        return Err(Failure::Invalid);
    }
    Ok(Selection::new(version))
}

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

async fn module(
    ctx: &Transport,
    url: &str,
    name: &str,
    version: &str,
) -> Result<Vec<(String, String)>, Failure> {
    let body = ctx.get(&format!("{url}/{}.mod", escaped(version))).await?;
    let mut declared = false;
    let mut block = false;
    let mut ranges = Vec::new();
    for raw in text(&body)?.lines() {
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
                if declared || path != name {
                    return Err(Failure::Invalid);
                }
                declared = true;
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
    if !declared || block {
        return Err(Failure::Invalid);
    }
    Ok(ranges)
}
