//! Selection policies for public package indexes, independent of transport and replay.

use std::collections::BTreeSet;

use pep440_rs::{Version as Python, VersionSpecifier};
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
        Provider::PyPi => channel || python_public_release(selector),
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
                // Historical indexes can include downstream builds and labels
                // predating PEP 440. Neither competes with public releases.
                let Some(key) = python(version) else {
                    continue;
                };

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
                // Old manifests include unrevisioned keys such as "git" and "3.1.1".
                // A public rock needs its own revision. Never infer one from a sibling.
                let Some((parts, revision, dev)) = rock(version) else {
                    continue;
                };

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
    Rock(RockParts, u64),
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

/// Trailing zeroes are removed when parsing to give equal versions one representation.
#[derive(Debug, Eq, PartialEq)]
struct RockParts(Vec<i128>);

impl Ord for RockParts {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // LuaRocks compares absent components as zero, above a negative RC
        // and below a positive patch. Vec ordering gets the RC case wrong.
        let len = self.0.len().max(other.0.len());
        (0..len)
            .map(|index| self.0.get(index).copied().unwrap_or_default())
            .cmp((0..len).map(|index| other.0.get(index).copied().unwrap_or_default()))
    }
}

impl PartialOrd for RockParts {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Compare LuaRocks components without losing precision to floating point arithmetic.
fn rock(version: &str) -> Option<(RockParts, u64, bool)> {
    // LuaRocks adds a numeric suffix at 1/100000 and a letter at 1/1000 of a
    // component. A shared denominator keeps both below a whole patch number.
    const SCALE: i128 = 100_000;

    let (mut text, revision) = version.rsplit_once('-')?;
    let revision = revision.parse().ok()?;
    let mut parts = Vec::new();
    let mut dev = false;
    let mut label = None;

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
            parts.push(label.take().map_or(value * SCALE, |base| base + value));
        } else {
            // Only a number advances the component index. A later label replaces
            // an earlier one in the same slot, even across a separator.
            dev |= ["dev", "scm", "cvs", "git"]
                .iter()
                .any(|marker| token.eq_ignore_ascii_case(marker));

            label = Some(match token {
                "rc" => -1_000 * SCALE,
                "pre" => -10_000 * SCALE,
                "beta" => -100_000 * SCALE,
                "alpha" => -1_000_000 * SCALE,
                _ => i128::from(token.as_bytes()[0]) * (SCALE / 1_000),
            });
        }

        text = text[size..].trim_start_matches(['.', '-', '_']);
    }

    parts.extend(label);

    if parts.is_empty() {
        return None;
    }

    // Missing components compare as zero. Strip only trailing zeroes instead
    // of reserving 128 integers for every version in the manifest.
    while parts.last() == Some(&0) {
        parts.pop();
    }

    Some((RockParts(parts), revision, dev))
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
    let gopkg = name.starts_with("gopkg.in/");
    let suffix = if gopkg {
        let part = last.rsplit_once(".v").ok_or(Invalid)?.1;

        Some(part.strip_suffix("-unstable").unwrap_or(part))
    } else {
        last.strip_prefix('v')
            .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
    };

    // Go's CheckPathMajor accepts the old v0.0.0 pseudo-version encoding
    // for gopkg.in .v1 only. Do not admit ordinary v0 tags or arbitrary RCs.
    let historical = gopkg
        && suffix == Some("1")
        && version.starts_with("v0.0.0-")
        && version.len() == "v0.0.0-".len() + 14 + 1 + 12
        && go_pseudo_version(version);

    match suffix {
        Some(part) if !historical && (part != major.to_string() || (major < 2 && !gopkg)) => {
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

/// Go compares retract bounds by SemVer precedence alone. They can span
/// multiple path majors or include build metadata that a pin cannot use.
fn retraction_bound(value: &str) -> Option<Semantic> {
    let raw = value.strip_prefix('v')?;

    if let Some(version) = semantic(raw) {
        return Some(version);
    }

    // Go also permits vN and vN.M, without suffixes, as shorthand.
    let number = |part: &str| {
        if (part.len() > 1 && part.starts_with('0')) || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }

        part.parse::<u64>().ok()
    };

    let (major, minor) = raw.split_once('.').unwrap_or((raw, "0"));

    Some(Semantic::new(number(major)?, number(minor)?, 0))
}

/// Sorted, disjoint intervals shared by compatibility and version selection.
struct Retractions(Vec<(Option<Semantic>, Semantic)>);

impl Retractions {
    fn parse(ranges: &[(String, String)]) -> Self {
        let mut intervals = Vec::with_capacity(ranges.len());

        for (lo, hi) in ranges {
            // Go orders an invalid version below every valid version. An
            // invalid upper bound never matches. A bad lower token leaves
            // the interval open below, including the earliest prerelease.
            let Some(end) = retraction_bound(hi) else {
                continue;
            };

            let start = retraction_bound(lo);

            if start.as_ref().is_none_or(|bound| bound <= &end) {
                intervals.push((start, end));
            }
        }

        intervals.sort_unstable();

        // Merge in place so overlapping intervals cannot force a scan per tag.
        intervals.dedup_by(|(start, end), (_, previous_end)| {
            if start.as_ref().is_some_and(|lower| lower > previous_end) {
                return false;
            }

            if *end > *previous_end {
                std::mem::swap(end, previous_end);
            }

            true
        });

        Self(intervals)
    }

    fn contains(&self, key: &Semantic) -> bool {
        let index = self.0.partition_point(|(_, end)| end < key);

        self.0
            .get(index)
            .is_some_and(|(lo, _)| lo.as_ref().is_none_or(|lower| lower <= key))
    }
}

/// Find the highest allowed compatible tag for Go's module transition check.
/// SemVer precedence alone applies here, before stable releases are preferred.
pub fn go_compatibility_probe<'a>(
    name: &str,
    versions: &'a [String],
    ranges: &[(String, String)],
) -> Result<Option<&'a str>, PackageError> {
    let retracted = Retractions::parse(ranges);
    let mut best = None;
    let mut legacy = BTreeSet::new();

    for version in versions {
        let key = go_version(name, version)?;

        if version.ends_with("+incompatible") {
            // These tags may be excluded before select_go can validate them.
            if !legacy.insert(version) {
                return Err(Invalid);
            }

            continue;
        }

        if !retracted.contains(&key) && best.as_ref().is_none_or(|(prior, _)| key > *prior) {
            best = Some((key, version.as_str()));
        }
    }

    Ok(best.map(|(_, version)| version))
}

