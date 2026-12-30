//! PEP 691 project pages. Group distribution files before choosing a release.

use std::collections::{BTreeMap, BTreeSet};

use reqwest::header::{ACCEPT, HeaderMap, HeaderValue};
use serde::Deserialize;
use serde_json::value::RawValue;
use sourcefield_core::package_policies::{
    Candidate, python_compatible, python_post_release, python_public_release, select,
};

use super::{DistributionMember, Failure, Provider, Selection, Transport, Value, digest, string};

pub(super) type Selections = BTreeMap<String, Result<Selection, Failure>>;

/// Borrow records from the single reserved body. A project can contain thousands
/// of files with URLs and extra metadata that no selection needs to keep.
#[derive(Deserialize)]
struct Page<'a> {
    name: String,
    #[serde(default, deserialize_with = "listed_versions")]
    versions: Option<Vec<String>>,
    #[serde(borrow)]
    files: Vec<&'a RawValue>,
}

/// Older indexes omit versions. An explicit null is not an authoritative list.
fn listed_versions<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<Vec<String>>, D::Error> {
    Vec::deserialize(input).map(Some)
}

pub(super) async fn fetch(
    ctx: &Transport,
    name: &str,
    member: &DistributionMember,
) -> Result<Selections, Failure> {
    let target = member.target.as_deref();
    let mut headers = HeaderMap::new();
    headers.insert(
        ACCEPT,
        HeaderValue::from_static(super::super::transport::SIMPLE),
    );

    let url = format!("https://pypi.org/simple/{name}/");
    let body = ctx.get_with(&url, headers).await?;

    // Derived struct deserializers also accept positional tuples. The Simple
    // API requires named fields and never defines an array representation.
    if body.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return Err(Failure::Invalid);
    }

    let page: Page<'_> = serde_json::from_slice(&body).map_err(|_| Failure::Invalid)?;

    if Provider::PyPi.canonical(&page.name).as_deref() != Some(name) {
        return Err(Failure::Invalid);
    }

    let advertised = page
        .versions
        .as_deref()
        .map(IndexVersions::read)
        .transpose()?;

    let mut releases = BTreeMap::<String, Vec<String>>::new();
    let mut seen = BTreeMap::new();

    for record in page.files {
        let file: Value = serde_json::from_str(record.get()).map_err(|_| Failure::Invalid)?;
        let filename = string(&file, "filename")?;

        if filename.len() > 255 {
            return Err(Failure::Invalid);
        }

        let Some(artifact) = artifact(name, filename, advertised.as_ref())? else {
            continue;
        };

        let hash = string(&file["hashes"], "sha256")?;
        digest(hash, 64)?;

        if let Some(previous) = seen.insert(filename.to_owned(), record) {
            // Compare all metadata only on collision, including fields we never render.
            let prior: Value =
                serde_json::from_str(previous.get()).map_err(|_| Failure::Invalid)?;

            if prior != file {
                return Err(Failure::Invalid);
            }

            continue;
        }

        let requires = match file.get("requires-python") {
            Some(Value::String(value)) => Some(value.as_str()),
            Some(Value::Null) | None => None,
            _ => return Err(Failure::Invalid),
        };

        if !python_compatible(target, requires, artifact.tags)? {
            continue;
        }

        let files = releases.entry(artifact.version.to_owned()).or_default();
        match file.get("yanked") {
            None | Some(Value::Bool(false)) => files.push(filename.to_owned()),
            Some(Value::Bool(true) | Value::String(_)) => (),
            _ => return Err(Failure::Invalid),
        }
    }

    let mut results = Selections::new();

    for selector in member.channels() {
        results
            .entry(selector.to_owned())
            .or_insert_with(|| choose(name, selector, advertised.as_ref(), &releases));
    }

    Ok(results)
}

/// A missing or withdrawn pin must not affect a different selector.
fn choose(
    name: &str,
    selector: &str,
    advertised: Option<&IndexVersions<'_>>,
    releases: &BTreeMap<String, Vec<String>>,
) -> Result<Selection, Failure> {
    let candidates = releases
        .iter()
        .map(|(v, files)| Candidate::new(v, files.is_empty()));

    let selector = advertised
        .as_ref()
        .and_then(|index| index.resolve(selector))
        .unwrap_or(selector);

    let version = select(Provider::PyPi, name, selector, candidates)?;

    if releases[version].len() > 256 {
        return Err(Failure::Invalid);
    }

    let mut result = Selection::new(version);
    result.facts.artifacts = releases[version].clone();
    result.facts.artifacts.sort_unstable();

    Ok(result)
}

