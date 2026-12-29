//! Exact tag resolution is intentionally independent of version ranking.

use super::{Failure, Provider, Selection, Transport, key};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Packument {
    name: String,
    #[serde(rename = "dist-tags", default, deserialize_with = "unique")]
    tags: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "unique")]
    versions: BTreeMap<String, Version>,
    #[serde(default)]
    time: Times,
    #[serde(default)]
    private: bool,
}

#[derive(Default, Deserialize)]
struct Times {
    unpublished: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Version {
    name: String,
    version: String,
    deprecated: Option<String>,
    #[serde(default)]
    private: bool,
    dist: Option<Dist>,
}

#[derive(Deserialize)]
struct Dist {
    integrity: Option<String>,
    attestations: Option<serde_json::Value>,
}

fn unique<'de, D, V>(input: D) -> Result<BTreeMap<String, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    V: Deserialize<'de>,
{
    use serde::de::{Error, MapAccess, Visitor};
    use std::{fmt, marker::PhantomData};

    struct Entries<V>(PhantomData<V>);

    impl<'de, V: Deserialize<'de>> Visitor<'de> for Entries<V> {
        type Value = BTreeMap<String, V>;

        fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
            out.write_str("a map with unique keys")
        }

        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
            let mut entries = BTreeMap::new();
            while let Some((key, value)) = map.next_entry()? {
                if entries.insert(key, value).is_some() {
                    return Err(A::Error::custom("duplicate entry"));
                }
            }

            Ok(entries)
        }
    }

    input.deserialize_map(Entries(PhantomData))
}

pub(super) async fn observe(
    ctx: &Transport,
    name: &str,
    selector: &str,
) -> Result<Selection, Failure> {
    if Provider::Npm.canonical(name).as_deref() != Some(name) || !key(selector) {
        return Err(Failure::Invalid);
    }

    let encoded = name.replace('/', "%2f");
    let bytes = ctx
        .get(&format!("https://registry.npmjs.org/{encoded}"))
        .await?;
    select(&bytes, name, selector)
}

pub(super) fn select(bytes: &[u8], name: &str, selector: &str) -> Result<Selection, Failure> {
    let package: Packument = serde_json::from_slice(bytes).map_err(|_| Failure::Invalid)?;
    if package.name != name || package.private {
        return Err(Failure::Invalid);
    }
    if package.time.unpublished.is_some() {
        return Err(Failure::Withdrawn);
    }

    let version = package.tags.get(selector).ok_or(Failure::Missing)?;
    let release = package.versions.get(version).ok_or(Failure::Invalid)?;
    if release.name != name || release.version != *version || !key(version) || release.private {
        return Err(Failure::Invalid);
    }

    let mut result = Selection::new(version.to_owned());
    result.facts.deprecated = release
        .deprecated
        .as_ref()
        .is_some_and(|text| !text.is_empty());
    if let Some(dist) = &release.dist {
        if let Some(digest) = &dist.integrity {
            if digest.len() > 128
                || !digest
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-+/=".contains(&c))
            {
                return Err(Failure::Invalid);
            }

            result.facts.digest = Some(digest.clone());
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
