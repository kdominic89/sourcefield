//! Exercise recovery across real adapter, transport and selection boundaries.

use super::{CACHE_CONTROL, HeaderMap, HeaderValue, Provider, Transport, authenticated, tagged};
use crate::providers::collect_enabled;
use serde_json::{Value, json};
use sourcefield_core::{Distribution, Snapshot};

type Response = (u16, HeaderMap, Vec<u8>);

fn response(control: &'static str, body: Value) -> Response {
    let mut fields = tagged("\"control\"");
    fields.insert(CACHE_CONTROL, HeaderValue::from_static(control));

    (200, fields, body.to_string().into_bytes())
}

fn binding(provider: Provider, name: &str) -> Distribution {
    serde_json::from_value(json!({
        "id":"kit-main","domain":"lab","family":"kit","label":"Kit",
        "provider":provider.as_str(),"members":[{"name":name}]
    }))
    .unwrap()
}

/// Exercise the next refresh after a successful read, including the candidate's actual dates.
async fn collect(group: &Distribution, ctx: &Transport, prior: &Snapshot) -> Snapshot {
    let mut candidate = Snapshot::default();
    collect_enabled(
        [group].into_iter(),
        &mut candidate,
        prior,
        false,
        ctx.test_run(),
    )
    .await
    .unwrap();

    candidate
}

fn public_release(control: &'static str) -> Vec<Response> {
    let repo = json!({"id":44,"full_name":"example/ink","private":false,"visibility":"public"});
    let release = json!({
        "url":"https://api.github.com/repos/example/ink/releases/4",
        "id":4,"draft":false,"tag_name":"v1","prerelease":false,
        "published_at":"2026-01-02T03:04:05Z","assets":[]
    });

    vec![
        response(control, repo.clone()),
        response(control, release),
        response(control, repo),
    ]
}

fn throttle() -> Response {
    let mut fields = HeaderMap::new();
    fields.insert("x-ratelimit-remaining", HeaderValue::from_static("0"));
    fields.insert("retry-after", HeaderValue::from_static("7200"));

    (403, fields, vec![])
}

#[tokio::test]
async fn authenticated_public_release_survives_confirmed_throttling() {
    // Arrange
    let provider = Provider::GitHubReleases;
    let group = binding(provider, "example/ink");
    let first = authenticated(provider, public_release("private, max-age=60, s-maxage=60"));
    let prior = collect(&group, &first, &Snapshot::default()).await;
    let limited = authenticated(provider, vec![throttle()]);

    // Act
    let result = collect(&group, &limited, &prior).await;

    // Assert
    let row = &result.observations[0];
    assert_eq!(prior.observations[0].status, "live");
    assert_eq!(row.status, "fallback");
    assert_eq!(row.observed_at, prior.observations[0].observed_at);
    assert_eq!(row.version, "v1");
    assert!(first.run.reads.lock().unwrap().is_empty());
}

#[tokio::test]
async fn repository_visibility_change_forbids_recovery() {
    // Arrange
    let provider = Provider::GitHubReleases;
    let group = binding(provider, "example/ink");
    let first = authenticated(provider, public_release("public"));
    let prior = collect(&group, &first, &Snapshot::default()).await;
    let private = response(
        "private",
        json!({
            "id":44,"full_name":"example/ink","private":true,"visibility":"private"
        }),
    );
    let changed = authenticated(provider, vec![private]);

    // Act
    let result = collect(&group, &changed, &prior).await;

    // Assert
    assert_eq!(result.observations[0].status, "invalid");
    assert!(result.observations[0].version.is_empty());
}

#[tokio::test]
async fn authenticated_read_still_honors_stronger_restrictions() {
    // Arrange
    let provider = Provider::GitHubReleases;
    let group = binding(provider, "example/ink");
    let first = authenticated(provider, public_release("private, no-store"));
    let prior = collect(&group, &first, &Snapshot::default()).await;
    let limited = authenticated(provider, vec![throttle()]);

    // Act
    let result = collect(&group, &limited, &prior).await;

    // Assert
    assert_eq!(prior.observations[0].status, "live");
    assert_eq!(result.observations[0].status, "unavailable");
}

fn nuget(index: &'static str, package: &'static str) -> Transport {
    let service = json!({"resources":[{
        "@type":"SearchQueryService", "@id":"https://azuresearch-usnc.nuget.org/query"
    }]});
    let metadata = json!({"totalHits":1,"data":[{
        "id":"kit.tools","version":"1.0.0","totalDownloads":7,"versions":[{"version":"1.0.0"}]
    }]});

    Transport::fixture(
        Provider::NuGet,
        vec![response(index, service), response(package, metadata)],
    )
}

#[tokio::test]
async fn nuget_routing_index_does_not_expire_the_package() {
    // Arrange
    let group = binding(Provider::NuGet, "Kit.Tools");
    let first = nuget("max-age=21600, must-revalidate", "public");
    let prior = collect(&group, &first, &Snapshot::default()).await;
    let outage = Transport::fixture(Provider::NuGet, vec![(429, HeaderMap::new(), vec![])]);

    // Act
    let result = collect(&group, &outage, &prior).await;

    // Assert
    assert_eq!(result.observations[0].status, "fallback");
    assert_eq!(result.observations[0].facts.metrics[0].value, 7);
    assert_eq!(
        result.observations[0].observed_at,
        prior.observations[0].observed_at
    );
}

#[tokio::test]
async fn nuget_package_revalidation_directive_prevents_recovery() {
    // Arrange
    let group = binding(Provider::NuGet, "Kit.Tools");
    let first = nuget("public", "must-revalidate");
    let prior = collect(&group, &first, &Snapshot::default()).await;
    let outage = Transport::fixture(Provider::NuGet, vec![(429, HeaderMap::new(), vec![])]);

    // Act
    let result = collect(&group, &outage, &prior).await;

    // Assert
    assert_eq!(prior.observations[0].status, "live");
    assert_eq!(result.observations[0].status, "unavailable");
}
