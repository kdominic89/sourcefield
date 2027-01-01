//! Explain the effective configuration without changing any file.

use std::{io::Write, path::Path};

use anyhow::{Context, Result, ensure};
use sourcefield_core::{EffectiveValue, Origin, load_profile};

use crate::{
    imports::{ImportCapture, ResolveOptions, resolve},
    modes::ExecutionMode,
    optional_json,
};

/// Print the values of the profile and of every import, one per line.
///
/// Remote imports come from the last capture, because this command never uses the network.
pub(crate) async fn show(config: &Path, assets: &Path) -> Result<()> {
    let profile = load_profile(config).context("load profile configuration")?;
    let captured = optional_json::<ImportCapture>(&assets.join("import-capture.json"))?;
    let previous = optional_json(&assets.join("layout.json"))?.unwrap_or_default();
    let resolved = resolve(
        &profile,
        ResolveOptions {
            root: config.parent().context("configuration directory missing")?,
            previous: &previous,
            captured: captured.as_ref(),
            mode: ExecutionMode::OfflinePreview,
            token: None,
        },
    )
    .await?;

    ensure!(
        !resolved.values.is_empty(),
        "config show needs a configuration with schema_version = {}",
        sourcefield_core::AUTHORING_SCHEMA_VERSION
    );

    write(&resolved.values, &mut std::io::stdout().lock()).context("print configuration")
}

/// Put the origin first, since paths and values have very different lengths.
fn write(values: &[EffectiveValue], output: &mut impl Write) -> std::io::Result<()> {
    for value in values {
        let origin = match value.origin {
            Origin::Set => "set",
            Origin::Derived => "derived",
            Origin::Default => "default",
        };

        writeln!(output, "{origin:<8} {} = {}", value.path, value.value)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_start_with_the_origin() {
        // Arrange
        let value = |path: &str, origin| EffectiveValue {
            path: path.into(),
            value: "\"Tool\"".into(),
            origin,
        };
        let values = [
            value("projects.tool.name", Origin::Set),
            value("projects.tool.full_name", Origin::Derived),
            value("technologies.rust.label", Origin::Default),
        ];
        let mut output = Vec::new();

        // Act
        write(&values, &mut output).unwrap();

        // Assert
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "set      projects.tool.name = \"Tool\"\n\
             derived  projects.tool.full_name = \"Tool\"\n\
             default  technologies.rust.label = \"Tool\"\n"
        );
    }
}
