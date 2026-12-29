//! Selection policies for public package indexes, independent of transport and replay.

use std::collections::BTreeSet;

use pep440_rs::{Version as Python, VersionSpecifiers};
use semver::Version as Semantic;

use crate::Provider;

/// A decoded release. Version spelling is preserved for links and exact requests.
#[derive(Clone, Copy, Debug)]
pub struct Candidate<'a> {
    /// Public release identifier.
    pub version: &'a str,
    /// Provider reports that the release cannot be advertised as current.
    pub withdrawn: bool,
    /// Composer's normalized version after expanding deltas.
    pub normalized: Option<&'a str>,
}

impl<'a> Candidate<'a> {
    /// Construct a release without a separate ordering key.
    pub fn new(version: &'a str, withdrawn: bool) -> Self {
        Self {
            version,
            withdrawn,
            normalized: None,
        }
    }
}

/// Conclusive selection outcomes never qualify for transient fallback.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PackageError {
    /// The representation conflicts with the expected format or identity.
    Invalid,
    /// No available release matches the request.
    Missing,
    /// The matching releases were withdrawn, yanked, retired or retracted.
    Withdrawn,
}

use PackageError::Invalid;

fn safe(value: &str) -> bool {
    !matches!(value, "" | "." | "..")
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.+~!".contains(&b))
}

/// Admit selector and target syntax before creating network work.
pub fn valid_selector(
    provider: Provider,
    name: &str,
    selector: &str,
    target: Option<&str>,
) -> bool {
    let target_ok = match provider {
        Provider::PyPi => target.is_none_or(|value| {
            let parts: Vec<_> = value.split('.').collect();
            (2..=3).contains(&parts.len()) && parts.iter().all(|p| p.parse::<u16>().is_ok())
        }),
        Provider::LuaRocks => matches!(target, None | Some("5.1" | "5.2" | "5.3" | "5.4")),
        Provider::MavenCentral => target.is_none_or(|value| {
            value.split(':').count() <= 2
                && value.split(':').all(|field| {
                    safe(field)
                        && field
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                })
        }),
        _ => target.is_none(),
    };
    if !target_ok || !safe(selector) {
        return false;
    }
    let automatic = selector == "latest";
    let channel = automatic || selector == "prerelease";
    match provider {
        Provider::CratesIo | Provider::Hex => channel || semantic(selector).is_some(),
        Provider::GoModules => channel || go_version(name, selector).is_ok(),
        Provider::PyPi => channel || python(selector).is_some(),
        Provider::Packagist => channel || !development(selector),
        Provider::LuaRocks => automatic || rock(selector).is_some_and(|(_, _, dev)| !dev),
        Provider::Opam | Provider::MavenCentral => selector != "prerelease",
        _ => false,
    }
}

/// Choose from decoded, identity-checked records. Exact selectors never float to another version.
pub fn select<'a>(
    provider: Provider,
    name: &str,
    selector: &str,
    releases: impl IntoIterator<Item = Candidate<'a>>,
) -> Result<&'a str, PackageError> {
    let mut seen = BTreeSet::new();
    let mut winner = None;
    let mut absent = PackageError::Missing;
    for release in releases {
        let version = release.version;
        if !safe(version) || !seen.insert(version) {
            return Err(Invalid);
        }
        let (pre, rank) = match provider {
            Provider::CratesIo | Provider::Hex => {
                let key = semantic(version).ok_or(Invalid)?;
                (!key.pre.is_empty(), Rank::Semantic(key))
            }
            Provider::GoModules => {
                let key = go_version(name, version)?;
                (!key.pre.is_empty(), Rank::Semantic(key))
            }
            Provider::PyPi => {
                let key = python(version).ok_or(Invalid)?;
                (key.any_prerelease(), Rank::Python(key))
            }
            Provider::Packagist => {
                let normalized = release.normalized.ok_or(Invalid)?;
                if development(version) || development(normalized) {
                    continue;
                }
                let key = composer(normalized).ok_or(Invalid)?;
                let tag = version.strip_prefix(['v', 'V']).unwrap_or(version);
                let tag = tag.split_once('+').map_or(tag, |(value, _)| value);
                if composer(tag).as_ref() != Some(&key) {
                    return Err(Invalid);
                }
                (key.1 < 4, Rank::Composer(key))
            }
            Provider::LuaRocks => {
                let (parts, revision, dev) = rock(version).ok_or(Invalid)?;
                if dev {
                    continue;
                }
                (false, Rank::Rock(parts, revision))
            }
            Provider::Opam => (false, Rank::Opam(opam(version))),
            _ => return Err(Invalid),
        };

        let matches = match selector {
            "latest" => !pre || provider == Provider::GoModules,
            "prerelease" => pre,
            exact => exact == version,
        };
        if !matches {
            continue;
        }
        if release.withdrawn {
            absent = PackageError::Withdrawn;
            continue;
        }
        // Go consults the highest stable tag first, falling back to prereleases only
        // when there are no stable tags. Tie breaks are independent of response order.
        let candidate = (!pre, rank, version);
        if winner.as_ref().is_none_or(|prior| candidate > *prior) {
            winner = Some(candidate);
        }
    }
    winner.map(|(_, _, version)| version).ok_or(absent)
}