/// Rank compatibility-filtered Go tags and explicit pseudo-versions against
/// inclusive retraction intervals. Never substitute an absent ordinary tag.
pub fn select_go<'a>(
    name: &str,
    selector: &'a str,
    versions: &'a [String],
    ranges: &[(String, String)],
) -> Result<&'a str, PackageError> {
    let retracted = Retractions::parse(ranges);
    let mut candidates = Vec::with_capacity(versions.len());
    let pin = (go_pseudo_version(selector) && !versions.iter().any(|v| v == selector))
        .then_some(selector);

    for version in versions.iter().map(String::as_str).chain(pin) {
        let withdrawn = !ranges.is_empty() && retracted.contains(&go_version(name, version)?);
        candidates.push(Candidate::new(version, withdrawn));
    }

    select(Provider::GoModules, name, selector, candidates)
}

/// Identify a Go pseudo-version independently of module path and release selection.
/// A pinned revision can be absent from the proxy's tag list.
pub fn go_pseudo_version(value: &str) -> bool {
    let raw = value.strip_suffix("+incompatible").unwrap_or(value);
    let Some((head, commit)) = raw.rsplit_once('-') else {
        return false;
    };

    let Some((base, suffix)) = head.split_once('-') else {
        return false;
    };

    // Go uses vX.0.0 before the first tag, then a zero component ahead
    // of the timestamp. A normal prerelease with a date is still a tag.
    let stamp = match suffix.rsplit_once('.') {
        Some(("0", stamp)) => stamp,
        Some((pre, stamp)) if pre.ends_with(".0") => stamp,
        None if base.ends_with(".0.0") => suffix,
        _ => return false,
    };

    stamp.len() == 14
        && stamp.bytes().all(|b| b.is_ascii_digit())
        && !commit.is_empty()
        && commit.bytes().all(|b| b.is_ascii_alphanumeric())
        && raw
            .strip_prefix('v')
            .is_some_and(|number| Semantic::parse(number).is_ok())
}

fn python(value: &str) -> Option<Python> {
    // Public PyPI releases cannot carry downstream local build labels.
    value
        .parse::<Python>()
        .ok()
        .filter(|version| !version.is_local())
}

/// Check a public PyPI release spelling without admitting channel selectors.
pub fn python_public_release(value: &str) -> bool {
    safe(value) && python(value).is_some()
}

/// Return the normalized key for a public PEP 440 post release.
/// Keep the original index spelling for the final link and exact-version display.
pub fn python_post_release(value: &str) -> Option<String> {
    if !safe(value) || value.bytes().all(|c| c.is_ascii_digit() || c == b'.') {
        return None;
    }

    let version = python(value)?;
    version.post()?;

    Some(version.to_string())
}

