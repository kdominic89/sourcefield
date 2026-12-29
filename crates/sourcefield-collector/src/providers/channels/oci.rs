//! Anonymous, repository-scoped OCI manifest reads for Docker Hub and GHCR.

use reqwest::header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue, WWW_AUTHENTICATE};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sourcefield_core::Provider;

use super::{Failure, Selection, Transport};

const INDEX: &str = "application/vnd.oci.image.index.v1+json";
const LIST: &str = "application/vnd.docker.distribution.manifest.list.v2+json";
const MANIFEST: &str = "application/vnd.oci.image.manifest.v1+json";
const V2: &str = "application/vnd.docker.distribution.manifest.v2+json";

/// Challenges must match the registry as well as the repository.
struct Registry {
    host: &'static str,
    realm: &'static str,
    service: &'static str,
}

const GHCR: Registry = Registry {
    host: "ghcr.io",
    realm: "https://ghcr.io/token",
    service: "ghcr.io",
};
const HUB: Registry = Registry {
    host: "registry-1.docker.io",
    realm: "https://auth.docker.io/token",
    service: "registry.docker.io",
};

/// Verify a root representation and, when requested, the referenced platform manifest.
pub(super) async fn fetch(
    ctx: &Transport,
    provider: Provider,
    name: &str,
    selector: &str,
    target: Option<&str>,
) -> Result<Selection, Failure> {
    let registry = match provider {
        Provider::GitHubContainerRegistry => GHCR,
        Provider::DockerHub => HUB,
        _ => return Err(Failure::Invalid),
    };

    if !valid_digest(selector) && !tag(selector) {
        return Err(Failure::Invalid);
    }

    let root = registry.manifest(ctx, name, selector).await?;
    let mut selected = Selection::new(selector);
    selected.facts.digest = Some(root.digest);

    if let Some(target) = target {
        let mut matching = root.platforms.iter().filter(|item| item.platform == target);
        let descriptor = matching.next().ok_or(Failure::Missing)?;

        if matching.next().is_some() {
            return Err(Failure::Invalid);
        }

        let child = registry.manifest(ctx, name, &descriptor.digest).await?;

        if child.kind != descriptor.kind || child.size != descriptor.size {
            return Err(Failure::Invalid);
        }
    }

    for descriptor in root.platforms {
        let key = format!("{}@{}", descriptor.platform, descriptor.digest);
        selected.facts.artifacts.push(key);
    }
    selected.facts.artifacts.sort_unstable();

    if provider == Provider::GitHubContainerRegistry {
        let (owner, _) = name.split_once('/').ok_or(Failure::Invalid)?;
        let record = ctx
            .json(&format!("https://api.github.com/users/{owner}"))
            .await?;

        if !record["login"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(owner))
        {
            return Err(Failure::Invalid);
        }

        let namespace = match record["type"].as_str() {
            Some("User") => "ghcr:users",
            Some("Organization") => "ghcr:orgs",
            _ => return Err(Failure::Invalid),
        };

        selected.facts.evidence.push(namespace.into());
    }

    Ok(selected)
}

impl Registry {
    /// A token is sent only to the initial manifest path and only for one retry.
    async fn manifest(
        &self,
        ctx: &Transport,
        name: &str,
        reference: &str,
    ) -> Result<Manifest, Failure> {
        let url = format!("https://{}/v2/{name}/manifests/{reference}", self.host);
        let accepts = format!("{INDEX}, {LIST}, {MANIFEST}, {V2}");
        let mut headers = HeaderMap::new();
        headers.insert(
            ACCEPT,
            HeaderValue::from_str(&accepts).map_err(|_| Failure::Invalid)?,
        );

        let (response, body) = ctx.registry(&url, headers.clone()).await?;

        if !response.contains_key(WWW_AUTHENTICATE) {
            return verify(reference, &response, &body);
        }

        drop(body);
        let challenge = header(&response, "www-authenticate")?;
        let token_url = self.challenge(challenge, name)?;
        let token = ctx.json(&token_url).await?;
        headers.insert(AUTHORIZATION, bearer(&token)?);

        let (response, body) = ctx.registry(&url, headers).await?;

        if response.contains_key(WWW_AUTHENTICATE) {
            return Err(Failure::Invalid);
        }

        verify(reference, &response, &body)
    }

    /// Build the token URL exclusively from fixed origins and the approved repository.
    fn challenge(&self, challenge: &str, name: &str) -> Result<String, Failure> {
        let (scheme, parameters) = challenge.split_once(' ').ok_or(Failure::Invalid)?;
        let scope = format!("repository:{name}:pull");
        let mut expected = [
            format!("realm=\"{}\"", self.realm),
            format!("service=\"{}\"", self.service),
            format!("scope=\"{scope}\""),
        ];
        let mut fields: Vec<_> = parameters.split(',').map(str::trim).collect();
        fields.sort_unstable();
        expected.sort_unstable();

        if !scheme.eq_ignore_ascii_case("bearer") || fields != expected {
            return Err(Failure::Invalid);
        }

        Ok(format!(
            "{}?service={}&scope={scope}",
            self.realm, self.service
        ))
    }
}