#[derive(Eq, PartialEq, Ord, PartialOrd)]
enum Rank {
    Semantic(Semantic),
    Python(Python),
    Composer(Composer),
    Rock(Vec<i128>, u64),
    Opam(Vec<u16>),
}

fn development(value: &str) -> bool {
    value.starts_with("dev-") || value.ends_with("-dev")
}

type Composer = ([u64; 4], u8, Vec<u64>);

fn composer(value: &str) -> Option<Composer> {
    let split = value
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(value.len());
    let main = value[..split].trim_end_matches('.');
    let suffix = value[split..].trim_start_matches(['-', '_']);
    let mut parts = [0; 4];
    for (i, part) in main.split('.').enumerate() {
        *parts.get_mut(i)? = part.parse().ok()?;
    }
    let end = suffix
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(suffix.len());
    let stability = match suffix[..end].to_ascii_lowercase().as_str() {
        "alpha" | "a" => 1,
        "beta" | "b" => 2,
        "rc" => 3,
        "stable" | "" => 4,
        "patch" | "pl" | "p" => 5,
        _ => return None,
    };
    let mut index = Vec::new();
    for token in suffix[end..]
        .split(['.', '-', '_'])
        .filter(|v| !v.is_empty())
    {
        index.push(token.parse().ok()?);
    }
    Some((parts, stability, index))
}

// Encode numeric runs by significant length before digits. The explicit terminator sorts
// after a tilde but before ordinary characters, including when a string is a prefix.
fn opam(value: &str) -> Vec<u16> {
    let mut bytes = value.as_bytes();
    let mut order = Vec::new();
    while let Some(&first) = bytes.first() {
        if first.is_ascii_digit() {
            let n = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
            let digits = &bytes[..n];
            let nz = digits.iter().take_while(|&&b| b == b'0').count();
            order.push(2 + (n - nz) as u16);
            order.extend(digits[nz..].iter().map(|b| u16::from(*b)));
            bytes = &bytes[n..];
        } else {
            order.push(match first {
                b'~' => 0,
                letter if letter.is_ascii_alphabetic() => 200 + u16::from(letter),
                other => 400 + u16::from(other),
            });
            bytes = &bytes[1..];
        }
    }
    order.push(1);
    order
}

fn rock(version: &str) -> Option<(Vec<i128>, u64, bool)> {
    let (mut text, revision) = version.rsplit_once('-')?;
    let revision = revision.parse().ok()?;
    let mut parts = Vec::new();
    let mut dev = false;
    let mut label = false;
    while !text.is_empty() {
        let number = text.as_bytes()[0].is_ascii_digit();
        let size = text
            .bytes()
            .take_while(|b| {
                if number {
                    b.is_ascii_digit()
                } else {
                    b.is_ascii_alphabetic()
                }
            })
            .count();
        if size == 0 {
            return None;
        }
        let token = &text[..size];
        if number {
            let value = i128::from(token.parse::<u64>().ok()?);
            if label {
                *parts.last_mut()? += value;
            } else {
                parts.push(value * 100_000);
            }
            label = false;
        } else {
            let delta = match token.to_ascii_lowercase().as_str() {
                "dev" | "scm" | "cvs" | "git" => {
                    dev = true;
                    0
                }
                "rc" => -1000,
                "pre" => -10000,
                "beta" => -100000,
                "alpha" => -1000000,
                _ => i128::from(token.as_bytes()[0]),
            };
            parts.push(delta * 100_000);
            label = true;
        }
        text = text[size..].trim_start_matches(['.', '-', '_']);
    }
    if parts.is_empty() {
        return None;
    }
    parts.resize(128, 0);
    Some((parts, revision, dev))
}

