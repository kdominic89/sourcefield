//! Fixed SHA-256 values were computed independently over these exact, compact JSON bytes.

use super::*;

const AMD: &str = "sha256:b3004ac78b288f56cd74e09d7815c16a51d77d5f5d2867c0d5593f8f246925e2";
const ARM: &str = "sha256:60864fdb5a75fe58ab3a45ba1a28e4f280636784011fcc866ab7605c0b7e07c9";
const INDEX: &str = "sha256:243d60bd503c20d6149252d869d6e11486b3ebf508a30ce2ff4cdf53fbce958c";
const GHCR: Provider = Provider::GitHubContainerRegistry;
const HUB: Provider = Provider::DockerHub;

fn index() -> Reply {
    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/vnd.oci.image.index.v1+json"),
    );
    headers.insert("docker-content-digest", HeaderValue::from_static(INDEX));
    let bytes = format!(
        "{{\"schemaVersion\":2,\"mediaType\":\"application/vnd.oci.image.index.v1+json\",\
        \"manifests\":[{{\"mediaType\":\"application/vnd.oci.image.manifest.v1+json\",\
        \"size\":247,\"digest\":\"{AMD}\",\
        \"platform\":{{\"os\":\"linux\",\"architecture\":\"amd64\"}}}},\
        {{\"mediaType\":\"application/vnd.oci.image.manifest.v1+json\",\
        \"size\":247,\"digest\":\"{ARM}\",\
        \"platform\":{{\"os\":\"linux\",\"architecture\":\"arm64\",\"variant\":\"v8\"}}}}]}}"
    );

    (200, headers, bytes.into_bytes())
}

fn manifest() -> Reply {
    let mut headers = HeaderMap::new();
    let kind = "application/vnd.oci.image.manifest.v1+json";
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(kind));
    headers.insert("docker-content-digest", HeaderValue::from_static(AMD));
    let bytes = concat!(
        r#"{"schemaVersion":2,"mediaType":"application/vnd.oci.image.manifest.v1+json","#,
        r#""config":{"mediaType":"application/vnd.oci.image.config.v1+json","#,
        r#""digest":"sha256:1111111111111111111111111111111111111111111111111111111111111111","#,
        r#""size":42},"layers":[]}"#
    );

    (200, headers, bytes.as_bytes().to_vec())
}

fn challenge(realm: &str, service: &str, scope: &str) -> Reply {
    let mut headers = HeaderMap::new();
    let auth = format!("Bearer realm=\"{realm}\",service=\"{service}\",scope=\"{scope}\"");
    headers.insert(WWW_AUTHENTICATE, HeaderValue::from_str(&auth).unwrap());

    (401, headers, Vec::new())
}

fn owner() -> Reply {
    ok(json!({"login":"Acme", "type":"Organization"}))
}

#[tokio::test]
async fn implicit_latest_makes_no_image_request() {
    // Arrange
    let ctx = Transport::fixture(HUB, vec![manifest()]);
    let package = member("acme/kit", None);

    // Act
    let result = fetch(&ctx, HUB, &package, "latest").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
    assert!(ctx.requests().is_empty());
}

#[tokio::test]
async fn explicit_latest_is_a_literal_image_tag() {
    // Arrange
    let ctx = Transport::fixture(HUB, vec![manifest()]);
    let mut package = member("acme/kit", None);
    package.selectors = vec!["latest".into()];

    // Act
    let result = fetch(&ctx, HUB, &package, "latest").await.unwrap();

    // Assert
    assert_eq!(result.version, "latest");
    assert_eq!(result.facts.digest.as_deref(), Some(AMD));
}

#[tokio::test]
async fn duplicated_challenge_is_rejected_before_fetching_credentials() {
    // Arrange
    let mut reply = challenge(
        "https://ghcr.io/token",
        "ghcr.io",
        "repository:acme/kit:pull",
    );
    let extra = HeaderValue::from_static("Bearer realm=\"https://evil.invalid\"");
    reply.1.append(WWW_AUTHENTICATE, extra);
    let ctx = Transport::fixture(GHCR, vec![reply]);
    let package = member("acme/kit", None);

    // Act
    let result = fetch(&ctx, GHCR, &package, "edge").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
    assert_eq!(ctx.requests().len(), 1);
}