/// Index spellings are authoritative for URLs. PEP 440 permits a wheel and its
/// source archive to use different spellings of the same post release.
struct IndexVersions<'a> {
    listed: BTreeSet<&'a str>,
    posts: BTreeMap<String, &'a str>,
}

impl<'a> IndexVersions<'a> {
    fn read(versions: &'a [String]) -> Result<Self, Failure> {
        let mut listed = BTreeSet::new();
        let mut posts = BTreeMap::new();

        for version in versions.iter().map(String::as_str) {
            if !python_public_release(version) || !listed.insert(version) {
                continue;
            }

            // Two destinations for one PEP 440 key make alias resolution ambiguous.
            if let Some(key) = python_post_release(version)
                && posts.insert(key, version).is_some()
            {
                return Err(Failure::Invalid);
            }
        }

        Ok(Self { listed, posts })
    }

    fn resolve(&self, version: &str) -> Option<&'a str> {
        self.listed.get(version).copied().or_else(|| {
            let key = python_post_release(version)?;

            self.posts.get(&key).copied()
        })
    }
}

/// Only the release spelling and interpreter tags participate in selection.
struct Artifact<'a> {
    version: &'a str,
    tags: Option<&'a str>,
}

/// Admit files before inspecting their hashes or compatibility. A legacy filename
/// without an exact project and release cannot establish or invalidate a listing.
fn artifact<'a>(
    name: &str,
    filename: &'a str,
    advertised: Option<&IndexVersions<'a>>,
) -> Result<Option<Artifact<'a>>, Failure> {
    // Legacy wheels can use commas instead of dots between tags. Never
    // rewrite an unsupported filename or let it invalidate unrelated files.
    if !filename
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"._-+!".contains(&b))
    {
        return Ok(None);
    }

    let identity = if let Some(wheel) = filename.strip_suffix(".whl") {
        wheel_identity(name, wheel).map(|(version, tags)| (version, Some(tags)))
    } else if let Some(stem) = filename
        .strip_suffix(".tar.gz")
        .or_else(|| filename.strip_suffix(".zip"))
    {
        archive_version(name, stem).map(|version| (version, None))
    } else {
        return Ok(None);
    };

    let Some((version, tags)) = identity else {
        // Older indexes have no independent inventory to constrain file identity.
        return if advertised.is_some() {
            Ok(None)
        } else {
            Err(Failure::Invalid)
        };
    };

    let version = match advertised {
        Some(index) => index.resolve(version),
        // Without an inventory the same dash could introduce a post release
        // or separate a longer project name from its version.
        None if !version.contains('-') && python_public_release(version) => Some(version),
        None => None,
    };

    let Some(version) = version else {
        return Ok(None);
    };

    Ok(Some(Artifact { version, tags }))
}

/// A dash can belong to the normalized project name or a PEP 440 release.
/// Match the full project first and leave the entire suffix for the index.
fn archive_version<'a>(name: &str, stem: &'a str) -> Option<&'a str> {
    stem.match_indices('-').find_map(|(offset, _)| {
        (offset >= name.len() && Provider::PyPi.canonical(&stem[..offset]).as_deref() == Some(name))
            .then(|| &stem[offset + 1..])
    })
}

/// A build tag starts with a digit. Reading compatibility tags from the right
/// keeps that optional field separate from the distribution and version.
fn wheel_identity<'a>(name: &str, wheel: &'a str) -> Option<(&'a str, &'a str)> {
    let mut fields = wheel.split('-');
    let project = fields.next()?;
    let version = fields.next()?;
    let platform = fields.next_back()?;
    let abi = fields.next_back()?;
    let tags = fields.next_back()?;
    let build = fields.next();

    if platform.is_empty()
        || abi.is_empty()
        || tags.is_empty()
        || build.is_some_and(|value| !value.starts_with(|c: char| c.is_ascii_digit()))
        || fields.next().is_some()
        || Provider::PyPi.canonical(project).as_deref() != Some(name)
    {
        return None;
    }

    Some((version, tags))
}