fn semantic(value: &str) -> Option<Semantic> {
    let mut version = Semantic::parse(value).ok()?;
    // Build metadata is preserved in the display spelling but has no SemVer precedence.
    version.build = semver::BuildMetadata::EMPTY;
    Some(version)
}

fn go_version(name: &str, version: &str) -> Result<Semantic, PackageError> {
    let raw = version.strip_prefix('v').ok_or(Invalid)?;
    let key = semantic(raw).ok_or(Invalid)?;
    let major = key.major;
    let last = name.rsplit('/').next().ok_or(Invalid)?;
    let suffix = if name.starts_with("gopkg.in/") {
        Some(last.rsplit_once(".v").ok_or(Invalid)?.1)
    } else {
        last.strip_prefix('v')
            .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
    };
    match suffix {
        Some(part)
            if part != major.to_string() || (major < 2 && !name.starts_with("gopkg.in/")) =>
        {
            return Err(Invalid);
        }
        None if major > 1 && !raw.ends_with("+incompatible") => return Err(Invalid),
        _ => (),
    }
    if raw.contains('+') && (!raw.ends_with("+incompatible") || suffix.is_some() || major < 2) {
        return Err(Invalid);
    }
    Ok(key)
}

/// Resolve listed Go tags and explicit pseudo-versions against the head's
/// inclusive retraction intervals. Never substitute an absent ordinary tag.
pub fn select_go<'a>(
    name: &str,
    selector: &'a str,
    versions: &'a [String],
    ranges: &[(String, String)],
) -> Result<&'a str, PackageError> {
    let mut intervals = Vec::new();
    for (lo, hi) in ranges {
        let start = go_version(name, lo)?;
        let end = go_version(name, hi)?;
        if end < start {
            return Err(Invalid);
        }
        intervals.push((start, end));
    }
    intervals.sort_unstable();
    // Merge once so hostile, overlapping intervals cannot force a scan per tag.
    let mut merged: Vec<(Semantic, Semantic)> = Vec::new();
    for (lo, hi) in intervals {
        if let Some((_, end)) = merged.last_mut()
            && lo <= *end
        {
            if hi > *end {
                *end = hi;
            }
        } else {
            merged.push((lo, hi));
        }
    }

    let mut candidates = Vec::new();
    let pin = pseudo(selector).then_some(selector);
    for version in versions.iter().map(String::as_str).chain(pin) {
        let key = go_version(name, version)?;
        let index = merged.partition_point(|(_, end)| *end < key);
        let withdrawn = merged.get(index).is_some_and(|(lo, _)| *lo <= key);
        candidates.push(Candidate::new(version, withdrawn));
    }
    select(Provider::GoModules, name, selector, candidates)
}

fn pseudo(value: &str) -> bool {
    let raw = value.strip_suffix("+incompatible").unwrap_or(value);
    let Some((head, commit)) = raw.rsplit_once('-') else {
        return false;
    };
    let Some((_, stamp)) = head.rsplit_once(['-', '.']) else {
        return false;
    };
    stamp.len() == 14
        && stamp.bytes().all(|b| b.is_ascii_digit())
        && commit.len() == 12
        && commit.bytes().all(|b| b.is_ascii_hexdigit())
}

fn python(value: &str) -> Option<Python> {
    // Public PyPI releases cannot carry downstream local build labels.
    value
        .parse::<Python>()
        .ok()
        .filter(|version| !version.is_local())
}

/// Check an optional interpreter version against Requires-Python and interpreter wheel tags.
pub fn python_compatible(
    target: Option<&str>,
    requires: Option<&str>,
    wheel_tags: Option<&str>,
) -> Result<bool, PackageError> {
    let Some(target) = target else {
        return Ok(true);
    };
    let interpreter = python(target).ok_or(Invalid)?;
    let [major, minor, ..] = interpreter.release() else {
        return Err(Invalid);
    };
    if let Some(tags) = wheel_tags {
        let version = format!("{major}{minor}");
        if !tags.split('.').any(|tag| {
            let code = tag.trim_start_matches(|c: char| c.is_ascii_alphabetic());
            code == major.to_string() || code == version
        }) {
            return Ok(false);
        }
    }

    let bounds = requires
        .unwrap_or_default()
        .parse::<VersionSpecifiers>()
        .map_err(|_| Invalid)?;
    Ok(bounds.contains(&interpreter))
}