/// Check interpreter wheel tags and valid Requires-Python constraints for the target.
/// Malformed metadata does not invalidate a release or relax a wheel tag.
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

    // Like packaging, skip empty clauses but preserve the remaining constraints.
    // Do not stop at a mismatch: pip ignores the whole field if any clause is invalid.
    let mut compatible = true;

    for clause in requires.unwrap_or_default().split(',').map(str::trim) {
        if clause.is_empty() {
            continue;
        }

        let Ok(bound) = clause.parse::<VersionSpecifier>() else {
            return Ok(true);
        };

        compatible &= bound.contains(&interpreter);
    }

    Ok(compatible)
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
    fn rock_letter_suffixes_rank_below_numeric_components() {
        // Arrange
        let versions = ["1.0b-1", "1.0.5-1"].map(|v| Candidate::new(v, false));

        // Act
        let selected = select(LuaRocks, "owner/kit", "latest", versions);

        // Assert
        assert_eq!(selected, Ok("1.0.5-1"));
    }

    #[test]
    fn rock_tokens_use_the_original_fractional_scales() {
        // Arrange
        let versions = [
            "1.0rc1-1", "1.0-1", "1.0B-1", "1.0a99-1", "1.0b-1", "1.0b1-1", "1.0b1-2", "1.0.1-1",
        ];

        // Act
        let ranks = versions.map(|v| rock(v).unwrap());

        // Assert
        assert!(ranks.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn adjacent_rock_labels_share_one_slot_before_the_number() {
        // Arrange
        let versions = ["1.0a.b2-1", "1.0b2-1"];

        // Act
        let ranks = versions.map(|v| rock(v).unwrap());

        // Assert
        assert_eq!(ranks[0], ranks[1]);
    }

    #[test]
    fn semver_numeric_prerelease_labels_can_exceed_u64() {
        let version = "1.0.0-rc.123456789012345678901234567890";
        let releases = [Candidate::new(version, false)];

        let selected = select(CratesIo, "kit", "prerelease", releases);

        assert_eq!(selected, Ok(version));
    }

    #[test]
    fn python_enforces_valid_clauses_even_with_empty_entries() {
        let cases = [
            ("~=3.10, !=3.10.*, <4", true),
            (">=3.13,", false),
            (", >=3.9, ,!=3.12.*,,", false),
            (" , , ", true),
        ];

        for (requirement, expected) in cases {
            let result = python_compatible(Some("3.12"), Some(requirement), None);

            assert_eq!(result, Ok(expected), "{requirement}");
        }
    }

    #[test]
    fn python_ignores_the_entire_invalid_requirement_in_any_order() {
        let cases = [">=3.6.*", ">= '2.7'", ">=3.13, <=3.*", "<=3.*, >=3.13"];

        for requirement in cases {
            let result = python_compatible(Some("3.12"), Some(requirement), None);

            assert_eq!(result, Ok(true), "{requirement}");
        }
    }

    #[test]
    fn python_invalid_metadata_cannot_override_a_wheel_tag() {
        let requirement = ">=3.6.*";

        let result = python_compatible(Some("3.12"), Some(requirement), Some("cp311"));

        assert_eq!(result, Ok(false));
    }

    #[test]
    fn python_invalid_metadata_cannot_make_an_invalid_target_valid() {
        let target = "broken";

        let result = python_compatible(Some(target), Some(">=3.6.*"), None);

        assert_eq!(result, Err(Invalid));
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
    fn python_local_builds_do_not_compete_with_public_releases() {
        // Arrange
        let versions = ["2.0", "15.3.0+fix"].map(|v| Candidate::new(v, false));

        // Act
        let winner = select(PyPi, "example", "latest", versions);

        // Assert
        assert_eq!(winner, Ok("2.0"));
    }

    #[test]
    fn python_local_builds_cannot_satisfy_an_exact_public_pin() {
        // Arrange
        let versions = [Candidate::new("2.0+fix", false)];

        // Act
        let winner = select(PyPi, "example", "2.0", versions);

        // Assert
        assert_eq!(winner, Err(PackageError::Missing));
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
    fn go_pseudo_versions_cover_each_go_revision_form() {
        let pins = [
            "v1.0.0-20240101010203-0123456789ab",
            "v1.2.4-0.20240101010203-0123456789ab",
            "v2.3.4-rc.1.0.20240101010203-0123456789ab+incompatible",
        ];

        let matched = pins.map(go_pseudo_version);

        assert_eq!(matched, [true; 3]);
    }

    #[test]
    fn go_date_like_prereleases_still_require_a_listed_tag() {
        let tags = [
            "v1.2.3-20240101010203-0123456789ab",
            "v1.2.3-rc-0.20240101010203-0123456789ab",
            "v1.2.3-rc.20240101010203-0123456789ab",
            "v1.2.3-0.20240101-0123456789ab",
        ];

        let matched = tags.map(go_pseudo_version);

        assert_eq!(matched, [false; 4]);
    }

    #[test]
    fn go_accepts_historical_gopkg_v1_pseudo_versions() {
        let pin = "v0.0.0-20161208181325-20d25e280405";

        let accepted = valid_selector(GoModules, "gopkg.in/check.v1", pin, None);

        assert!(accepted);
    }

    #[test]
    fn go_limits_the_gopkg_exception_to_the_original_path_and_pseudo_format() {
        let cases = [
            ("gopkg.in/check.v1", "v0.0.0"),
            ("gopkg.in/check.v1", "v0.0.0-rc.1"),
            ("gopkg.in/check.v1", "v0.0.0-rc.20201130134442-10cb98267c6c"),
            ("gopkg.in/check.v2", "v0.0.0-20201130134442-10cb98267c6c"),
            ("example.com/check/v2", "v0.0.0-20201130134442-10cb98267c6c"),
        ];

        for (name, pin) in cases {
            let accepted = valid_selector(GoModules, name, pin, None);

            assert!(!accepted, "{name} {pin}");
        }
    }

    #[test]
    fn go_retraction_bounds_use_semantic_precedence_across_majors() {
        let releases = ["v1.0.0".into(), "v2.0.0+incompatible".into()];
        let ranges = [("v1.2".into(), "v2.0.0+build.5".into())];

        let selected = select_go("example.org/demo", "latest", &releases, &ranges);

        assert_eq!(selected, Ok("v1.0.0"));
    }

    #[test]
    fn go_ignores_single_retractions_with_invalid_versions() {
        let versions = ["v1.0.0".into()];
        let invalid = [
            "1.0.0",
            "v01",
            "v1.02",
            "v1.",
            "v1.0-rc",
            "v1.0.0+",
            "v1.0.0junk",
        ];

        let results = invalid.map(|bound| {
            let ranges = [(bound.to_owned(), bound.to_owned())];

            select_go("example.org/demo", "latest", &versions, &ranges)
        });

        assert_eq!(results, [Ok("v1.0.0"); 7]);
    }

    #[test]
    fn go_invalid_lower_bound_precedes_every_valid_version() {
        let versions = ["v0.0.0-0", "v1.0.0", "v1.1.0"].map(String::from);
        let ranges = [("unknown".into(), "v1.0.0".into())];

        let results = versions
            .each_ref()
            .map(|pin| select_go("example.org/demo", pin, &versions, &ranges));

        assert_eq!(
            results,
            [
                Err(PackageError::Withdrawn),
                Err(PackageError::Withdrawn),
                Ok("v1.1.0")
            ]
        );
    }

    #[test]
    fn go_metadata_in_retraction_bounds_does_not_relax_pin_grammar() {
        let pin = "v0.0.7+incompatible";

        let accepted = valid_selector(GoModules, "example.org/demo", pin, None);

        assert!(!accepted);
    }

    #[test]
    fn go_merges_overlapping_retractions_before_choosing_the_compatibility_probe() {
        let versions = [
            "v1.0.0",
            "v1.1.0",
            "v1.4.0",
            "v1.8.0",
            "v2.0.0+incompatible",
        ]
        .map(String::from);

        let ranges = [
            ("v1.3.0".into(), "v1.8.0".into()),
            ("v1.2.0".into(), "v1.3.0".into()),
            ("v1.1.0".into(), "v1.4.0".into()),
        ];

        let selected = go_compatibility_probe("example.com/kit", &versions, &ranges);

        assert_eq!(selected, Ok(Some("v1.0.0")));
    }

    #[test]
    fn go_ignores_reversed_legacy_retractions() {
        let versions = ["v1.0.0", "v2.0.0+incompatible"].map(String::from);
        let ranges = [("v2.1.0+incompatible".into(), "v2.0.0+incompatible".into())];

        let selected = go_compatibility_probe("example.com/kit", &versions, &ranges);

        assert_eq!(selected, Ok(Some("v1.0.0")));
    }

    #[test]
    fn go_never_hides_duplicate_legacy_tags_behind_a_compatibility_filter() {
        let versions = ["v2.0.0+incompatible", "v1.0.0", "v2.0.0+incompatible"].map(String::from);

        let selected = go_compatibility_probe("example.com/kit", &versions, &[]);

        assert_eq!(selected, Err(Invalid));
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
