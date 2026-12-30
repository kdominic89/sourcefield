//! Source-local identity grammars and canonical destinations.

use std::{borrow::Cow, fmt::Write};

use super::{Provider, ReleaseFacts};

fn component(part: &str) -> bool {
    !matches!(part, "" | "." | "..")
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// Go permits source-host usernames with a tilde but rejects Windows short names.
fn go_component(part: &str) -> bool {
    if part.is_empty() || part.starts_with('.') || part.ends_with('.') {
        return false;
    }

    // x/mod checks only the last tilde before the first extension.
    let stem = part.split_once('.').map_or(part, |(stem, _)| stem);
    if let Some((_, suffix)) = stem.rsplit_once('~')
        && !suffix.is_empty()
        && suffix.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }

    part.bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b"._-~".contains(&byte))
}

fn pair(value: &str, delimiter: char) -> bool {
    value
        .split_once(delimiter)
        .is_some_and(|(a, b)| component(a) && component(b) && !b.contains(delimiter))
}

fn lower(value: &str) -> bool {
    !value.bytes().any(|b| b.is_ascii_uppercase())
}

fn npm_part(value: &str) -> bool {
    component(value) && !value.starts_with(['.', '_']) && lower(value)
}

/// Homebrew tokens such as libsigc++@2 contain one optional version or channel suffix.
fn homebrew_token(value: &str) -> bool {
    let valid = |part: &str| {
        part.as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
    };

    match value.split_once('@') {
        Some((base, suffix)) => valid(base) && valid(suffix),
        None => valid(value),
    }
}

fn python_name(name: &str) -> Option<String> {
    if !component(name) || name.starts_with(['.', '_', '-']) || name.ends_with(['.', '_', '-']) {
        return None;
    }

    let mut canonical = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() {
            canonical.push(byte.to_ascii_lowercase() as char);
        } else if !canonical.ends_with('-') {
            canonical.push('-');
        }
    }

    Some(canonical)
}

/// An encoded path segment must never acquire URL syntax after decoding.
pub(super) fn version_token(value: &str) -> bool {
    bounded_token(value, 128)
}

fn bounded_token(value: &str, limit: usize) -> bool {
    !value.is_empty()
        && value.len() <= limit
        && value
            .split('/')
            .all(|part| !matches!(part, "" | "." | ".."))
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+~:/,@!".contains(&b))
}

fn encode(value: &str) -> Cow<'_, str> {
    let literal = |b: u8| b.is_ascii_alphanumeric() || b"._-~".contains(&b);
    if value.bytes().all(literal) {
        return Cow::Borrowed(value);
    }

    let mut segment = String::with_capacity(value.len());
    for b in value.bytes() {
        if literal(b) {
            segment.push(b as char);
        } else {
            let _ = write!(segment, "%{b:02X}");
        }
    }

    Cow::Owned(segment)
}

impl Provider {
    /// Homebrew casks can publish compound versions containing multiple full digests.
    /// Exact selectors must accept every resolved version without loosening target limits.
    pub(super) fn release_token(self, value: &str) -> bool {
        if self == Self::Homebrew {
            return bounded_token(value, 256);
        }

        version_token(value)
    }

