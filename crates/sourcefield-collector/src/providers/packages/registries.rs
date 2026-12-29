//! Decode the Cargo sparse index, Hex releases, Composer P2 and publisher rock manifests.

use super::{Failure, Provider, Selection, Transport, Value, array, digest, string, text};
use serde::Deserialize;
use sourcefield_core::package_policies::{Candidate, select};

#[derive(Deserialize)]
struct CrateEntry {
    name: String,
    vers: String,
    cksum: String,
    yanked: bool,
}

pub(super) async fn cargo(
    ctx: &Transport,
    name: &str,
    selector: &str,
) -> Result<Selection, Failure> {
    let path = name.to_ascii_lowercase();
    let prefix = match path.len() {
        1 | 2 => path.len().to_string(),
        3 => format!("3/{}", &path[..1]),
        _ => format!("{}/{}", &path[..2], &path[2..4]),
    };
    let url = format!("https://index.crates.io/{prefix}/{path}");
    let mut entries = Vec::new();
    for line in text(&ctx.get(&url).await?)?.lines() {
        let entry: CrateEntry = serde_json::from_str(line).map_err(|_| Failure::Invalid)?;
        if entry.name.to_ascii_lowercase() != path {
            return Err(Failure::Invalid);
        }
        digest(&entry.cksum, 64)?;
        entries.push(entry);
    }

    let versions = entries.iter().map(|e| Candidate::new(&e.vers, e.yanked));
    let version = select(Provider::CratesIo, name, selector, versions)?;
    let entry = entries
        .iter()
        .find(|e| e.vers == version)
        .ok_or(Failure::Invalid)?;
    let url = format!("https://crates.io/api/v1/crates/{path}/{version}");
    let data = ctx.json(&url).await?;
    let release = &data["version"];
    if release["crate"] != entry.name
        || release["num"] != version
        || release["checksum"] != entry.cksum
    {
        return Err(Failure::Invalid);
    }
    if release["yanked"].as_bool().ok_or(Failure::Invalid)? {
        return Err(Failure::Withdrawn);
    }

    let mut result = Selection::new(version);
    result.facts.digest = Some(format!("sha256:{}", entry.cksum));
    Ok(result)
}

pub(super) async fn hex(ctx: &Transport, name: &str, selector: &str) -> Result<Selection, Failure> {
    let url = format!("https://hex.pm/api/packages/{name}");
    let package = ctx.json(&url).await?;
    if package["repository"] != "hexpm" || package["name"] != name || package["url"] != url {
        return Err(Failure::Invalid);
    }
    let retired = package["retirements"].as_object().ok_or(Failure::Invalid)?;
    let releases = array(&package, "releases")?;
    let mut versions = Vec::new();
    for item in releases {
        let version = string(item, "version")?;
        versions.push(Candidate::new(version, retired.contains_key(version)));
    }
    let version = select(Provider::Hex, name, selector, versions)?;
    let endpoint = format!("{url}/releases/{version}");
    let entry = releases
        .iter()
        .find(|r| r["version"] == version)
        .ok_or(Failure::Invalid)?;
    if entry["url"] != endpoint {
        return Err(Failure::Invalid);
    }

    let release = ctx.json(&endpoint).await?;
    let checksum = string(&release, "checksum")?;
    digest(checksum, 64)?;
    if release["package_url"] != url
        || release["version"] != version
        || release["url"] != endpoint
        || entry.get("checksum").is_some_and(|c| c != checksum)
    {
        return Err(Failure::Invalid);
    }
    match release.get("retirement") {
        Some(Value::Null) => (),
        Some(Value::Object(_)) => return Err(Failure::Withdrawn),
        _ => return Err(Failure::Invalid),
    }

    let mut result = Selection::new(version);
    result.facts.digest = Some(format!("sha256:{checksum}"));
    if !retired.is_empty() {
        result.facts.evidence.push("has-retired-releases".into());
    }
    Ok(result)
}

pub(super) async fn composer(
    ctx: &Transport,
    name: &str,
    selector: &str,
) -> Result<Selection, Failure> {
    let url = format!("https://repo.packagist.org/p2/{name}.json");
    let data = ctx.json(&url).await?;
    let compact = match data.get("minified") {
        Some(value) if value == "composer/2.0" => true,
        None => false,
        _ => return Err(Failure::Invalid),
    };
    let rows = array(&data["packages"], name)?;
    let mut expanded = std::collections::BTreeMap::new();
    let mut versions = Vec::new();
    let mut abandoned = std::collections::BTreeSet::new();
    // P2 deltas inherit even optional fields. Expand in wire order before ranking.
    for row in rows {
        if !compact {
            expanded.clear();
        }
        for (key, value) in row.as_object().ok_or(Failure::Invalid)? {
            if value == "__unset" {
                if !compact || expanded.remove(key.as_str()).is_none() {
                    return Err(Failure::Invalid);
                }
            } else {
                expanded.insert(key.as_str(), value);
            }
        }
        let field = |key| {
            expanded
                .get(key)
                .and_then(|v| v.as_str())
                .ok_or(Failure::Invalid)
        };
        if field("name")? != name {
            return Err(Failure::Invalid);
        }
        let version = field("version")?;
        let normalized = field("version_normalized")?;
        match expanded.get("abandoned").copied() {
            None | Some(Value::Bool(false)) => (),
            Some(Value::Bool(true) | Value::String(_)) => {
                abandoned.insert(version);
            }
            _ => return Err(Failure::Invalid),
        }
        versions.push(Candidate {
            normalized: Some(normalized),
            ..Candidate::new(version, false)
        });
    }

    let version = select(Provider::Packagist, name, selector, versions)?;
    let mut result = Selection::new(version);
    result.facts.deprecated = abandoned.contains(version);
    Ok(result)
}

pub(super) async fn rocks(
    ctx: &Transport,
    name: &str,
    selector: &str,
    target: Option<&str>,
) -> Result<Selection, Failure> {
    let (publisher, rock) = name.split_once('/').ok_or(Failure::Invalid)?;
    let suffix = target.map_or_else(String::new, |lua| format!("-{lua}"));
    let url = format!("https://luarocks.org/manifests/{publisher}/manifest{suffix}.json");
    let data = ctx.json(&url).await?;
    let repository = data["repository"].as_object().ok_or(Failure::Invalid)?;
    let entries = repository
        .get(rock)
        .ok_or(Failure::Missing)?
        .as_object()
        .ok_or(Failure::Invalid)?;
    let versions = entries.keys().map(|v| Candidate::new(v, false));
    let version = select(Provider::LuaRocks, name, selector, versions)?;
    let (upstream, revision) = version.rsplit_once('-').ok_or(Failure::Invalid)?;
    let mut result = Selection::new(upstream);
    result.facts.revision = Some(revision.into());
    for file in entries[version].as_array().ok_or(Failure::Invalid)? {
        let arch = string(file, "arch")?;
        if arch.is_empty()
            || arch.len() > 64
            || !arch
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        {
            return Err(Failure::Invalid);
        }
        result.facts.artifacts.push(arch.into());
    }
    result.facts.artifacts.sort_unstable();
    result.facts.artifacts.dedup();
    if result.facts.artifacts.is_empty() || result.facts.artifacts.len() > 256 {
        return Err(Failure::Invalid);
    }
    Ok(result)
}
