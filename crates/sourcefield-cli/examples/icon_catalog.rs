//! Render built-in icons and an icon file in an otherwise unchanged synthetic profile.

use std::{fs, path::PathBuf};

use anyhow::{Context, Result};
use clap::Parser;
use sourcefield_core::{
    Config, LayoutAssignments, Snapshot, build_state, load_config, read_svg_icon, validate_config,
    write_configuration,
};
use sourcefield_render::{PreparedPresentation, Theme};

/// A new destination keeps example runs from replacing previously reviewed artifacts.
#[derive(Parser)]
struct Arguments {
    /// New directory for the validated inputs, state and three SVG variants.
    #[arg(long)]
    output: PathBuf,
}

const ICON: &str = include_str!("../../../examples/icons/orbit.svg");

/// Select the documented icon in an otherwise unchanged synthetic profile.
fn example_config() -> Result<Config> {
    let mut config: Config = load_config(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/profile.toml"
    ))?;
    let selections = [
        (
            "builtin:sourcefield",
            "Sourcefield",
            "Sourcefield",
            "core",
            47.0,
        ),
        (
            "builtin:database-safe",
            "Database safe",
            "Safe",
            "migrations",
            51.0,
        ),
        ("orbit", "Custom icon", "Custom icon", "lab", 44.0),
    ];

    config.icons.insert("orbit".into(), read_svg_icon(ICON)?);

    for (project, (icon, label, surface_label, visual, radius)) in
        config.projects.iter_mut().zip(selections)
    {
        project.icon = Some(icon.into());
        project.label = label.into();
        project.surface_label = surface_label.into();
        project.visual = visual.into();
        project.radius = Some(radius);
    }

    validate_config(&config)?;

    Ok(config)
}

/// Produce inspectable artifacts without touching any authored consumer inputs.
fn main() -> Result<()> {
    let arguments = Arguments::parse();
    let config = example_config()?;
    let snapshot: Snapshot =
        serde_json::from_str(include_str!("../../../config/offline-snapshot.json"))?;

    let state = build_state(&config, &snapshot, "1970-01-01T00:00:00Z")?;
    let presentation = PreparedPresentation::new(&state);
    let variants = [
        ("icons.dark.svg", Theme::Dark, true),
        ("icons.light.svg", Theme::Light, true),
        ("icons.static.svg", Theme::Dark, false),
    ];

    fs::create_dir(&arguments.output).context("icon preview output must be a new directory")?;
    let written = write_configuration(config, Vec::new(), &LayoutAssignments::new())?;
    fs::write(arguments.output.join("profile.toml"), written.profile.text)?;
    fs::create_dir(arguments.output.join("icons"))?;
    for (name, text) in written.profile.icons {
        fs::write(arguments.output.join(format!("icons/{name}.svg")), text)?;
    }
    fs::write(
        arguments.output.join("profile-state.json"),
        serde_json::to_vec_pretty(&state)?,
    )?;

    for (name, theme, motion) in variants {
        fs::write(
            arguments.output.join(name),
            presentation.render(theme, motion),
        )?;
    }

    println!("Icon previews: {}", arguments.output.display());

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documented_icon_builds_a_valid_shared_state() {
        let config = example_config().unwrap();

        let state = build_state(&config, &Snapshot::default(), "fixed").unwrap();

        assert_eq!(state.icons.len(), 1);
        assert_eq!(
            state
                .nodes
                .iter()
                .filter(|node| node.icon.is_some())
                .count(),
            3
        );
        assert!(sourcefield_core::validate_state(&state).is_ok());
    }

    #[test]
    fn documented_icon_does_not_allow_arbitrary_svg_attributes() {
        let source = ICON.replacen("<ellipse", "<ellipse onclick=\"alert(1)\"", 1);

        assert_ne!(source, ICON);
        assert!(read_svg_icon(&source).is_err());
    }
}
