//! Independent protocol examples run through the same transport and adapter dispatch as refreshes.

use reqwest::header::{CONTENT_TYPE, HeaderMap, HeaderValue, WWW_AUTHENTICATE};
use serde_json::{Value, json};

use super::{DistributionMember, Failure, Provider, Transport, fetch};

type Reply = (u16, HeaderMap, Vec<u8>);

fn ok(value: Value) -> Reply {
    (200, HeaderMap::new(), serde_json::to_vec(&value).unwrap())
}

fn member(name: &str, target: Option<&str>) -> DistributionMember {
    DistributionMember {
        name: name.into(),
        target: target.map(str::to_owned),
        ..Default::default()
    }
}

fn repository(id: u64) -> Reply {
    ok(json!({
        "id": id, "full_name":"Acme/Kit", "private":false,"visibility":"public"
    }))
}

fn release(tag: &str, prerelease: bool) -> Value {
    let assets: Vec<_> = (1..=3)
        .map(|id| {
            json!({
                "id": id,
                "state":"uploaded",
                "name":format!("kit-{id}.zip"),
                "url":format!("https://api.github.com/repos/Acme/Kit/releases/assets/{id}"),
                "browser_download_url":format!(
                    "https://github.com/Acme/Kit/releases/download/{tag}/kit-{id}.zip"
                ),
            })
        })
        .collect();

    json!({
        "url":"https://api.github.com/repos/Acme/Kit/releases/4",
        "id":4, "draft":false, "tag_name":tag, "prerelease":prerelease,
        "published_at":"2026-01-02T03:04:05Z", "assets":assets
    })
}