#[tokio::test]
async fn duplicate_digest_headers_are_ambiguous() {
    // Arrange
    let mut reply = manifest();
    reply
        .1
        .append("docker-content-digest", HeaderValue::from_static(ARM));
    let ctx = Transport::fixture(HUB, vec![reply]);
    let package = member("acme/kit", None);

    // Act
    let result = fetch(&ctx, HUB, &package, "edge").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
}

#[tokio::test]
async fn ghcr_checks_index_child_and_owner_without_downloading_layers() {
    // Arrange
    let request = challenge(
        "https://ghcr.io/token",
        "ghcr.io",
        "repository:acme/kit:pull",
    );
    let token = ok(json!({"token":"private-test-token"}));
    let ctx = Transport::fixture(GHCR, vec![request, token, index(), manifest(), owner()]);
    let package = member("acme/kit", Some("linux/amd64"));

    // Act
    let result = fetch(&ctx, GHCR, &package, "edge").await.unwrap();

    // Assert
    assert_eq!(
        ctx.requests(),
        [
            "https://ghcr.io/v2/acme/kit/manifests/edge",
            "https://ghcr.io/token?service=ghcr.io&scope=repository:acme/kit:pull",
            "https://ghcr.io/v2/acme/kit/manifests/edge",
            &format!("https://ghcr.io/v2/acme/kit/manifests/{AMD}"),
            "https://api.github.com/users/acme"
        ]
    );
    assert_eq!(result.version, "edge");
    assert_eq!(result.facts.digest.as_deref(), Some(INDEX));
    assert_eq!(result.facts.evidence, ["ghcr:orgs"]);
    assert_eq!(
        result.facts.artifacts,
        [
            format!("linux/amd64@{AMD}"),
            format!("linux/arm64/v8@{ARM}")
        ]
    );
}

#[tokio::test]
async fn moved_tag_keeps_separate_resolutions() {
    // Arrange
    let old = Transport::fixture(GHCR, vec![index(), owner()]);
    let new = Transport::fixture(GHCR, vec![manifest(), owner()]);
    let package = member("acme/kit", None);

    // Act
    let prior = fetch(&old, GHCR, &package, "edge").await.unwrap();
    let current = fetch(&new, GHCR, &package, "edge").await.unwrap();

    // Assert
    assert_eq!(prior.facts.digest.as_deref(), Some(INDEX));
    assert_eq!(current.facts.digest.as_deref(), Some(AMD));
}

#[tokio::test]
async fn index_may_not_claim_a_missing_platform() {
    // Arrange
    let ctx = Transport::fixture(GHCR, vec![index()]);
    let package = member("acme/kit", Some("windows/amd64"));

    // Act
    let result = fetch(&ctx, GHCR, &package, "edge").await;

    // Assert
    assert!(matches!(result, Err(Failure::Missing)));
    assert_eq!(ctx.requests().len(), 1);
}

#[tokio::test]
async fn mismatched_child_digest_is_rejected_even_with_a_valid_header() {
    // Arrange
    let ctx = Transport::fixture(GHCR, vec![index(), manifest()]);
    let package = member("acme/kit", Some("linux/arm64/v8"));

    // Act
    let result = fetch(&ctx, GHCR, &package, "edge").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
    assert!(ctx.requests()[1].ends_with(ARM));
}

#[tokio::test]
async fn foreign_challenge_never_triggers_a_token_request() {
    // Arrange
    let reply = challenge(
        "https://ghcr.io.evil.invalid/token",
        "ghcr.io",
        "repository:acme/kit:pull",
    );
    let ctx = Transport::fixture(GHCR, vec![reply]);
    let package = member("acme/kit", None);

    // Act
    let result = fetch(&ctx, GHCR, &package, "edge").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
    assert_eq!(ctx.requests().len(), 1);
}

