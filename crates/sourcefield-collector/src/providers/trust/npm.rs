//! Exact tag resolution is intentionally independent of version ranking.

use super::{Failure, Provider, Selection, Transport, key};
use serde::{
    Deserialize, Deserializer,
    de::{Error, IgnoredAny, MapAccess, Visitor},
};
use std::fmt;

const REGISTRY: &str = "https://registry.npmjs.org";

/// Select one tag without retaining unrelated channels or accepting ambiguous JSON keys.
struct Tag<'a>(&'a str);

impl<'de> Visitor<'de> for Tag<'_> {
    type Value = Option<String>;

    fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("npm distribution tags")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut selected = None;

        while let Some(tag) = map.next_key::<String>()? {
            if tag != self.0 {
                map.next_value::<IgnoredAny>()?;
            } else if selected.is_some() {
                return Err(A::Error::custom("duplicate distribution tag"));
            } else {
                selected = Some(map.next_value()?);
            }
        }

        Ok(selected)
    }
}

/// Validate the tag target before using it as a registry path segment.
fn resolve(bytes: &[u8], selector: &str) -> Result<String, Failure> {
    let mut json = serde_json::Deserializer::from_slice(bytes);
    let version = json
        .deserialize_map(Tag(selector))
        .map_err(|_| Failure::Invalid)?;

    json.end().map_err(|_| Failure::Invalid)?;
    let version = version.ok_or(Failure::Missing)?;
    if !key(&version) {
        return Err(Failure::Invalid);
    }

    Ok(version)
}

#[derive(Default, Deserialize)]
struct Times {
    unpublished: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct Version {
    name: String,
    version: String,
    deprecated: Option<Deprecation>,
    #[serde(default)]
    time: Times,
    #[serde(default)]
    private: bool,
    dist: Option<Dist>,
}

// Older releases can use a boolean instead of the usual deprecation message.
#[derive(Deserialize)]
#[serde(untagged)]
enum Deprecation {
    Flag(bool),
    Message(String),
}

#[derive(Deserialize)]
struct Dist {
    integrity: Option<String>,
    attestations: Option<IgnoredAny>,
}

/// Freeze each channel against the same tag map and require an exact matching release.
pub(super) async fn observe(
    ctx: &Transport,
    name: &str,
    selector: &str,
) -> Result<Selection, Failure> {
    if Provider::Npm.canonical(name).as_deref() != Some(name) || !key(selector) {
        return Err(Failure::Invalid);
    }

    // Even abbreviated full histories can exceed the response budget. Release the tag
    // decoder before requesting the exact version, which also supplies provenance.
    let encoded = name.replace('/', "%2f");
    let tags = format!("{REGISTRY}/-/package/{encoded}/dist-tags");
    let version = resolve(&ctx.get(&tags).await?, selector)?;
    let url = format!("{REGISTRY}/{encoded}/{version}");
    let bytes = ctx.get(&url).await.map_err(|error| match error {
        // A missing target contradicts a published tag. Never substitute another version.
        Failure::Missing => Failure::Invalid,
        other => other,
    })?;

    select(&bytes, name, &version)
}

fn select(bytes: &[u8], name: &str, version: &str) -> Result<Selection, Failure> {
    let release: Version = serde_json::from_slice(bytes).map_err(|_| Failure::Invalid)?;

    if release.name != name || release.version != version || release.private {
        return Err(Failure::Invalid);
    }

    if release.time.unpublished.is_some() {
        return Err(Failure::Withdrawn);
    }

    let mut result = Selection::new(release.version);
    result.facts.deprecated = match release.deprecated {
        Some(Deprecation::Message(text)) => !text.is_empty(),
        Some(Deprecation::Flag(value)) => value,
        None => false,
    };

    if let Some(dist) = release.dist {
        if let Some(digest) = dist.integrity {
            if digest.is_empty()
                || digest.len() > 128
                || !digest
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-+/=".contains(&c))
            {
                return Err(Failure::Invalid);
            }

            result.facts.digest = Some(digest);
        }

        if dist.attestations.is_some() {
            result
                .facts
                .evidence
                .push("registry-attestation-listed".into());
        }
    }

    Ok(result)
}
