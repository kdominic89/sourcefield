//! Effective values together with the reason why they apply.

use serde::Serialize;

/// Why a configuration value has its current content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// Written in the configuration.
    Set,
    /// Follows from other values in the configuration.
    Derived,
    /// Built into the generator.
    Default,
}

/// One effective configuration value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EffectiveValue {
    /// Dotted position, with identifiers instead of list indexes.
    pub path: String,
    /// Compact JSON text of the value.
    pub value: String,
    /// Reason for the value.
    pub origin: Origin,
}

/// Every choice between an authored value and its replacement passes through here.
///
/// Recording at the decision keeps the report from drifting away from the actual rules.
#[derive(Debug, Default)]
pub(super) struct Recorder {
    pub(super) values: Vec<EffectiveValue>,
}

impl Recorder {
    /// Record a value that has only one possible source.
    pub(super) fn note<T: Serialize>(&mut self, path: &str, value: &T, origin: Origin) {
        // Plain configuration data has string keys and finite numbers, so encoding cannot fail.
        let value = serde_json::to_string(value).unwrap_or_default();

        self.values.push(EffectiveValue {
            path: path.to_owned(),
            value,
            origin,
        });
    }

    /// Prefer the authored value and record which of the two applies.
    pub(super) fn pick<T: Serialize>(
        &mut self,
        path: &str,
        authored: Option<T>,
        fallback: Origin,
        value: impl FnOnce() -> T,
    ) -> T {
        let (value, origin) = match authored {
            Some(value) => (value, Origin::Set),
            None => (value(), fallback),
        };

        self.note(path, &value, origin);

        value
    }

    /// Record an optional value only if it exists.
    pub(super) fn optional<T: Serialize>(
        &mut self,
        path: &str,
        authored: Option<T>,
        derived: impl FnOnce() -> Option<T>,
    ) -> Option<T> {
        let (value, origin) = match authored {
            Some(value) => (Some(value), Origin::Set),
            None => (derived(), Origin::Derived),
        };

        if let Some(value) = &value {
            self.note(path, value, origin);
        }

        value
    }
}