#[tokio::test]
async fn foreign_owner_response_cannot_supply_a_package_link() {
    // Arrange
    let wrong = ok(json!({"login":"other","type":"User"}));
    let ctx = Transport::fixture(GHCR, vec![index(), wrong]);
    let package = member("acme/kit", None);

    // Act
    let result = fetch(&ctx, GHCR, &package, "edge").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
}

#[tokio::test]
async fn hub_and_ghcr_prove_identical_bytes_independently() {
    // Arrange
    let auth = challenge(
        "https://auth.docker.io/token",
        "registry.docker.io",
        "repository:acme/kit:pull",
    );
    let token = ok(json!({"access_token":"transient"}));
    let hub = Transport::fixture(HUB, vec![auth, token, manifest()]);
    let ghcr = Transport::fixture(GHCR, vec![manifest(), owner()]);
    let package = member("acme/kit", None);

    // Act
    let docker = fetch(&hub, HUB, &package, AMD).await.unwrap();
    let github = fetch(&ghcr, GHCR, &package, AMD).await.unwrap();

    // Assert
    assert_eq!(docker.facts.digest.as_deref(), Some(AMD));
    assert_eq!(github.facts.digest.as_deref(), Some(AMD));
    assert!(docker.facts.evidence.is_empty());
    assert_eq!(
        hub.requests()[0],
        format!("https://registry-1.docker.io/v2/acme/kit/manifests/{AMD}")
    );
    assert_eq!(
        ghcr.requests()[0],
        format!("https://ghcr.io/v2/acme/kit/manifests/{AMD}")
    );
    assert!(hub.requests()[1].starts_with("https://auth.docker.io/token?"));
}

#[tokio::test]
async fn converging_tags_keep_separate_hub_observations() {
    // Arrange
    let ctx = Transport::fixture(HUB, vec![index(), index(), (404, HeaderMap::new(), vec![])]);
    let package = member("acme/kit", None);

    // Act
    let first = fetch(&ctx, HUB, &package, "v1").await.unwrap();
    let second = fetch(&ctx, HUB, &package, "stable").await.unwrap();
    let removed = fetch(&ctx, HUB, &package, "v1").await;

    // Assert
    assert_eq!(first.version, "v1");
    assert_eq!(second.version, "stable");
    assert_eq!(first.facts.digest, second.facts.digest);
    assert!(matches!(removed, Err(Failure::Missing)));
}

#[tokio::test]
async fn hub_rejects_non_matching_response_bytes() {
    // Arrange
    let mut altered = index();
    altered.2.push(b' ');
    let ctx = Transport::fixture(HUB, vec![altered]);
    let package = member("acme/kit", None);

    // Act
    let result = fetch(&ctx, HUB, &package, "stable").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
}

#[tokio::test]
async fn hub_refuses_cross_repository_pull_scope() {
    // Arrange
    let request = challenge(
        "https://auth.docker.io/token",
        "registry.docker.io",
        "repository:other/kit:pull",
    );
    let ctx = Transport::fixture(HUB, vec![request]);
    let package = member("acme/kit", None);

    // Act
    let result = fetch(&ctx, HUB, &package, "stable").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
    assert_eq!(ctx.requests().len(), 1);
}

#[tokio::test]
async fn hub_throttle_does_not_invalidate_ghcr() {
    // Arrange
    let mut headers = HeaderMap::new();
    headers.insert("retry-after", HeaderValue::from_static("86400"));
    let hub = Transport::fixture(HUB, vec![(429, headers, vec![])]);
    let ghcr = Transport::fixture(GHCR, vec![manifest(), owner()]);
    let package = member("acme/kit", None);

    // Act
    let docker = fetch(&hub, HUB, &package, "stable").await;
    let github = fetch(&ghcr, GHCR, &package, "stable").await.unwrap();

    // Assert
    assert!(matches!(docker, Err(Failure::Unavailable)));
    assert_eq!(github.facts.digest.as_deref(), Some(AMD));
}
