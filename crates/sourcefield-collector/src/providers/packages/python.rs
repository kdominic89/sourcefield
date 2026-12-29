//! PEP 691 project pages. Group distribution files before choosing a release.

use std::collections::{BTreeMap, BTreeSet};

use reqwest::header::{ACCEPT, HeaderMap, HeaderValue};
use sourcefield_core::package_policies::{Candidate, python_compatible, select, valid_selector};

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

    let advertised = if page.get("versions").is_some() {
        Some(
            array(&page, "versions")?
                .iter()
                .map(|v| v.as_str().ok_or(Failure::Invalid))
                .collect::<Result<BTreeSet<_>, _>>()?,
        )
    } else {
        None
    };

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

        if Provider::PyPi.canonical(project).as_deref() != Some(name) {
            if tags.is_none() && legacy_archive(name, project, version) {
                continue;
            }

            return Err(Failure::Invalid);
        }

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

    let version = select(Provider::PyPi, name, selector, candidates)?;

    // Historic filenames can disagree with the index spelling. Never link an
    // unadvertised winner or silently substitute another release for it.
    if advertised.is_some_and(|versions| !versions.contains(version))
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

/// Old source archives sometimes appended a codename or RC suffix after the version.
/// Only discard that ambiguous spelling for the requested project. A different project
/// with its own numeric version must still fail the identity check.
fn legacy_archive(name: &str, project: &str, suffix: &str) -> bool {
    let Some((owner, release)) = project.rsplit_once('-') else {
        return false;
    };

    Provider::PyPi.canonical(owner).as_deref() == Some(name)
        && release.starts_with(|c: char| c.is_ascii_digit())
        && valid_selector(Provider::PyPi, name, release, None)
        && suffix.starts_with(|c: char| c.is_ascii_alphabetic())
        && !valid_selector(Provider::PyPi, name, suffix, None)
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
