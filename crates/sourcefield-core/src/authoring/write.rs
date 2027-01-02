//! Writer for the configuration format that people edit.
//!
//! It leaves out every value that the reader derives or assumes anyway, so the result is as short
//! as a file written by hand.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde::Serialize;

use super::IconFiles;
use crate::{ConfigError, ConnectionControls, IconCatalog, ValidationError};

mod entries;
mod organization;
mod profile;
mod technologies;

pub(super) use organization::{local, write_organization};
pub(super) use profile::{ProfileContent, write_profile};

/// One configuration file with the icon files that belong beside it.
#[derive(Debug, Clone, Default)]
pub struct AuthoredFiles {
    /// Content of the TOML file.
    pub text: String,
    /// SVG files by their name below the icon directory, without the extension.
    pub icons: BTreeMap<String, String>,
}

impl IconFiles for AuthoredFiles {
    fn read(&self, name: &str) -> std::io::Result<Option<String>> {
        Ok(self.icons.get(name).cloned())
    }
}

/// How text appears in the file.
#[derive(Debug, Clone, Copy)]
pub(super) struct Spelling {
    /// Escape everything outside ASCII, like the file that the content comes from.
    pub(super) ascii: bool,
}

/// Lines of the file that is being written.
struct Document {
    text: String,
    spelling: Spelling,
}

impl Document {
    fn new(spelling: Spelling) -> Self {
        Self {
            text: format!("schema_version = {}\n", super::AUTHORING_SCHEMA_VERSION),
            spelling,
        }
    }

    /// Start a table or an entry of an array of tables.
    fn header(&mut self, header: &str) {
        self.line("");
        self.line(header);
    }

    fn line(&mut self, line: &str) {
        self.text += line;
        self.text.push('\n');
    }

    /// Write one setting whose value is already spelled.
    fn raw(&mut self, name: &str, value: &str) {
        self.line(&format!("{name} = {value}"));
    }

    fn set<T: Serialize + ?Sized>(&mut self, name: &str, value: &T) {
        let value = self.spelling.value(value);

        self.raw(name, &value);
    }

    /// Write a value only when the reader would choose another one.
    fn differs<T: Serialize + PartialEq + ?Sized>(&mut self, name: &str, value: &T, assumed: &T) {
        if value != assumed {
            self.set(name, value);
        }
    }

    fn optional<T: Serialize>(&mut self, name: &str, value: Option<&T>) {
        if let Some(value) = value {
            self.set(name, value);
        }
    }

    fn filled(&mut self, name: &str, values: &[String]) {
        if !values.is_empty() {
            self.set(name, values);
        }
    }

    /// Write a list with one entry per line.
    fn list(&mut self, name: &str, items: &[String]) {
        if items.is_empty() {
            return;
        }

        self.line(&format!("{name} = ["));

        for item in items {
            self.line(&format!("  {item},"));
        }

        self.line("]");
    }
}

impl Spelling {
    fn value<T: Serialize + ?Sized>(self, value: &T) -> String {
        // Configuration data has string keys and finite numbers, so encoding cannot fail.
        let value = serde_json::to_value(value).unwrap_or_default();

        self.json(&value)
    }

    fn json(self, value: &serde_json::Value) -> String {
        match value {
            serde_json::Value::String(text) => self.text(text),
            serde_json::Value::Array(items) => {
                let items: Vec<_> = items.iter().map(|item| self.json(item)).collect();

                format!("[{}]", items.join(", "))
            }
            serde_json::Value::Object(fields) => {
                let mut entry = Inline::new(self);

                for (name, value) in fields {
                    if !value.is_null() {
                        entry.raw(name, self.json(value));
                    }
                }

                entry.finish()
            }
            other => other.to_string(),
        }
    }

    /// Quote text on a single line.
    fn text(self, text: &str) -> String {
        let mut result = String::with_capacity(text.len() + 2);
        result.push('"');

        for c in text.chars() {
            match c {
                '"' => result.push_str("\\\""),
                '\\' => result.push_str("\\\\"),
                '\n' => result.push_str("\\n"),
                '\t' => result.push_str("\\t"),
                '\r' => result.push_str("\\r"),
                c if c.is_control() || (self.ascii && !c.is_ascii()) => {
                    let code = u32::from(c);
                    let escaped = if code > 0xffff {
                        write!(result, "\\U{code:08x}")
                    } else {
                        write!(result, "\\u{code:04x}")
                    };
                    escaped.expect("a string accepts every write");
                }
                c => result.push(c),
            }
        }

        result.push('"');

        result
    }

    /// Spell a key, which needs quotes unless it is a plain word.
    fn key(self, key: &str) -> String {
        let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-_".contains(&byte);

        if !key.is_empty() && key.bytes().all(plain) {
            key.to_owned()
        } else {
            self.text(key)
        }
    }
}

/// An entry that fits on one line.
struct Inline {
    fields: Vec<String>,
    spelling: Spelling,
}

impl Inline {
    fn new(spelling: Spelling) -> Self {
        Self {
            fields: Vec::new(),
            spelling,
        }
    }

    /// Keep the given order of the fields, which reads better than the alphabet.
    fn of<T: Serialize>(spelling: Spelling, value: &T, names: &[&str]) -> String {
        let value = serde_json::to_value(value).unwrap_or_default();
        let mut entry = Self::new(spelling);

        for name in names {
            if let Some(value) = value.get(name).filter(|value| !value.is_null()) {
                entry.raw(name, spelling.json(value));
            }
        }

        entry.finish()
    }

    fn raw(&mut self, name: &str, value: String) {
        self.fields
            .push(format!("{} = {value}", self.spelling.key(name)));
    }

    fn set<T: Serialize + ?Sized>(&mut self, name: &str, value: &T) {
        self.raw(name, self.spelling.value(value));
    }

    fn filled(&mut self, name: &str, values: &[String]) {
        if !values.is_empty() {
            self.set(name, values);
        }
    }

    fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    fn finish(self) -> String {
        if self.fields.is_empty() {
            return "{}".into();
        }

        format!("{{ {} }}", self.fields.join(", "))
    }
}

/// Spell a coordinate or a size with the digits that it needs, so reading it back is exact.
fn number(value: f32) -> String {
    value.to_string()
}

fn point([x, y]: [f32; 2]) -> String {
    format!("[{}, {}]", number(x), number(y))
}

fn curve(controls: &ConnectionControls) -> String {
    let points: Vec<_> = controls.points().iter().copied().map(point).collect();

    format!("[{}]", points.join(", "))
}

/// Write every icon except the ones that the reader derives again.
fn icon_files(
    catalog: &IconCatalog,
    derived: &std::collections::BTreeSet<String>,
) -> Result<BTreeMap<String, String>, ConfigError> {
    let mut files = BTreeMap::new();
    let mut names = std::collections::BTreeSet::new();

    for (name, icon) in catalog.iter().filter(|(name, _)| !derived.contains(*name)) {
        let file = format!("icons/{name}.svg");

        // Some file systems do not distinguish upper and lower case.
        if !names.insert(name.to_ascii_lowercase()) {
            return Err(ConfigError::Icon {
                file,
                source: ValidationError::InvalidValue(
                    "another icon name differs only in upper and lower case".into(),
                ),
            });
        }

        let text =
            crate::write_svg_icon(icon).map_err(|source| ConfigError::Icon { file, source })?;

        files.insert(name.clone(), text);
    }

    Ok(files)
}