    /// Validate the complete native identifier before constructing a lookup or a link.
    pub fn canonical(self, name: &str) -> Option<String> {
        if name.is_empty() || name.len() > 214 || !name.is_ascii() {
            return None;
        }

        let valid = match self {
            Self::NuGet => crate::valid_package_id(name),
            Self::Npm => match name.strip_prefix('@') {
                Some(path) => path
                    .split_once('/')
                    .is_some_and(|(scope, leaf)| npm_part(scope) && npm_part(leaf)),
                None => npm_part(name) && !matches!(name, "node_modules" | "favicon.ico"),
            },
            Self::CratesIo => {
                name.len() <= 64
                    && name.as_bytes()[0].is_ascii_alphabetic()
                    && component(name)
                    && !name.contains('.')
            }
            Self::PyPi => return python_name(name),
            Self::GoModules | Self::McpRegistry => {
                // A Go module may occupy the domain root. MCP always names a server below it.
                let mut parts = name.split('/');
                let host = parts.next().unwrap_or_default();
                let domain = host.contains('.') && lower(host) && host.split('.').all(component);

                domain
                    && match self {
                        Self::GoModules => {
                            !host.contains('_') && !host.starts_with('-') && parts.all(go_component)
                        }
                        _ => host != name && parts.all(component),
                    }
            }
            Self::Packagist => pair(name, '/') && lower(name),
            Self::Hex => component(name) && lower(name) && !name.contains(['.', '-']),
            Self::Opam => {
                name.bytes().any(|b| b.is_ascii_alphabetic())
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_+".contains(&b))
            }
            Self::LuaRocks | Self::GitHubReleases => pair(name, '/'),
            Self::MavenCentral => name.split_once(':').is_some_and(|(group, artifact)| {
                group.split('.').all(component) && component(artifact)
            }),
            Self::GitHubContainerRegistry | Self::DockerHub => {
                lower(name)
                    && name.contains('/')
                    && name.split('/').all(|part| {
                        component(part)
                            && part.as_bytes()[0].is_ascii_alphanumeric()
                            && part.as_bytes()[part.len() - 1].is_ascii_alphanumeric()
                    })
            }
            Self::VsCodeMarketplace | Self::OpenVsx => pair(name, '.'),
            Self::Homebrew => name.split_once('/').is_some_and(|(kind, leaf)| {
                matches!(kind, "formula" | "cask") && homebrew_token(leaf)
            }),
            Self::WinGet => name.contains('.') && name.split('.').all(component),
        };

        if !valid {
            return None;
        }

        Some(match self {
            Self::NuGet | Self::CratesIo | Self::GitHubReleases | Self::VsCodeMarketplace => {
                name.to_ascii_lowercase()
            }
            _ => name.to_owned(),
        })
    }

    /// Build a destination for providers whose release identity determines the full URL.
    pub fn destination(self, name: &str, version: &str) -> Option<String> {
        self.link(name, version, &ReleaseFacts::default())
    }

    /// GHCR owner type and WinGet commit are independently captured source facts.
    pub fn link(self, name: &str, version: &str, facts: &ReleaseFacts) -> Option<String> {
        let canonical = self.canonical(name)?;
        if !self.release_token(version) {
            return None;
        }

        let v = encode(version);
        Some(match self {
            Self::NuGet => format!("https://www.nuget.org/packages/{name}/{v}"),
            Self::Npm => format!("https://www.npmjs.com/package/{name}/v/{v}"),
            Self::CratesIo => format!("https://crates.io/crates/{name}/{v}"),
            Self::PyPi => format!("https://pypi.org/project/{canonical}/{v}/"),
            Self::GoModules => format!("https://pkg.go.dev/{name}@{v}"),
            Self::Packagist => format!("https://packagist.org/packages/{name}"),
            Self::Hex => format!("https://hex.pm/packages/{name}/{v}"),
            Self::Opam => format!("https://opam.ocaml.org/packages/{name}/{name}.{v}/"),
            Self::LuaRocks => format!("https://luarocks.org/modules/{name}"),
            Self::MavenCentral => {
                let (group, artifact) = name.split_once(':')?;

                format!("https://central.sonatype.com/artifact/{group}/{artifact}/{v}")
            }
            Self::GitHubReleases => format!("https://github.com/{name}/releases/tag/{v}"),
            Self::GitHubContainerRegistry => {
                let (owner, package) = name.split_once('/')?;
                let kind = facts
                    .evidence
                    .iter()
                    .find_map(|s| s.strip_prefix("ghcr:"))?;
                if !matches!(kind, "users" | "orgs") {
                    return None;
                }

                format!(
                    "https://github.com/{kind}/{owner}/packages/container/package/{}",
                    encode(package)
                )
            }
            Self::DockerHub => format!("https://hub.docker.com/r/{name}"),
            Self::VsCodeMarketplace => {
                format!("https://marketplace.visualstudio.com/items?itemName={name}")
            }
            Self::OpenVsx => {
                let (publisher, extension) = name.split_once('.')?;

                format!("https://open-vsx.org/extension/{publisher}/{extension}/{v}")
            }
            Self::Homebrew => format!("https://formulae.brew.sh/{name}"),
            Self::WinGet => {
                let revision = facts.revision.as_deref()?;
                if revision.len() != 40 || !revision.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }

                let prefix = name[..1].to_ascii_lowercase();
                let path = name.replace('.', "/");

                format!(
                    "https://github.com/microsoft/winget-pkgs/tree/{revision}/manifests/{prefix}/{path}/{v}"
                )
            }
            Self::McpRegistry => format!(
                "https://registry.modelcontextprotocol.io/v0.1/servers/{}/versions/{v}",
                encode(name)
            ),
        })
    }
}
