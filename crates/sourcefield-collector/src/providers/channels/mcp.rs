//! The registry describes servers. Package references never trigger discovery or invocation.

use serde_json::Value;
use sourcefield_core::Provider;

use super::{Failure, Selection, oci::valid_digest, select};

const OFFICIAL: &str = "io.modelcontextprotocol.registry/official";

/// Official lifecycle metadata lives outside the publisher-controlled server document.
pub(super) fn entry(record: &Value, name: &str, selector: &str) -> Result<Selection, Failure> {
    let server = &record["server"];
    let official = &record["_meta"][OFFICIAL];

    if server["name"] != name {
        return Err(Failure::Invalid);
    }

    let mut result = select(&server["version"], selector)?;
    let status = official["status"].as_str().ok_or(Failure::Invalid)?;

    result.facts.deprecated = match status {
        "active" => false,
        "deprecated" => true,
        "deleted" => return Err(Failure::Withdrawn),
        _ => return Err(Failure::Invalid),
    };

    if selector == "latest" && official["isLatest"] != true {
        return Err(Failure::Invalid);
    }

    result.facts.evidence.push(format!("status:{status}"));

    if let Some(packages) = server.get("packages") {
        for package in packages.as_array().ok_or(Failure::Invalid)? {
            if let Some(binding) = reference(package)? {
                result.facts.evidence.push(binding);
                if result.facts.evidence.len() > 256 {
                    return Err(Failure::Invalid);
                }
            }
        }
    }

    result.facts.evidence.sort_unstable();
    result.facts.evidence.dedup();

    Ok(result)
}

/// Emit ref|provider|canonical name|selector|optional sha256 digest for later admission.
/// Only supported public coordinates can participate. No arguments, URLs or remotes leave here.
fn reference(package: &Value) -> Result<Option<String>, Failure> {
    let id = package["identifier"].as_str().ok_or(Failure::Invalid)?;
    let mut version = package["version"].as_str();
    let mut digest = package["fileSha256"]
        .as_str()
        .map(|hex| format!("sha256:{hex}"));

    let (provider, source, name) = match package["registryType"].as_str() {
        Some("npm") => (Provider::Npm, "https://registry.npmjs.org", id),
        Some("pypi") => (Provider::PyPi, "https://pypi.org", id),
        Some("cargo") => (Provider::CratesIo, "https://crates.io", id),
        Some("nuget") => (Provider::NuGet, "https://api.nuget.org/v3/index.json", id),
        Some("oci") => {
            let (registry, image) = id.split_once('/').ok_or(Failure::Invalid)?;
            let (provider, origin) = match registry {
                "docker.io" => (Provider::DockerHub, "https://docker.io"),
                "ghcr.io" => (Provider::GitHubContainerRegistry, "https://ghcr.io"),
                _ => return Ok(None),
            };

            let (image, pinned) = match image.split_once('@') {
                Some((path, pin)) => (path, Some(pin)),
                None => (image, None),
            };

            if let Some(pin) = pinned {
                if digest.as_deref().is_some_and(|other| other != pin) {
                    return Err(Failure::Invalid);
                }

                digest = Some(pin.to_owned());
            }

            let (path, tag) = match image.rsplit_once(':') {
                Some((path, tag)) => (path, Some(tag)),
                None => (image, pinned),
            };

            if version.is_some() && tag.is_some() && version != tag {
                return Err(Failure::Invalid);
            }

            version = tag.or(version);
            (provider, origin, path)
        }
        Some(_) => return Ok(None),
        None => return Err(Failure::Invalid),
    };

    if let Some(origin) = package.get("registryBaseUrl")
        && origin.as_str().map(|s| s.trim_end_matches('/')) != Some(source)
    {
        return Ok(None);
    }

    let Some(version) = version else {
        return Ok(None);
    };
    let name = provider.canonical(name).ok_or(Failure::Invalid)?;

    if version.is_empty()
        || version.len() > 128
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_+~:!".contains(&b))
        || digest.as_deref().is_some_and(|s| !valid_digest(s))
        || (package.get("fileSha256").is_some() && !package["fileSha256"].is_string())
    {
        return Err(Failure::Invalid);
    }

    let kind = provider.as_str();
    let digest = digest.unwrap_or_default();

    Ok(Some(format!("ref|{kind}|{name}|{version}|{digest}")))
}