#[tokio::test]
async fn published_release_keeps_distinct_asset_ids_and_stable_repository_id() {
    // Arrange
    let provider = Provider::GitHubReleases;
    let ctx = Transport::fixture(
        provider,
        vec![repository(44), ok(release("v1", false)), repository(44)],
    );
    let package = member("acme/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "latest").await.unwrap();

    // Assert
    assert_eq!(
        ctx.requests()[1],
        "https://api.github.com/repos/acme/kit/releases/latest"
    );
    assert_eq!(result.version, "v1");
    assert_eq!(result.facts.artifacts, ["asset:1", "asset:2", "asset:3"]);
    assert_eq!(
        result.facts.evidence,
        ["repository:44", "release:4", "prerelease:false"]
    );
}

#[tokio::test]
async fn explicit_prerelease_excludes_assets_moved_to_another_tag() {
    // Arrange
    let provider = Provider::GitHubReleases;
    let mut record = release("v2-rc", true);
    record["assets"][1]["browser_download_url"] =
        json!("https://github.com/Acme/Kit/releases/download/v1/kit-2.zip");
    let ctx = Transport::fixture(provider, vec![repository(44), ok(record), repository(44)]);
    let package = member("acme/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "v2-rc").await.unwrap();

    // Assert
    assert!(ctx.requests()[1].ends_with("/releases/tags/v2-rc"));
    assert_eq!(result.version, "v2-rc");
    assert_eq!(result.facts.evidence[2], "prerelease:true");
    assert_eq!(result.facts.artifacts, ["asset:1", "asset:3"]);
}

#[tokio::test]
async fn drafts_cannot_prove_publication() {
    // Arrange
    let provider = Provider::GitHubReleases;
    let mut draft = release("v1", false);
    draft["draft"] = json!(true);
    let ctx = Transport::fixture(provider, vec![repository(44), ok(draft)]);
    let package = member("acme/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "v1").await;

    // Assert
    assert!(matches!(result, Err(Failure::Missing)));
}

#[tokio::test]
async fn bare_tag_has_no_release_fallback() {
    // Arrange
    let provider = Provider::GitHubReleases;
    let ctx = Transport::fixture(
        provider,
        vec![repository(44), (404, HeaderMap::new(), vec![])],
    );
    let package = member("acme/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "v1").await;

    // Assert
    assert!(matches!(result, Err(Failure::Missing)));
    assert_eq!(ctx.requests().len(), 2);
}

#[tokio::test]
async fn replacement_repository_invalidates_a_release() {
    // Arrange
    let provider = Provider::GitHubReleases;
    let ctx = Transport::fixture(
        provider,
        vec![repository(44), ok(release("v1", false)), repository(45)],
    );
    let package = member("acme/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "latest").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
}

#[tokio::test]
async fn latest_rejects_a_prerelease() {
    // Arrange
    let provider = Provider::GitHubReleases;
    let ctx = Transport::fixture(provider, vec![repository(44), ok(release("v2-rc", true))]);
    let package = member("acme/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "latest").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
}

#[tokio::test]
async fn open_vsx_uses_its_own_namespace_version_and_platform() {
    // Arrange
    let provider = Provider::OpenVsx;
    let ctx = Transport::fixture(
        provider,
        vec![ok(json!({
            "namespace":"Acme", "name":"kit", "targetPlatform":"linux-x64", "version":"2.1.3"
        }))],
    );
    let package = member("acme.kit", Some("linux-x64"));

    // Act
    let result = fetch(&ctx, provider, &package, "latest").await.unwrap();

    // Assert
    assert_eq!(
        ctx.requests(),
        ["https://open-vsx.org/api/acme/kit/linux-x64/latest"]
    );
    assert_eq!(result.version, "2.1.3");
    assert_eq!(result.facts.artifacts, ["linux-x64"]);
}

#[tokio::test]
async fn open_vsx_latest_keeps_the_official_prerelease_flag() {
    // Arrange
    let provider = Provider::OpenVsx;
    let ctx = Transport::fixture(
        provider,
        vec![ok(json!({
            "namespace":"acme", "name":"kit", "version":"2.1.3", "preRelease":true
        }))],
    );
    let package = member("acme.kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "latest").await.unwrap();

    // Assert
    assert_eq!(result.facts.evidence, ["prerelease:true"]);
}

#[tokio::test]
async fn open_vsx_missing_platform_has_no_global_fallback() {
    // Arrange
    let provider = Provider::OpenVsx;
    let ctx = Transport::fixture(provider, vec![(404, HeaderMap::new(), vec![])]);
    let package = member("acme.kit", Some("darwin-arm64"));

    // Act
    let result = fetch(&ctx, provider, &package, "2.1.3").await;

    // Assert
    assert!(matches!(result, Err(Failure::Missing)));
    assert_eq!(ctx.requests().len(), 1);
}

#[tokio::test]
async fn open_vsx_rejects_another_publisher() {
    // Arrange
    let provider = Provider::OpenVsx;
    let ctx = Transport::fixture(
        provider,
        vec![ok(json!({
            "namespace":"other", "name":"kit", "version":"2.1.3"
        }))],
    );
    let package = member("acme.kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "2.1.3").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
}

#[tokio::test]
async fn open_vsx_rejects_another_platform() {
    // Arrange
    let provider = Provider::OpenVsx;
    let ctx = Transport::fixture(
        provider,
        vec![ok(json!({
            "namespace":"acme", "name":"kit", "targetPlatform":"linux-x64", "version":"2.1.3"
        }))],
    );
    let package = member("acme.kit", Some("darwin-arm64"));

    // Act
    let result = fetch(&ctx, provider, &package, "2.1.3").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
}

#[tokio::test]
async fn formula_revision_and_deprecation_do_not_change_version() {
    // Arrange
    let provider = Provider::Homebrew;
    let ctx = Transport::fixture(
        provider,
        vec![ok(json!({
            "tap":"homebrew/core", "name":"kit","versions":{"stable":"3.0"},
            "revision":7,"deprecated":true,"disabled":false
        }))],
    );
    let package = member("formula/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "latest").await.unwrap();

    // Assert
    assert_eq!(
        ctx.requests(),
        ["https://formulae.brew.sh/api/formula/kit.json"]
    );
    assert_eq!(result.version, "3.0");
    assert_eq!(result.facts.revision.as_deref(), Some("7"));
    assert!(result.facts.deprecated);
}

fn cask(token: &str, version: &str, disabled: bool) -> Reply {
    ok(json!({
        "tap":"homebrew/cask", "token":token, "version":version,
        "disabled":disabled,"deprecated":false,
        "url":"https://github.com/Acme/Kit/releases/download/v1/kit-1.zip"
    }))
}

#[tokio::test]
async fn cask_preserves_compound_version_without_fetching_artifacts() {
    // Arrange
    let provider = Provider::Homebrew;
    let ctx = Transport::fixture(provider, vec![cask("kit", "3.0,41", false)]);
    let package = member("cask/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "latest").await.unwrap();

    // Assert
    assert_eq!(
        ctx.requests(),
        ["https://formulae.brew.sh/api/cask/kit.json"]
    );
    assert_eq!(result.version, "3.0,41");
    assert!(result.facts.artifacts.is_empty());
    assert!(result.facts.revision.is_none());
}

#[tokio::test]
async fn cask_wrong_token_cannot_qualify() {
    // Arrange
    let provider = Provider::Homebrew;
    let ctx = Transport::fixture(provider, vec![cask("other", "3.0", false)]);
    let package = member("cask/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "3.0").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
}

#[tokio::test]
async fn cask_disabled_is_withdrawn() {
    // Arrange
    let provider = Provider::Homebrew;
    let ctx = Transport::fixture(provider, vec![cask("kit", "3.0", true)]);
    let package = member("cask/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "latest").await;

    // Assert
    assert!(matches!(result, Err(Failure::Withdrawn)));
}

#[tokio::test]
async fn moving_cask_marker_is_not_a_build() {
    // Arrange
    let provider = Provider::Homebrew;
    let ctx = Transport::fixture(provider, vec![cask("kit", "latest", false)]);
    let package = member("cask/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "latest").await;

    // Assert
    assert!(matches!(result, Err(Failure::Missing)));
}

fn server() -> Value {
    json!({
        "server": {
            "name":"org.example/kit","version":"2.0.0",
            "packages":[
                {"registryType":"npm","identifier":"@acme/kit","version":"1.0.0"},
                {"registryType":"pypi","identifier":"Kit_Name","version":"3.0.0"},
                {"registryType":"oci","identifier":"ghcr.io/acme/kit:stable"}
            ],
            "remotes":[{"url":"https://private.invalid"}]
        },
        "_meta":{"io.modelcontextprotocol.registry/official":{
            "status":"deprecated", "isLatest":true
        }}
    })
}

#[tokio::test]
async fn mcp_deprecated_latest_keeps_references_without_discovery() {
    // Arrange
    let provider = Provider::McpRegistry;
    let ctx = Transport::fixture(provider, vec![ok(server())]);
    let package = member("org.example/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "latest").await.unwrap();

    // Assert
    assert_eq!(
        ctx.requests(),
        ["https://registry.modelcontextprotocol.io/v0.1/servers/org.example%2Fkit/versions/latest"]
    );
    assert_eq!(result.version, "2.0.0");
    assert!(result.facts.deprecated);
    assert_eq!(
        result.facts.evidence,
        [
            "ref|ghcr|acme/kit|stable|",
            "ref|npm|@acme/kit|1.0.0|",
            "ref|pypi|kit-name|3.0.0|",
            "status:deprecated"
        ]
    );
}

#[tokio::test]
async fn mcp_unapproved_package_origin_cannot_establish_a_public_reference() {
    // Arrange
    let provider = Provider::McpRegistry;
    let mut record = server();
    record["server"]["packages"] = json!([{
        "registryType":"npm","identifier":"kit","version":"2.0",
        "registryBaseUrl":"https://private.invalid"
    }]);
    let ctx = Transport::fixture(provider, vec![ok(record)]);
    let package = member("org.example/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "2.0.0").await.unwrap();

    // Assert
    assert_eq!(result.facts.evidence, ["status:deprecated"]);
    assert_eq!(ctx.requests().len(), 1);
}

#[tokio::test]
async fn mcp_exact_version_must_match() {
    // Arrange
    let provider = Provider::McpRegistry;
    let ctx = Transport::fixture(provider, vec![ok(server())]);
    let package = member("org.example/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "1.0.0").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
}

#[tokio::test]
async fn mcp_cannot_accept_a_publisher_supplied_status() {
    // Arrange
    let provider = Provider::McpRegistry;
    let mut record = server();
    record["server"]["_meta"] = record["_meta"].take();
    let ctx = Transport::fixture(provider, vec![ok(record)]);
    let package = member("org.example/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "latest").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
}

#[tokio::test]
async fn mcp_conflicting_image_versions_are_rejected() {
    // Arrange
    let provider = Provider::McpRegistry;
    let mut record = server();
    record["server"]["packages"][2]["version"] = json!("2.0.0");
    let ctx = Transport::fixture(provider, vec![ok(record)]);
    let package = member("org.example/kit", None);

    // Act
    let result = fetch(&ctx, provider, &package, "latest").await;

    // Assert
    assert!(matches!(result, Err(Failure::Invalid)));
}

mod images;
