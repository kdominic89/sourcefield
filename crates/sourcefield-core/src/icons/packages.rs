//! Package artwork derived from the icon of its project.

use super::validation::invalid;
use super::*;

/// Cycle length of the joined ring around every derived package icon.
const RING_SECONDS: f32 = 46.0;

/// Derive a package icon: the rings of the project turn as one, and a badge names the package.
///
/// Neighboring packages turn in opposite directions, so `position` is the place in the package list.
/// The badge shares the coordinates of the project icon and takes over its accent.
pub fn compose_package_icon(
    project: &IconDefinition,
    position: usize,
    badge: Option<&IconDefinition>,
) -> Result<IconDefinition, ValidationError> {
    let mut icon = project.clone();
    join_rings(&mut icon.layers, !position.is_multiple_of(2));

    if let Some(badge) = badge {
        let elements = badge_elements(project, badge)?;

        match icon.layers.last_mut() {
            Some(top) if is_still(top) => top.elements.extend_from_slice(elements),
            _ => icon.layers.push(IconLayer {
                motion: None,
                opacity: full_opacity(),
                elements: elements.to_vec(),
            }),
        }
    }

    validation::validate_definition(&icon)?;

    Ok(icon)
}

/// Replace the first run of orbiting layers with one layer. Other artwork keeps its motion.
fn join_rings(layers: &mut Vec<IconLayer>, reverse: bool) {
    let Some(start) = layers.iter().position(is_ring) else {
        return;
    };
    let count = layers[start..]
        .iter()
        .take_while(|layer| is_ring(layer))
        .count();
    let elements = layers
        .drain(start..start + count)
        .flat_map(|layer| layer.elements)
        .collect();

    layers.insert(
        start,
        IconLayer {
            motion: Some(LayerMotion {
                kind: LayerEffect::Orbit,
                seconds: RING_SECONDS,
                delay: 0.0,
                reverse,
            }),
            opacity: full_opacity(),
            elements,
        },
    );
}

/// A faded layer cannot join its neighbors without changing how it looks.
fn is_ring(layer: &IconLayer) -> bool {
    layer.opacity == 1.0
        && layer
            .motion
            .is_some_and(|motion| motion.kind == LayerEffect::Orbit)
}

/// Artwork that neither moves nor fades can take more elements without changing them.
fn is_still(layer: &IconLayer) -> bool {
    layer.motion.is_none() && layer.opacity == 1.0
}

/// Admit only badges whose elements mean the same inside the project icon.
fn badge_elements<'a>(
    project: &IconDefinition,
    badge: &'a IconDefinition,
) -> Result<&'a [IconElement], ValidationError> {
    if !project.is_full() {
        return Err(invalid("badge requires a project icon with groups"));
    }

    match badge.layers.as_slice() {
        [layer] if is_still(layer) && badge.gradients.is_empty() => {
            if badge.radius == project.radius {
                Ok(&layer.elements)
            } else {
                Err(invalid("badge radius differs from its project icon"))
            }
        }
        _ => Err(invalid("badge requires one static group and no gradients")),
    }
}
