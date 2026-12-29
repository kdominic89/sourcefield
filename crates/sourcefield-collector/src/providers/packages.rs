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

impl From<PackageError> for Failure {
    fn from(error: PackageError) -> Self {
        match error {
            PackageError::Invalid => Self::Invalid,
            PackageError::Missing => Self::Missing,
            PackageError::Withdrawn => Self::Withdrawn,
        }
    }
}

pub(super) async fn fetch(
    ctx: &Transport,
    provider: Provider,
    member: &DistributionMember,
    selector: &str,
) -> Result<Selection, Failure> {
    let name = provider.canonical(&member.name).ok_or(Failure::Invalid)?;
    let target = member.target.as_deref();
    if !package_policies::valid_selector(provider, &name, selector, target) {
        return Err(Failure::Invalid);
    }

    match provider {
        Provider::CratesIo => registries::cargo(ctx, &name, selector).await,
        Provider::PyPi => python::fetch(ctx, &name, selector, target).await,
        Provider::GoModules => go::fetch(ctx, &name, selector).await,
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
