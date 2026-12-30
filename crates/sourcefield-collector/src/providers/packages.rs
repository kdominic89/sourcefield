//! Public package indexes. Only authored, canonical coordinates form request URLs.

mod go;
mod maven;
mod opam;
mod python;
mod registries;

#[cfg(test)]
mod tests;

use super::{Failure, Selection, Transport};
use serde_json::Value;
use sourcefield_core::package_policies::{self, PackageError};
use sourcefield_core::{DistributionMember, Provider};

/// Older captures can contain retracted tags selected from a legacy module file.
/// Keep them replayable but require a new observation before allowing fallback.
pub(super) const GO_POLICY: &str = "go:module-aware-retractions:v1";

/// Earlier pseudo-pin captures could claim a complete check without
/// reading @latest. Keep the existing fallback policy for ordinary tags.
pub(super) fn go_policy(selector: &str) -> &'static str {
    if package_policies::go_pseudo_version(selector) {
        return "go:pseudo-retractions:v1";
    }

    GO_POLICY
}

impl From<PackageError> for Failure {
    fn from(error: PackageError) -> Self {
        match error {
            PackageError::Invalid => Self::Invalid,
            PackageError::Missing => Self::Missing,
            PackageError::Withdrawn => Self::Withdrawn,
        }
    }
}

/// Keep only selected observations while one member's channels are reduced.
#[derive(Default)]
pub(super) struct Batch {
    python: Option<Result<python::Selections, Failure>>,
    go_retractions: Vec<(String, String)>,
}

impl Batch {
    /// A failed detail request must not revive a version the authority just withdrew.
    pub(super) fn permits_fallback(&self, prior: &sourcefield_core::Observation) -> bool {
        self.go_retractions.is_empty()
            || package_policies::select_go(
                &prior.name,
                &prior.version,
                std::slice::from_ref(&prior.version),
                &self.go_retractions,
            )
            .is_ok()
    }
}

pub(super) async fn fetch(
    ctx: &Transport,
    provider: Provider,
    member: &DistributionMember,
    selector: &str,
    batch: &mut Batch,
) -> Result<Selection, Failure> {
    let name = provider.canonical(&member.name).ok_or(Failure::Invalid)?;
    let target = member.target.as_deref();
    if !package_policies::valid_selector(provider, &name, selector, target) {
        return Err(Failure::Invalid);
    }

    match provider {
        Provider::CratesIo => registries::cargo(ctx, &name, selector).await,
        Provider::PyPi => {
            let project = match &mut batch.python {
                Some(project) => project,
                None => batch.python.insert(python::fetch(ctx, &name, member).await),
            };

            match project {
                Ok(results) => results.remove(selector).ok_or(Failure::Invalid)?,
                Err(error) => Err(*error),
            }
        }
        Provider::GoModules => go::fetch(ctx, &name, selector, &mut batch.go_retractions).await,
        Provider::Packagist => registries::composer(ctx, &name, selector).await,
        Provider::Hex => registries::hex(ctx, &name, selector).await,
        Provider::Opam => opam::fetch(ctx, &name, selector).await,
        Provider::LuaRocks => registries::rocks(ctx, &name, selector, target).await,
        Provider::MavenCentral => maven::fetch(ctx, &name, selector, target).await,
        _ => Err(Failure::Invalid),
    }
}

fn string<'a>(value: &'a Value, key: &str) -> Result<&'a str, Failure> {
    value[key].as_str().ok_or(Failure::Invalid)
}

fn array<'a>(value: &'a Value, key: &str) -> Result<&'a [Value], Failure> {
    value[key]
        .as_array()
        .map(Vec::as_slice)
        .ok_or(Failure::Invalid)
}

fn digest(value: &str, size: usize) -> Result<(), Failure> {
    if value.len() != size || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(Failure::Invalid);
    }
    Ok(())
}

fn text(bytes: &[u8]) -> Result<&str, Failure> {
    std::str::from_utf8(bytes).map_err(|_| Failure::Invalid)
}
