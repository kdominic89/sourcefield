//! PEP 691 project pages. Group distribution files before choosing a release.

use std::collections::{BTreeMap, BTreeSet};

use reqwest::header::{ACCEPT, HeaderMap, HeaderValue};
use sourcefield_core::package_policies::{
    Candidate, python_compatible, python_post_release, select, valid_selector,
};

use super::{Failure, Provider, Selection, Transport, Value, array, digest, string};

pub(super) async fn fetch(
    ctx: &Transport,
    name: &str,
    selector: &str,
    target: Option<&str>,
) -> Result<Selection, Failure> {
    let mut headers = HeaderMap::new();
    headers.insert(
        ACCEPT,
        HeaderValue::from_static("application/vnd.pypi.simple.v1+json"),
    );

    let url = format!("https://pypi.org/simple/{name}/");
    let page: Value = serde_json::from_slice(&ctx.get_with(&url, headers).await?)
        .map_err(|_| Failure::Invalid)?;

    if Provider::PyPi.canonical(string(&page, "name")?).as_deref() != Some(name) {
        return Err(Failure::Invalid);
    }

    let advertised = IndexVersions::read(&page)?;

    let mut releases = BTreeMap::<&str, Vec<&str>>::new();
    let mut seen = BTreeMap::new();

    for file in array(&page, "files")? {
        let filename = string(file, "filename")?;
        if filename.len() > 255 {
            return Err(Failure::Invalid);
        }

        let Some((project, version, tags)) = identity(filename) else {
            // Obsolete formats such as eggs do not qualify as a wheel or source archive.
            if filename.ends_with(".whl")
                || filename.ends_with(".tar.gz")
                || filename.ends_with(".zip")
            {
                return Err(Failure::Invalid);
            }

            continue;
        };

        if !filename
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+!".contains(&b))
        {
            return Err(Failure::Invalid);
        }

        let version = if Provider::PyPi.canonical(project).as_deref() == Some(name) {
            advertised
                .as_ref()
                .and_then(|index| index.resolve(version))
                .unwrap_or(version)
        } else if tags.is_none() {
            let Some(listed) = legacy_archive(name, project, version, advertised.as_ref())? else {
                continue;
            };

            listed
        } else {
            return Err(Failure::Invalid);
        };

        let hash = string(&file["hashes"], "sha256")?;
        digest(hash, 64)?;

        if let Some(previous) = seen.insert(filename, file) {
            if previous != file {
                return Err(Failure::Invalid);
            }

            continue;
        }

        let requires = match file.get("requires-python") {
            Some(Value::String(value)) => Some(value.as_str()),
            Some(Value::Null) | None => None,
            _ => return Err(Failure::Invalid),
        };

        if !python_compatible(target, requires, tags)? {
            continue;
        }

        let files = releases.entry(version).or_default();
        match file.get("yanked") {
            None | Some(Value::Bool(false)) => files.push(filename),
            Some(Value::Bool(true) | Value::String(_)) => (),
            _ => return Err(Failure::Invalid),
        }
    }

    let candidates = releases
        .iter()
        .map(|(v, files)| Candidate::new(v, files.is_empty()));

    let selector = advertised
        .as_ref()
        .and_then(|index| index.resolve(selector))
        .unwrap_or(selector);

    let version = select(Provider::PyPi, name, selector, candidates)?;

    // Historic filenames can disagree with the index spelling. Never link an
    // unadvertised winner or silently substitute another release for it.
    if advertised.is_some_and(|index| !index.listed.contains(version))
        || releases[version].len() > 256
    {
        return Err(Failure::Invalid);
    }

    let mut result = Selection::new(version);
    result.facts.artifacts = releases[version]
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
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
    fn read(page: &'a Value) -> Result<Option<Self>, Failure> {
        if page.get("versions").is_none() {
            return Ok(None);
        }

        let mut listed = BTreeSet::new();
        let mut posts = BTreeMap::new();

        for value in array(page, "versions")? {
            let version = value.as_str().ok_or(Failure::Invalid)?;

            if !listed.insert(version) {
                continue;
            }

            // Two destinations for one PEP 440 key make alias resolution ambiguous.
            if let Some(key) = python_post_release(version)
                && posts.insert(key, version).is_some()
            {
                return Err(Failure::Invalid);
            }
        }

        Ok(Some(Self { listed, posts }))
    }

    fn resolve(&self, version: &str) -> Option<&'a str> {
        self.listed.get(version).copied().or_else(|| {
            let key = python_post_release(version)?;

            self.posts.get(&key).copied()
        })
    }
}

/// A trailing number in a historic archive can be a post release, a build
/// suffix or the version of a different project. Only the index can settle it.
fn legacy_archive<'a>(
    name: &str,
    project: &str,
    suffix: &str,
    advertised: Option<&IndexVersions<'a>>,
) -> Result<Option<&'a str>, Failure> {
    let (owner, release) = project.rsplit_once('-').ok_or(Failure::Invalid)?;

    if Provider::PyPi.canonical(owner).as_deref() != Some(name)
        || !release.starts_with(|c: char| c.is_ascii_digit())
        || !valid_selector(Provider::PyPi, name, release, None)
    {
        return Err(Failure::Invalid);
    }

    if let Some(index) = advertised {
        let version = format!("{release}-{suffix}");

        if let Some(listed) = index.resolve(&version) {
            return Ok(Some(listed));
        }

        // Some historical uploads used build suffixes without publishing the
        // corresponding post release. Do not assign their bytes to the base.
        if suffix.bytes().all(|c| c.is_ascii_digit())
            && index.listed.contains(release)
            && !index.listed.contains(suffix)
        {
            return Ok(None);
        }
    }

    if suffix.starts_with(|c: char| c.is_ascii_alphabetic())
        && !valid_selector(Provider::PyPi, name, suffix, None)
    {
        return Ok(None);
    }

    Err(Failure::Invalid)
}

fn identity(filename: &str) -> Option<(&str, &str, Option<&str>)> {
    if let Some(wheel) = filename.strip_suffix(".whl") {
        let fields: Vec<_> = wheel.split('-').collect();

        if fields.contains(&"") || !(5..=6).contains(&fields.len()) {
            return None;
        }

        return Some((fields[0], fields[1], Some(fields[fields.len() - 3])));
    }

    let source = filename
        .strip_suffix(".tar.gz")
        .or_else(|| filename.strip_suffix(".zip"))?;

    let (project, version) = source.rsplit_once('-')?;
    Some((project, version, None))
}