/// Reject duplicate headers instead of relying on their wire order.
fn header<'a>(headers: &'a HeaderMap, key: &str) -> Result<&'a str, Failure> {
    let mut values = headers.get_all(key).iter();
    let value = values.next().ok_or(Failure::Invalid)?;

    if values.next().is_some() {
        return Err(Failure::Invalid);
    }

    value.to_str().map_err(|_| Failure::Invalid)
}

/// Avoid exposing registry credentials to request diagnostics.
fn bearer(record: &Value) -> Result<HeaderValue, Failure> {
    let token = record["token"].as_str();
    let access = record["access_token"].as_str();

    if token.is_some() && access.is_some() && token != access {
        return Err(Failure::Invalid);
    }

    let token = token.or(access).ok_or(Failure::Invalid)?;

    if token.is_empty() || token.len() > 8192 || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(Failure::Invalid);
    }

    let mut header =
        HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| Failure::Invalid)?;
    header.set_sensitive(true);

    Ok(header)
}

/// Restrict manifest paths to OCI tags or SHA-256 digests.
fn tag(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && !value.starts_with(['.', '-'])
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// Accept only canonical SHA-256 coordinates when constructing a manifest path.
pub(super) fn valid_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    })
}

struct Manifest {
    digest: String,
    size: u64,
    kind: String,
    platforms: Vec<Descriptor>,
}

struct Descriptor {
    platform: String,
    digest: String,
    size: u64,
    kind: String,
}

/// Hash the response bytes before decoding, as JSON reserialization changes the digest.
fn verify(reference: &str, headers: &HeaderMap, bytes: &[u8]) -> Result<Manifest, Failure> {
    let digest = format!("sha256:{}", hex::encode(Sha256::digest(bytes)));

    if header(headers, "docker-content-digest")? != digest
        || (valid_digest(reference) && reference != digest)
    {
        return Err(Failure::Invalid);
    }

    let kind = header(headers, "content-type")?
        .split(';')
        .next()
        .ok_or(Failure::Invalid)?;
    let document: Value = serde_json::from_slice(bytes).map_err(|_| Failure::Invalid)?;

    if document["schemaVersion"] != 2
        || document.get("mediaType").is_some_and(|value| value != kind)
        || document.get("artifactType").is_some()
    {
        return Err(Failure::Invalid);
    }

    let mut platforms = Vec::new();

    match kind {
        INDEX | LIST => {
            for entry in document["manifests"].as_array().ok_or(Failure::Invalid)? {
                if let Some(item) = descriptor(entry)? {
                    platforms.push(item);
                    if platforms.len() > 256 {
                        return Err(Failure::Invalid);
                    }
                }
            }

            if platforms.is_empty() {
                return Err(Failure::Invalid);
            }
        }
        MANIFEST | V2 => {
            let config = &document["config"];
            coordinates(config)?;

            if !matches!(
                config["mediaType"].as_str(),
                Some(
                    "application/vnd.oci.image.config.v1+json"
                        | "application/vnd.docker.container.image.v1+json"
                )
            ) {
                return Err(Failure::Invalid);
            }

            for layer in document["layers"].as_array().ok_or(Failure::Invalid)? {
                coordinates(layer)?;
            }
        }
        _ => return Err(Failure::Invalid),
    }

    Ok(Manifest {
        digest,
        size: bytes.len() as u64,
        kind: kind.into(),
        platforms,
    })
}

fn coordinates(value: &Value) -> Result<(&str, u64), Failure> {
    let digest = value["digest"]
        .as_str()
        .filter(|s| valid_digest(s))
        .ok_or(Failure::Invalid)?;
    let size = value["size"].as_u64().ok_or(Failure::Invalid)?;

    Ok((digest, size))
}

/// Exclude attestations and other non-image entries from platform evidence.
fn descriptor(entry: &Value) -> Result<Option<Descriptor>, Failure> {
    let kind = entry["mediaType"].as_str().ok_or(Failure::Invalid)?;
    let (digest, size) = coordinates(entry)?;

    if !matches!(kind, MANIFEST | V2) || entry.get("artifactType").is_some() {
        return Ok(None);
    }

    let Some(platform) = entry.get("platform") else {
        return Ok(None);
    };
    let os = platform["os"].as_str().ok_or(Failure::Invalid)?;
    let arch = platform["architecture"].as_str().ok_or(Failure::Invalid)?;

    if os == "unknown" || arch == "unknown" {
        return Ok(None);
    }

    if !tag(os) || !tag(arch) || size == 0 {
        return Err(Failure::Invalid);
    }

    let mut key = format!("{os}/{arch}");

    if let Some(variant) = platform.get("variant") {
        let value = variant
            .as_str()
            .filter(|s| tag(s))
            .ok_or(Failure::Invalid)?;
        key.push('/');
        key.push_str(value);
    }

    Ok(Some(Descriptor {
        platform: key,
        digest: digest.into(),
        size,
        kind: kind.into(),
    }))
}
