//! Parse listed NuGet versions once per candidate and rank them within a package major.

use std::cmp::Ordering;

/// nuget.org limits the version field to 64 characters. Valid identifiers are ASCII.
const MAX_VERSION_BYTES: usize = 64;

/// Borrow the label while walking history so only the winner needs an owned string.
#[derive(Clone, Copy, Debug)]
pub struct ReleaseVersion<'a> {
    parts: [u32; 4],
    label: Option<&'a str>,
}

impl<'a> ReleaseVersion<'a> {
    /// Parse a NuGet observation, discarding build metadata only after validating it.
    pub fn parse(value: &'a str) -> Option<Self> {
        if value.len() > MAX_VERSION_BYTES {
            return None;
        }

        let core = match value.split_once('+') {
            Some((core, metadata)) if valid_identifiers(metadata, true) => core,
            Some(_) => return None,
            None => value,
        };

        let (numbers, label) = match core.split_once('-') {
            Some((numbers, label)) if valid_identifiers(label, false) => (numbers, Some(label)),
            Some(_) => return None,
            None => (core, None),
        };

        let mut parts = [0; 4];

        for (index, component) in numbers.split('.').enumerate() {
            if !component.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }

            *parts.get_mut(index)? = component.parse::<i32>().ok()? as u32;
        }

        let version = Self { parts, label };

        // A short prefix such as "1" can grow by up to four bytes when padded to "1.0.0".
        if core.len() > MAX_VERSION_BYTES - 4 && version.normalized().len() > MAX_VERSION_BYTES {
            return None;
        }

        Some(version)
    }

    /// Return the package major independently of the supported target frameworks.
    pub fn major(self) -> u32 {
        self.parts[0]
    }

    /// Identify a prerelease when reconciling a head with older stable evidence.
    pub(super) fn is_prerelease(self) -> bool {
        self.label.is_some()
    }

    /// Prefer stable releases across the entire major, then compare versions within each channel.
    pub fn preferred_to(self, other: Self) -> bool {
        match (self.label, other.label) {
            (None, Some(_)) => true,
            (Some(_), None) => false,
            (None, None) => self.parts > other.parts,
            (Some(left), Some(right)) => self
                .parts
                .cmp(&other.parts)
                .then_with(|| compare_labels(left, right))
                .is_gt(),
        }
    }

    /// Canonicalize equivalent case variants so they agree across a family and in replay.
    pub fn normalized(self) -> String {
        let mut value = normalized_version(self.parts);

        if let Some(label) = self.label {
            value.push('-');
            value.push_str(label);
            value.make_ascii_lowercase();
        }

        value
    }

    /// Admit only an exact canonical spelling for a captured value or a URL path segment.
    pub fn is_canonical(value: &'a str, major: u32) -> bool {
        Self::parse(value)
            .is_some_and(|version| version.major() == major && version.normalized() == value)
    }
}

/// Metadata permits numeric leading zeros. NuGet rejects them in numeric prerelease identifiers.
fn valid_identifiers(value: &str, metadata: bool) -> bool {
    value.split('.').all(|part| {
        !part.is_empty()
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && (metadata
                || part.len() == 1
                || !part.starts_with('0')
                || !part.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Match NuGet.Client's integer-first, case-insensitive comparison without allocating labels.
fn compare_labels(left: &str, right: &str) -> Ordering {
    let mut left = left.split('.');
    let mut right = right.split('.');

    loop {
        let (a, b) = match (left.next(), right.next()) {
            (Some(a), Some(b)) => (a, b),
            (Some(_), None) => return Ordering::Greater,
            (None, Some(_)) => return Ordering::Less,
            (None, None) => return Ordering::Equal,
        };

        let order = match (a.parse::<i32>(), b.parse::<i32>()) {
            (Ok(a), Ok(b)) => a.cmp(&b),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => a
                .bytes()
                .map(|b| b.to_ascii_lowercase())
                .cmp(b.bytes().map(|b| b.to_ascii_lowercase())),
        };

        if !order.is_eq() {
            return order;
        }
    }
}

/// Parse only stable NuGet components, padding omitted parts with zero.
pub fn stable_version(value: &str) -> Option<[u32; 4]> {
    let version = ReleaseVersion::parse(value)?;

    version.label.is_none().then_some(version.parts)
}

/// Format a normalized stable NuGet version, preserving nonzero fourth components.
pub fn normalized_version([major, minor, patch, revision]: [u32; 4]) -> String {
    if revision == 0 {
        format!("{major}.{minor}.{patch}")
    } else {
        format!("{major}.{minor}.{patch}.{revision}")
    }
}