/// Maven's declared release can differ from latest. Exact versions must be present too.
pub fn maven_release<'a>(
    selector: &'a str,
    release: Option<&'a str>,
    versions: &[&str],
) -> Result<&'a str, PackageError> {
    if versions.iter().any(|v| !safe(v)) || release.is_some_and(|v| !versions.contains(&v)) {
        return Err(Invalid);
    }
    match selector {
        "latest" => release.ok_or(PackageError::Missing),
        exact if versions.contains(&exact) => Ok(exact),
        _ => Err(PackageError::Missing),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Provider::*;

    #[test]
    fn semver_numeric_prerelease_labels_can_exceed_u64() {
        let version = "1.0.0-rc.123456789012345678901234567890";
        let releases = [Candidate::new(version, false)];

        let selected = select(CratesIo, "kit", "prerelease", releases);

        assert_eq!(selected, Ok(version));
    }

    #[test]
    fn python_rejects_malformed_and_accepts_compound_specifiers() {
        let cases = [
            ("~=3.10, !=3.10.*, <4", Ok(true)),
            (">=3.12", Ok(false)),
            (">=3.8, <=3.*", Err(Invalid)),
        ];

        for (requirement, expected) in cases {
            let result = python_compatible(Some("3.11"), Some(requirement), None);

            assert_eq!(result, expected);
        }
    }

    #[test]
    fn semver_precedence_respects_numeric_labels() {
        let releases = ["1.0.0-rc.2", "1.0.0-rc.10", "0.9.9"].map(|v| Candidate::new(v, false));

        let winner = select(CratesIo, "kit", "prerelease", releases);

        assert_eq!(winner, Ok("1.0.0-rc.10"));
    }

    #[test]
    fn semver_rejects_malformed_and_duplicate_versions() {
        for versions in [
            ["1.0.0", "1.0.0"],
            ["1.0.0", "1.00.1"],
            ["1.0.0", "1.1.0-01"],
        ] {
            let candidates = versions.map(|v| Candidate::new(v, false));

            let result = select(Hex, "kit", "latest", candidates);

            assert_eq!(result, Err(Invalid));
        }
    }

    #[test]
    fn python_prerelease_stages_and_epochs_follow_pep440() {
        let sequence = [
            "1.0.dev1",
            "1.0a1",
            "1.0b1",
            "1.0rc1",
            "1.0",
            "1.0.post1.dev2",
            "1.0.post1",
            "1.10",
            "1!0.1",
        ];

        let sorted = sequence.map(|v| python(v).unwrap());

        assert!(sorted.is_sorted());
    }

    #[test]
    fn python_interpreter_bounds_exclude_incompatible_wheel_tags() {
        let cases = [("cp310", false), ("cp311", true), ("py2.py3", true)];

        for (tag, expected) in cases {
            let result = python_compatible(Some("3.11"), Some("~=3.10,!=3.10.*"), Some(tag));

            assert_eq!(result, Ok(expected));
        }
    }

    #[test]
    fn package_targets_and_selectors_are_provider_local() {
        for (kind, selector, target) in [
            (GoModules, "v1.0.0", None),
            (CratesIo, "latest", Some("3.11")),
            (MavenCentral, "latest", Some("jar:../config")),
            (Opam, "../kit", None),
            (Packagist, "dev-main", None),
            (LuaRocks, "scm-1", None),
            (LuaRocks, "latest", Some("5.1/../dev")),
        ] {
            let accepted = valid_selector(kind, "example.com/kit/v2", selector, target);

            assert!(!accepted);
        }
    }

    #[test]
    fn opam_uses_arbitrary_length_decimal_runs_and_tilde_order() {
        let versions = [
            "1.0~rc1",
            "1.0",
            "1.9",
            "1.10",
            "1.12345678901234567890123456789",
        ];

        let order = versions.map(opam);

        assert!(order.is_sorted());
    }

    #[test]
    fn go_does_not_invent_publication_for_an_unlisted_ordinary_tag() {
        let versions = ["v1.0.0".to_owned()];

        let selected = select_go("example.com/kit", "v1.1.0", &versions, &[]);

        assert_eq!(selected, Err(PackageError::Missing));
    }

    #[test]
    fn composer_rejects_mismatched_compressed_tag_and_normalized_version() {
        let releases = [Candidate {
            normalized: Some("1.0.0.0"),
            ..Candidate::new("2.0.0-beta", false)
        }];

        let result = select(Packagist, "lab/kit", "latest", releases);

        assert_eq!(result, Err(Invalid));
    }
}
