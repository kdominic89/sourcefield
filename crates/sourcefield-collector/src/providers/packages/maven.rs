//! Central artifact metadata and exact packaging/classifier availability.

use std::{borrow::Cow, collections::BTreeSet};

use super::{Failure, Selection, Transport, digest, text};
use quick_xml::{Reader, events::Event};
use sourcefield_core::package_policies::maven_release;

pub(super) async fn fetch(
    ctx: &Transport,
    name: &str,
    selector: &str,
    target: Option<&str>,
) -> Result<Selection, Failure> {
    let (group, artifact) = name.split_once(':').ok_or(Failure::Invalid)?;
    let path = group.replace('.', "/");
    let url = format!("https://repo.maven.apache.org/maven2/{path}/{artifact}");
    let metadata = ctx.get(&format!("{url}/maven-metadata.xml")).await?;
    let version = declared(text(&metadata)?, group, artifact, selector)?.to_owned();
    drop(metadata);
    let mut result = Selection::new(&version);

    if let Some(target) = target {
        let (extension, suffix) = match target.split_once(':') {
            Some((ext, classifier)) => (ext, format!("-{classifier}")),
            None => (target, String::new()),
        };
        let file = format!("{artifact}-{version}{suffix}.{extension}");
        // The sidecar proves the exact variant is listed without downloading a binary.
        // It is not a trusted artifact digest and cannot establish publisher control.
        let sidecar = ctx.get(&format!("{url}/{version}/{file}.sha1")).await?;
        digest(text(&sidecar)?.trim(), 40)?;
        result.facts.artifacts.push(file);
    }
    Ok(result)
}

// Central's artifact-level metadata has three containers and scalar leaves.
// Never resolve external references or accept a second coordinate elsewhere in the tree.
fn declared<'a>(
    xml: &'a str,
    group: &str,
    artifact: &str,
    selector: &'a str,
) -> Result<&'a str, Failure> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    reader.config_mut().check_comments = true;
    let mut seen = BTreeSet::new();
    let mut parent = "";
    let mut versions = Vec::new();
    let mut release = None;

    loop {
        match reader.read_event().map_err(|_| Failure::Invalid)? {
            Event::Decl(decl) if seen.is_empty() => {
                if decl.version().map_err(|_| Failure::Invalid)? != "1.0"
                    || decl
                        .encoding()
                        .is_some_and(|v| !v.is_ok_and(|s| s.eq_ignore_ascii_case("UTF-8")))
                {
                    return Err(Failure::Invalid);
                }
                seen.insert("declaration".to_owned());
            }
            Event::Comment(_) => (),
            Event::Start(tag) => {
                let key = tag.name().0;
                for attr in tag.attributes() {
                    let attr = attr.map_err(|_| Failure::Invalid)?;
                    if key != "metadata"
                        || attr.key.0 != "modelVersion"
                        || !matches!(attr.value.as_ref(), "1.0.0" | "1.1.0")
                    {
                        return Err(Failure::Invalid);
                    }
                }
                if parent != "versions" && !seen.insert(key.to_owned()) {
                    return Err(Failure::Invalid);
                }
                match (parent, key) {
                    ("", "metadata") => parent = "metadata",
                    ("metadata", "versioning") => parent = "versioning",
                    ("versioning", "versions") => parent = "versions",
                    ("metadata", "groupId") if scalar(&mut reader)? == group => (),
                    ("metadata", "artifactId") if scalar(&mut reader)? == artifact => (),
                    ("metadata", "version") | ("versioning", "latest" | "lastUpdated") => {
                        scalar(&mut reader)?;
                    }
                    ("versioning", "release") => release = Some(scalar(&mut reader)?),
                    ("versions", "version") => versions.push(scalar(&mut reader)?),
                    _ => return Err(Failure::Invalid),
                }
            }
            Event::End(_) => {
                parent = match parent {
                    "versions" => "versioning",
                    "versioning" => "metadata",
                    "metadata" => "",
                    _ => return Err(Failure::Invalid),
                }
            }
            Event::Eof
                if parent.is_empty()
                    && seen.contains("groupId")
                    && seen.contains("artifactId")
                    && seen.contains("versions") =>
            {
                break;
            }
            _ => return Err(Failure::Invalid),
        }
    }

    Ok(maven_release(selector, release, &versions)?)
}

fn scalar<'a>(reader: &mut Reader<&'a [u8]>) -> Result<&'a str, Failure> {
    let Event::Text(value) = reader.read_event().map_err(|_| Failure::Invalid)? else {
        return Err(Failure::Invalid);
    };
    let Cow::Borrowed(value) = value.into_inner() else {
        return Err(Failure::Invalid);
    };
    match reader.read_event() {
        Ok(Event::End(_)) => Ok(value),
        _ => Err(Failure::Invalid),
    }
}
