//! Collect configured public metadata with explicit provenance and redacted failures.
#![deny(missing_docs)]
#![forbid(unsafe_code)]

mod diagnostics;
mod images;
mod providers;
mod release_policy;
mod releases;
pub use diagnostics::CollectorWarning;
pub use providers::{collect_distributions, within_acquisition_budget};

use std::collections::{BTreeMap, BTreeSet};

use reqwest::{
    Client, StatusCode,
    header::{ACCEPT, AUTHORIZATION, HeaderMap, HeaderValue, USER_AGENT},
};
use serde::Deserialize;
use serde_json::{Value, json};
use thiserror::Error;
use time::{
    Date, Duration, OffsetDateTime,
    format_description::well_known::{Rfc2822, Rfc3339},
    macros::format_description,
};

use sourcefield_core::{
    AccountSnapshot, ActivityDay, Config, ContributionSnapshot, DataStatus, PackageSnapshot,
    RepositorySnapshot, Snapshot, SnapshotMode, SourceStatus,
};

/// Evidence for an exact Go pin whose own metadata was valid but whose
/// retraction authority returned 404. Never reuse this as a checked fallback.
const GO_RETRACTIONS_UNCHECKED: &str = "go:retractions-unchecked:v1";

/// Whether a Go pin was resolved without the current retraction list.
/// This applies to captured evidence during replay as well as fresh lookups.
pub fn go_retractions_unchecked(facts: &sourcefield_core::ReleaseFacts) -> bool {
    facts
        .evidence
        .iter()
        .any(|fact| fact == GO_RETRACTIONS_UNCHECKED)
}

const GITHUB_API: &str = "https://api.github.com";
const GITHUB_GRAPHQL: &str = "https://api.github.com/graphql";
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

const NUGET_INDEX: &str = "https://api.nuget.org/v3/index.json";
const IMAGE_REGISTRY: &str = "https://ghcr.io";

#[derive(Debug, Error)]
/// Bounded errors; upstream response bodies are never retained.
pub enum CollectorError {
    /// Transport failed, including exhaustion of a confirmed GitHub rate limit.
    #[error("HTTP transport or decoding failed")]
    Client,
    /// An upstream returned a non-success status.
    #[error("upstream HTTP status {status}")]
    Http {
        /// Status without URL or response payload.
        status: StatusCode,
    },
    /// The local clock cannot be represented in the public timestamp format.
    #[error("local time is outside the RFC 3339 range")]
    Timestamp(#[from] time::error::Format),
    /// GraphQL rejected the request.
    #[error("GitHub GraphQL returned errors")]
    GraphQl,
    /// An expected response field was absent or invalid.
    #[error("unexpected API response: {0}")]
    Response(String),
}

impl CollectorError {
    // WHY: Only a transiently missing legacy observation can use the dated cache.
    // Incomplete or contradictory responses remain partial until a successful check.
    fn source_status(&self) -> DataStatus {
        match self {
            Self::Client => DataStatus::Missing,
            Self::Http { status }
                if matches!(status.as_u16(), 408 | 429 | 500 | 502 | 503 | 504) =>
            {
                DataStatus::Missing
            }
            _ => DataStatus::Partial,
        }
    }
}

impl From<reqwest::Error> for CollectorError {
    fn from(_: reqwest::Error) -> Self {
        // Transport errors can contain URLs; public diagnostics keep only the category.
        Self::Client
    }
}

#[derive(Clone)]
/// Public metadata collector with isolated optional aggregate credentials.
pub struct Collector {
    client: Client,
    token: Option<String>,
    private_token: Option<String>,
    github_api: String,
    graphql_api: String,
    nuget_api: String,
    image_registry: String,
}

impl Collector {
    /// Create a collector using a public-metadata token, if supplied.
    pub fn new(token: Option<String>) -> Result<Self, CollectorError> {
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_static(concat!("sourcefield-profile/", env!("CARGO_PKG_VERSION"))),
        );
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/vnd.github+json"),
        );
        headers.insert(
            "X-GitHub-Api-Version",
            HeaderValue::from_static("2022-11-28"),
        );

        let client = Client::builder()
            .default_headers(headers)
            .timeout(std::time::Duration::from_secs(24))
            .connect_timeout(std::time::Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .build()?;

        Ok(Self {
            client,
            token: token.filter(|value| !value.trim().is_empty()),
            private_token: None,
            github_api: GITHUB_API.into(),
            graphql_api: GITHUB_GRAPHQL.into(),
            nuget_api: NUGET_INDEX.into(),
            image_registry: IMAGE_REGISTRY.into(),
        })
    }

    /// Set credentials used exclusively for the explicitly requested owned-private count.
    pub fn with_private_token(mut self, token: Option<String>) -> Self {
        self.private_token = token.filter(|value| !value.trim().is_empty());
        self
    }

    /// Collect configured sources, marking every incomplete source and redacting failures.
    ///
    /// `private_counts` is the caller's already-authorized effective intent. Organizations
    /// never request a private user aggregate, regardless of this flag.
    pub async fn collect(
        &self,
        config: &Config,
        private_counts: bool,
    ) -> Result<Snapshot, CollectorError> {
        self.collect_with_policy_cache(config, private_counts, None)
            .await
    }

    /// Collect fresh observations, optionally using dated policy targets on GitHub failure.
    ///
    /// The cache selects majors to inspect and can restore public account metadata
    /// during a transient outage. Pass no cache for a strict refresh.
    pub async fn collect_with_policy_cache(
        &self,
        config: &Config,
        private_counts: bool,
        policy_cache: Option<&Snapshot>,
    ) -> Result<Snapshot, CollectorError> {
        let mut snapshot = Snapshot {
            mode: SnapshotMode::Live,
            fetched_at: OffsetDateTime::now_utc().format(&Rfc3339)?,
            ..Snapshot::default()
        };

        let collect_user = config.profile.variant == sourcefield_core::ProfileVariant::Personal
            && !config.collection.github_user.is_empty();

        // A failed personal account cannot cancel an independent public distribution.
        // Preserve the legacy total-outage path for an unavailable legacy-only refresh.
        let isolate = |error: &CollectorError| {
            policy_cache.is_some()
                && (error.source_status() == DataStatus::Partial
                    || config.distributions.iter().any(|binding| binding.enabled))
        };

        if collect_user {
            match self
                .fetch_account(&config.collection.github_user, AccountKind::User)
                .await
            {
                Ok(user) => {
                    snapshot.user = user;
                    record(&mut snapshot, "github:user", true);
                }
                Err(error) if isolate(&error) => {
                    record_status(&mut snapshot, "github:user", error.source_status());
                }
                Err(error) => return Err(error),
            }
        }

        for organization in &config.collection.github_organizations {
            match self
                .fetch_account(organization, AccountKind::Organization)
                .await
            {
                Ok(account) => {
                    snapshot.organizations.push(account);
                    record(&mut snapshot, &format!("github:org:{organization}"), true);
                }

                Err(error) => record_status(
                    &mut snapshot,
                    &format!("github:org:{organization}"),
                    error.source_status(),
                ),
            }
        }

        if let Some(cache) = policy_cache {
            sourcefield_core::restore_account_cache(&mut snapshot, cache, config);
        }

        if config.collection.discover_public_repositories {
            let mut repositories = if collect_user {
                let login = &config.collection.github_user;
                let key = format!("github:repositories:{login}");
                match self
                    .list_repositories(login, AccountKind::User, config.collection.repository_limit)
                    .await
                {
                    Ok(inventory) => {
                        record(&mut snapshot, &key, inventory.complete);

                        if !inventory.complete {
                            snapshot
                                .warnings
                                .push(CollectorWarning::RepositoryLimit.to_string());
                        }

                        inventory.repositories
                    }
                    Err(error) if isolate(&error) => {
                        record_status(&mut snapshot, &key, error.source_status());
                        Vec::new()
                    }
                    Err(error) => return Err(error),
                }
            } else {
                Vec::new()
            };

            for organization in &config.collection.github_organizations {
                match self
                    .list_repositories(
                        organization,
                        AccountKind::Organization,
                        config.collection.repository_limit,
                    )
                    .await
                {
                    Ok(mut inventory) => {
                        record(
                            &mut snapshot,
                            &format!("github:repositories:{organization}"),
                            inventory.complete,
                        );

                        if !inventory.complete {
                            snapshot
                                .warnings
                                .push(CollectorWarning::RepositoryLimit.to_string());
                        }

                        repositories.append(&mut inventory.repositories);
                    }
                    Err(_) => record(
                        &mut snapshot,
                        &format!("github:repositories:{organization}"),
                        false,
                    ),
                }
            }

            repositories.retain(|repository| {
                (config.collection.include_forks || !repository.fork)
                    && (config.collection.include_archived || !repository.archived)
            });
            repositories.sort_by(|left, right| left.full_name.cmp(&right.full_name));
            repositories.dedup_by(|left, right| left.full_name == right.full_name);
            snapshot.repositories = repositories;
        }

        if collect_user && config.collection.collect_contributions {
            match self
                .fetch_contributions(&config.collection.github_user)
                .await
            {
                Ok(contributions) => {
                    snapshot.contributions = Some(contributions);
                    record(&mut snapshot, "github:contributions", true);
                }

                _ => record(&mut snapshot, "github:contributions", false),
            }
        }

        if collect_user && private_counts {
            match self
                .fetch_private_count(&config.collection.github_user)
                .await
            {
                Ok(count) => {
                    snapshot.private_repository_count = Some(count);
                    record(&mut snapshot, "github:private-count", true);
                }

                Err(_) => record(&mut snapshot, "github:private-count", false),
            }
        }

        self.collect_image_versions(config, &mut snapshot).await;
        self.collect_release_lines(config, &mut snapshot).await;

        // NuGet's search head can be a prerelease or a different major. Select all
        // maintained majors while each verified page is still available.
        if let Some(cache) = policy_cache {
            sourcefield_core::restore_release_policies(config, &mut snapshot, cache);
        }

        let mut rejected = BTreeSet::new();
        let packages = self
            .collect_registry(config, &mut snapshot, &mut rejected)
            .await;

        for package in config
            .publications
            .iter()
            .flat_map(|publication| &publication.packages)
        {
            let id = package.id.to_ascii_lowercase();
            // The registry can publish a version before providing download statistics.
            // Keep the stricter cache contract separate from live release availability.
            let complete = packages.get(&id).is_some_and(|p| p.version.is_some());

            let key = format!("nuget:{id}");

            if !complete && rejected.contains(&id) {
                record_status(&mut snapshot, &key, DataStatus::Partial);
            } else {
                record(&mut snapshot, &key, complete);
            }
        }

        // Keep the existing merge index through status collection to avoid a second lookup table.
        snapshot.packages = packages.into_values().collect();

        Ok(snapshot)
    }

    /// Count token-visible private repositories owned by the configured user.
    /// Organization repositories are excluded.
    async fn fetch_private_count(&self, login: &str) -> Result<u32, CollectorError> {
        let token = self
            .private_token
            .as_ref()
            .ok_or_else(|| CollectorError::Response("private-count credentials missing".into()))?;

        let query = concat!(
            "query($login:String!){user(login:$login){",
            "repositories(first:1,privacy:PRIVATE,ownerAffiliations:[OWNER]){totalCount}}}"
        );

        let body = json!({"query": query, "variables": {"login": login}});
        let request = self
            .client
            .post(&self.graphql_api)
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .json(&body);
        let response = send_read_request(request).await?;

        let value: Value = decode(response).await?;
        if value.get("errors").is_some() {
            return Err(CollectorError::GraphQl);
        }

        value
            .pointer("/data/user/repositories/totalCount")
            .and_then(Value::as_u64)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or_else(|| CollectorError::Response("invalid private count".into()))
    }

    /// Bind account metrics to the requested login, including redirected API responses.
    async fn fetch_account(
        &self,
        login: &str,
        kind: AccountKind,
    ) -> Result<AccountSnapshot, CollectorError> {
        let endpoint = match kind {
            AccountKind::User => format!("/users/{login}"),
            AccountKind::Organization => format!("/orgs/{login}"),
        };

        let value: GithubAccount = self.get_github(&endpoint).await?;

        if value.login.is_empty() || !value.login.eq_ignore_ascii_case(login) {
            return Err(CollectorError::Response(
                "GitHub account identity mismatch".into(),
            ));
        }

        Ok(AccountSnapshot {
            login: value.login,
            display_name: value.name,
            profile_url: Some(value.html_url),
            public_repositories: value.public_repos,
            followers: match (kind, value.followers) {
                (AccountKind::User, None) => {
                    return Err(CollectorError::Response(
                        "missing user follower count".into(),
                    ));
                }
                (_, followers) => followers.unwrap_or(0),
            },
        })
    }

    async fn list_repositories(
        &self,
        login: &str,
        kind: AccountKind,
        limit: usize,
    ) -> Result<RepositoryInventory, CollectorError> {
        let base = match kind {
            AccountKind::User => format!("/users/{login}/repos?type=owner&sort=pushed"),
            AccountKind::Organization => format!("/orgs/{login}/repos?type=public&sort=pushed"),
        };

        let mut repositories = Vec::new();
        let maximum = limit.clamp(1, 1_000);
        let mut complete = false;

        for page in 1..=10 {
            let endpoint = format!("{base}&per_page=100&page={page}");
            let values: Vec<GithubRepository> = self.get_github(&endpoint).await?;
            let page_size = values.len();

            if page_size > 100
                || values
                    .iter()
                    .any(|value| !value.owner.login.eq_ignore_ascii_case(login) || value.private)
            {
                return Err(CollectorError::Response(
                    "invalid public repository page".into(),
                ));
            }

            repositories.extend(values.into_iter().map(RepositorySnapshot::from));
            // A full final page cannot prove exhaustion; reaching either bound is incomplete.
            complete = page_size < 100 && repositories.len() <= maximum;

            if page_size < 100 || repositories.len() >= maximum {
                break;
            }
        }

        repositories.truncate(maximum);

        Ok(RepositoryInventory {
            repositories,
            complete,
        })
    }

    /// Discover the registry once and merge inventories by normalized ID without quadratic scans.
    async fn collect_registry(
        &self,
        config: &Config,
        snapshot: &mut Snapshot,
        rejected: &mut BTreeSet<String>,
    ) -> BTreeMap<String, PackageSnapshot> {
        if config.publications.is_empty() {
            return BTreeMap::new();
        }

        let owners = config
            .publications
            .iter()
            .filter_map(|group| sourcefield_core::publication_owner(config, group))
            .map(str::to_ascii_lowercase)
            .collect::<BTreeSet<_>>();

        let endpoint = match self.nuget_search_endpoint().await {
            Ok(endpoint) => endpoint,
            Err(error) => {
                let status = error.source_status();
                record_status(snapshot, "nuget:service-index", status);

                if status == DataStatus::Partial {
                    rejected.extend(
                        config
                            .publications
                            .iter()
                            .flat_map(|group| &group.packages)
                            .map(|package| package.id.to_ascii_lowercase()),
                    );
                }

                for owner in owners {
                    record_status(snapshot, &format!("nuget:owner:{owner}"), status);
                }

                return BTreeMap::new();
            }
        };

        let packages = self
            .collect_packages(
                config,
                &mut snapshot.warnings,
                rejected,
                &endpoint,
                &mut snapshot.release_lines,
            )
            .await;

        let mut packages = packages
            .into_iter()
            .map(|package| (package.id.to_ascii_lowercase(), package))
            .collect::<BTreeMap<_, _>>();

        for owner in owners {
            match self
                .discover_packages(config, &owner, Some(&endpoint), &mut snapshot.release_lines)
                .await
            {
                Ok(inventory) => {
                    packages.extend(
                        inventory
                            .into_iter()
                            .map(|package| (package.id.to_ascii_lowercase(), package)),
                    );
                    record(snapshot, &format!("nuget:owner:{owner}"), true);
                }

                Err(error) => record_status(
                    snapshot,
                    &format!("nuget:owner:{owner}"),
                    error.source_status(),
                ),
            }
        }

        packages
    }

    async fn collect_packages(
        &self,
        config: &Config,
        warnings: &mut Vec<String>,
        rejected: &mut BTreeSet<String>,
        endpoint: &str,
        lines: &mut sourcefield_core::ReleaseLines,
    ) -> Vec<PackageSnapshot> {
        let mut versions = releases::VerifiedVersions::default();
        let mut seen = BTreeSet::new();
        let mut packages = Vec::new();

        // Carry the owner with each package so lookup never scans other publication groups.
        let configured = config.publications.iter().flat_map(|group| {
            let owner = sourcefield_core::publication_owner(config, group);

            group
                .packages
                .iter()
                .map(move |package| (package, owner, group))
        });

        for (package, expected_owner, group) in configured {
            if !seen.insert(package.id.to_ascii_lowercase()) {
                continue;
            }

            let request = self.client.get(endpoint).query(&[
                ("q", format!("packageid:{}", package.id)),
                ("prerelease", "true".to_string()),
                ("semVerLevel", "2.0.0".to_string()),
                ("take", "1".to_string()),
            ]);

            let history = !lines.is_empty()
                && sourcefield_core::release_repository(config, group)
                    .is_some_and(|repository| lines.contains_key(repository));

            let response = match send_read_request(request).await {
                Ok(response) => decode_search(response, history).await,
                Err(error) => Err(error),
            };

            match response {
                Ok(result) => {
                    if let Some(found) = result.data.into_iter().find(|value| {
                        value.id.eq_ignore_ascii_case(&package.id)
                            && !value.version.is_empty()
                            && expected_owner.is_none_or(|owner| value.owners.contains(owner))
                    }) {
                        versions.observe(config, group, &found, lines);
                        packages.push(PackageSnapshot {
                            id: package.id.clone(),
                            owner: expected_owner.map(str::to_owned),
                            version: Some(found.version),
                            total_downloads: found.total_downloads,
                            updated_at: None,
                            url: Some(package.url.clone()),
                        });
                    } else {
                        rejected.insert(package.id.to_ascii_lowercase());
                        warnings.push(CollectorWarning::NugetNoExactMatch(&package.id).to_string());
                        packages.push(PackageSnapshot {
                            id: package.id.clone(),
                            url: Some(package.url.clone()),
                            ..PackageSnapshot::default()
                        });
                    }
                }

                Err(error) => {
                    if error.source_status() == DataStatus::Partial {
                        rejected.insert(package.id.to_ascii_lowercase());
                    }

                    warnings
                        .push(CollectorWarning::NugetMetadataUnavailable(&package.id).to_string());
                }
            }
        }

        versions.commit(lines);
        packages.sort_by(|left, right| left.id.cmp(&right.id));
        packages
    }

    /// Enumerate the exact NuGet owner and admit only configured package families.
    /// Pagination fails closed so a truncated inventory never masquerades as complete.
    async fn discover_packages(
        &self,
        config: &Config,
        owner: &str,
        endpoint: Option<&str>,
        lines: &mut sourcefield_core::ReleaseLines,
    ) -> Result<Vec<PackageSnapshot>, CollectorError> {
        let mut versions = releases::VerifiedVersions::default();

        // Reuse one discovery result for the whole collection, while focused probes can resolve their own.
        let discovered;
        let endpoint = if let Some(endpoint) = endpoint {
            endpoint
        } else {
            discovered = self.nuget_search_endpoint().await?;
            &discovered
        };

        let mut packages = Vec::new();
        let mut seen = BTreeSet::new();
        let mut skip = 0;
        let mut expected_total = None;
        let mut pages = 0;

        loop {
            // WHY: A page can contain fewer than 100 entries without exhausting the inventory.
            if pages == 64 {
                return Err(CollectorError::Response("NuGet page limit exceeded".into()));
            }

            pages += 1;
            let request = self.client.get(endpoint).query(&[
                ("q", format!("owner:{owner}")),
                ("prerelease", "true".into()),
                ("semVerLevel", "2.0.0".into()),
                ("skip", skip.to_string()),
                ("take", "100".into()),
            ]);
            let response = send_read_request(request).await?;

            let result = decode_search(response, !lines.is_empty()).await?;
            let total = result
                .total_hits
                .ok_or_else(|| CollectorError::Response("NuGet totalHits missing".into()))?;

            if expected_total.is_some_and(|expected| expected != total)
                || total > 1000
                || skip + result.data.len() > total
                || result.data.len() > 100
                || (result.data.is_empty() && skip < total)
            {
                return Err(CollectorError::Response(
                    "NuGet inventory incomplete".into(),
                ));
            }

            expected_total = Some(total);
            let count = result.data.len();
            for package in result.data {
                if !seen.insert(package.id.to_ascii_lowercase()) {
                    return Err(CollectorError::Response(
                        "NuGet duplicate page entry".into(),
                    ));
                }

                if !package.owners.contains(owner) {
                    continue;
                }

                if !sourcefield_core::valid_package_id(&package.id) {
                    return Err(CollectorError::Response("invalid NuGet package ID".into()));
                }

                let Some(group) = config.publications.iter().find(|group| {
                    sourcefield_core::publication_owner(config, group)
                        .is_some_and(|expected| expected.eq_ignore_ascii_case(owner))
                        && sourcefield_core::package_matches(group, &package.id)
                }) else {
                    continue;
                };

                if package.version.is_empty() {
                    return Err(CollectorError::Response(
                        "invalid NuGet package metadata".into(),
                    ));
                }

                versions.observe(config, group, &package, lines);
                packages.push(PackageSnapshot {
                    url: Some(format!("https://www.nuget.org/packages/{}/", package.id)),
                    id: package.id,
                    owner: Some(owner.to_string()),
                    version: Some(package.version),
                    total_downloads: package.total_downloads,
                    updated_at: None,
                });
            }

            skip += count;
            if skip >= total {
                break;
            }
        }

        versions.commit(lines);

        Ok(packages)
    }

    /// Resolve the versioned NuGet search resource from the authoritative service index.
    async fn nuget_search_endpoint(&self) -> Result<String, CollectorError> {
        let response = send_read_request(self.client.get(&self.nuget_api)).await?;
        let index: Value = decode(response).await?;
        let endpoint = providers::nuget::search_resource(&index)
            .ok_or_else(|| CollectorError::Response("NuGet search resource missing".into()))?;

        let parsed = reqwest::Url::parse(endpoint)
            .map_err(|_| CollectorError::Response("invalid NuGet resource URL".into()))?;

        if !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.fragment().is_some()
        {
            return Err(CollectorError::Response(
                "invalid NuGet resource URL".into(),
            ));
        }

        if parsed.scheme() != "https" {
            // Unit fixtures serve plain HTTP; production builds admit only HTTPS resources.
            #[cfg(test)]
            if self.is_local_http_fixture(&parsed) {
                return Ok(endpoint.to_string());
            }

            return Err(CollectorError::Response(
                "NuGet resource requires HTTPS".into(),
            ));
        }

        if !providers::nuget::approved_search(&parsed) {
            return Err(CollectorError::Response(
                "unapproved NuGet search origin".into(),
            ));
        }

        Ok(endpoint.to_string())
    }

    /// Permit only the exact loopback HTTP origin owned by the unit fixture.
    #[cfg(test)]
    fn is_local_http_fixture(&self, resource: &reqwest::Url) -> bool {
        reqwest::Url::parse(&self.nuget_api).is_ok_and(|index| {
            index.scheme() == "http"
                && index.host_str() == Some("127.0.0.1")
                && resource.scheme() == "http"
                && resource.origin() == index.origin()
        })
    }

    async fn fetch_contributions(
        &self,
        login: &str,
    ) -> Result<ContributionSnapshot, CollectorError> {
        if self.token.is_none() {
            return Err(CollectorError::Response(
                "contribution credentials missing".into(),
            ));
        }

        let to = OffsetDateTime::now_utc();
        let from = to - Duration::days(364);
        let query = r#"
query SourcefieldProfile($login: String!, $from: DateTime!, $to: DateTime!) {
  user(login: $login) {
    contributionsCollection(from: $from, to: $to) {
      totalCommitContributions
      totalIssueContributions
      totalPullRequestContributions
      totalPullRequestReviewContributions
      restrictedContributionsCount
      contributionCalendar {
        totalContributions
        weeks {
          contributionDays {
            date
            contributionCount
            contributionLevel
          }
        }
      }
    }
  }
}

"#;

        let body = json!({
            "query": query,
            "variables": {
                "login": login,
                "from": from.format(&Rfc3339)?,
                "to": to.format(&Rfc3339)?,
            }
        });

        let response =
            send_read_request(self.authorized(self.client.post(&self.graphql_api).json(&body)))
                .await?;

        let value: Value = decode(response).await?;
        if value.get("errors").is_some() {
            return Err(CollectorError::GraphQl);
        }

        let user = value
            .pointer("/data/user")
            .ok_or_else(|| CollectorError::Response("missing GraphQL user".to_string()))?;

        let collection = user.get("contributionsCollection").ok_or_else(|| {
            CollectorError::Response("missing contributionsCollection".to_string())
        })?;

        for path in [
            "/contributionCalendar/totalContributions",
            "/totalCommitContributions",
            "/totalIssueContributions",
            "/totalPullRequestContributions",
            "/totalPullRequestReviewContributions",
            "/restrictedContributionsCount",
        ] {
            if collection
                .pointer(path)
                .and_then(Value::as_u64)
                .and_then(|value| u32::try_from(value).ok())
                .is_none()
            {
                return Err(CollectorError::Response(
                    "invalid contribution counter".into(),
                ));
            }
        }

        if collection
            .pointer("/contributionCalendar/weeks")
            .and_then(Value::as_array)
            .is_none()
        {
            return Err(CollectorError::Response(
                "missing contribution calendar".into(),
            ));
        }

        let mut days = Vec::new();
        for week in collection
            .pointer("/contributionCalendar/weeks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let values = week
                .get("contributionDays")
                .and_then(Value::as_array)
                .ok_or_else(|| CollectorError::Response("missing contribution days".into()))?;

            for day in values {
                let date = day
                    .get("date")
                    .and_then(Value::as_str)
                    .filter(|date| {
                        Date::parse(date, format_description!("[year]-[month]-[day]")).is_ok()
                    })
                    .ok_or_else(|| CollectorError::Response("invalid contribution date".into()))?;

                let count = day
                    .get("contributionCount")
                    .and_then(Value::as_u64)
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| CollectorError::Response("invalid contribution count".into()))?;

                let level = day
                    .get("contributionLevel")
                    .and_then(Value::as_str)
                    .filter(|value| {
                        matches!(
                            *value,
                            "NONE"
                                | "FIRST_QUARTILE"
                                | "SECOND_QUARTILE"
                                | "THIRD_QUARTILE"
                                | "FOURTH_QUARTILE"
                        )
                    })
                    .ok_or_else(|| CollectorError::Response("invalid contribution level".into()))?;

                days.push(ActivityDay {
                    date: date.to_string(),
                    count,
                    level: contribution_level(level),
                });
            }
        }

        days.sort_by(|left, right| left.date.cmp(&right.date));

        let contributions = ContributionSnapshot {
            total: u32_at(collection.pointer("/contributionCalendar/totalContributions")),
            commits: u32_at(collection.get("totalCommitContributions")),
            issues: u32_at(collection.get("totalIssueContributions")),
            pull_requests: u32_at(collection.get("totalPullRequestContributions")),
            reviews: u32_at(collection.get("totalPullRequestReviewContributions")),
            restricted: u32_at(collection.get("restrictedContributionsCount")),
            days,
        };

        Ok(contributions)
    }

    async fn get_github<T: for<'de> Deserialize<'de>>(
        &self,
        endpoint: &str,
    ) -> Result<T, CollectorError> {
        let url = format!("{}{endpoint}", self.github_api);
        let response = self.github_response(self.client.get(&url)).await?;
        decode(response).await
    }

    /// Preserve the transient classification before losing rate-limit response headers.
    async fn github_response(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, CollectorError> {
        let response = send_read_request(self.authorized(request)).await?;

        // The retry budget is exhausted. An ordinary 403 still goes through the
        // access-denied path and must never authorize a cached observation.
        if github_throttle(response.status(), response.headers()) {
            return Err(CollectorError::Client);
        }

        Ok(response)
    }

    fn authorized(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        if let Some(token) = &self.token {
            request.header(AUTHORIZATION, format!("Bearer {token}"))
        } else {
            request
        }
    }
}

/// Bounded inventory with explicit evidence of pagination exhaustion.
#[derive(Debug)]
struct RepositoryInventory {
    repositories: Vec<RepositorySnapshot>,
    complete: bool,
}

/// Send an idempotent read request with bounded transient retries and redacted errors.
///
/// Callers must supply GET requests or read-only GraphQL queries using clients with
/// redirects disabled. Requests retain their original URL and headers across retries.
/// Three attempts share a 24-second deadline, including server-directed waits. A delay
/// that does not fit is never shortened; the last response is returned to the caller.
///
/// Server delay handling follows GitHub's [rate-limit guidance](https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api).
pub async fn send_read_request(
    request: reqwest::RequestBuilder,
) -> Result<reqwest::Response, CollectorError> {
    send_with_policy(request, RetryPolicy::default()).await
}

#[derive(Clone, Copy)]
struct RetryPolicy {
    budget: std::time::Duration,
    initial_delay: std::time::Duration,
    attempts: u32,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            budget: std::time::Duration::from_secs(24),
            initial_delay: std::time::Duration::from_millis(250),
            attempts: 3,
        }
    }
}

/// Retry only transport failures and explicitly classified transient HTTP responses.
async fn send_with_policy(
    request: reqwest::RequestBuilder,
    policy: RetryPolicy,
) -> Result<reqwest::Response, CollectorError> {
    let deadline = tokio::time::Instant::now() + policy.budget;

    for attempt in 0..policy.attempts {
        let attempt_request =
            request_with_remaining_budget(&request, deadline, tokio::time::Instant::now())?;

        providers::charge_legacy_attempt()?;
        let result = attempt_request.send().await;
        let fallback_delay = policy.initial_delay.saturating_mul(1_u32 << attempt);
        let delay = match &result {
            Ok(response) => retry_delay(response.status(), response.headers(), fallback_delay),
            Err(error) if providers::transient(error) => Some(fallback_delay),
            Err(_) => None,
        };

        if attempt + 1 == policy.attempts || delay.is_none() {
            return result.map_err(CollectorError::from);
        }

        let delay = delay.ok_or(CollectorError::Client)?;

        // Keep enough time for a real next attempt; never cap Retry-After or reset delays.
        if delay >= deadline.saturating_duration_since(tokio::time::Instant::now()) {
            return result.map_err(CollectorError::from);
        }

        drop(result);
        tokio::time::sleep(delay).await;
    }

    Err(CollectorError::Client)
}

/// Admit one attempt using the original deadline, including time spent on earlier responses.
fn request_with_remaining_budget(
    request: &reqwest::RequestBuilder,
    deadline: tokio::time::Instant,
    now: tokio::time::Instant,
) -> Result<reqwest::RequestBuilder, CollectorError> {
    let remaining = deadline.saturating_duration_since(now);

    if remaining.is_zero() {
        return Err(CollectorError::Client);
    }

    // Reqwest carries this timeout into body reads; headers cannot reset the shared budget.
    let attempt = request
        .try_clone()
        .ok_or(CollectorError::Client)?
        .timeout(remaining);

    Ok(attempt)
}

/// Only explicit GitHub throttling signals can distinguish a recoverable 403
/// from an access denial. Secondary limits can leave primary quota available.
fn github_throttle(status: StatusCode, headers: &HeaderMap) -> bool {
    status == StatusCode::FORBIDDEN
        && (exhausted_quota(headers)
            || headers.get("retry-after").is_some_and(|value| {
                retry_after(value, OffsetDateTime::now_utc().unix_timestamp()).is_some()
            }))
}

fn exhausted_quota(headers: &HeaderMap) -> bool {
    headers
        .get("x-ratelimit-remaining")
        .is_some_and(|value| value == "0")
}

/// Parse the same server delay for both retry scheduling and secondary-limit admission.
fn retry_after(value: &HeaderValue, now: i64) -> Option<std::time::Duration> {
    let value = value.to_str().ok()?;
    let seconds = if let Ok(seconds) = value.parse::<u64>() {
        seconds
    } else {
        OffsetDateTime::parse(value, &Rfc2822)
            .ok()?
            .unix_timestamp()
            .saturating_sub(now)
            .max(0) as u64
    };

    Some(std::time::Duration::from_secs(seconds))
}

/// Interpret server retry instructions conservatively, without logging headers or bodies.
fn retry_delay(
    status: StatusCode,
    headers: &HeaderMap,
    fallback: std::time::Duration,
) -> Option<std::time::Duration> {
    retry_delay_at(
        status,
        headers,
        fallback,
        OffsetDateTime::now_utc().unix_timestamp(),
    )
}

/// Evaluate every server timestamp against one instant, avoiding clock drift between headers.
fn retry_delay_at(
    status: StatusCode,
    headers: &HeaderMap,
    fallback: std::time::Duration,
    now: i64,
) -> Option<std::time::Duration> {
    let rate_limited = exhausted_quota(headers);
    let has_retry_after = headers.contains_key("retry-after");
    let eligible = matches!(status.as_u16(), 408 | 429 | 500 | 502 | 503 | 504)
        || (status == StatusCode::FORBIDDEN && (rate_limited || has_retry_after));

    if !eligible {
        return None;
    }

    let mut delay = match headers.get("retry-after") {
        Some(value) => Some(retry_after(value, now)?),
        None => None,
    };

    if rate_limited {
        let reset = headers
            .get("x-ratelimit-reset")?
            .to_str()
            .ok()?
            .parse::<i64>()
            .ok()?;
        let seconds = reset.saturating_sub(now).max(0) as u64;
        let reset_delay = std::time::Duration::from_secs(seconds);
        delay = Some(delay.map_or(reset_delay, |delay| delay.max(reset_delay)));
    }

    // GitHub secondary limits require at least a minute when the server supplies no deadline.
    if status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::FORBIDDEN {
        return Some(delay.unwrap_or(std::time::Duration::from_secs(60)));
    }

    Some(delay.unwrap_or(fallback))
}

#[derive(Debug, Clone, Copy)]
enum AccountKind {
    User,
    Organization,
}

#[derive(Debug, Deserialize)]
struct GithubAccount {
    login: String,
    name: Option<String>,
    html_url: String,
    public_repos: u32,
    #[serde(default)]
    followers: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct GithubOwner {
    login: String,
}

#[derive(Debug, Deserialize)]
struct GithubRepository {
    #[serde(default)]
    private: bool,
    owner: GithubOwner,
    name: String,
    full_name: String,
    html_url: String,
    description: Option<String>,
    language: Option<String>,
    #[serde(default)]
    topics: Vec<String>,
    #[serde(default)]
    stargazers_count: u32,
    #[serde(default)]
    forks_count: u32,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    fork: bool,
    pushed_at: Option<String>,
}

impl From<GithubRepository> for RepositorySnapshot {
    fn from(value: GithubRepository) -> Self {
        Self {
            owner: value.owner.login,
            name: value.name,
            full_name: value.full_name,
            url: value.html_url,
            description: value.description,
            primary_language: value.language,
            topics: value.topics,
            stars: value.stargazers_count,
            forks: value.forks_count,
            archived: value.archived,
            fork: value.fork,
            pushed_at: value.pushed_at,
        }
    }
}

#[derive(Debug, Deserialize)]
struct NugetSearchResponse<History = Vec<NugetVersion>> {
    #[serde(default, rename = "totalHits")]
    total_hits: Option<usize>,
    #[serde(default)]
    data: Vec<NugetPackage<History>>,
}

#[derive(Debug, Deserialize)]
struct NugetPackage<History = Vec<NugetVersion>> {
    #[serde(default)]
    owners: NugetOwners,
    id: String,
    version: String,
    #[serde(default)]
    versions: History,
    #[serde(default, rename = "totalDownloads")]
    total_downloads: Option<u64>,
}

/// Search returns version entries inline. Their URLs and download metadata are unnecessary.
#[derive(Debug, Deserialize)]
struct NugetVersion {
    version: String,
}

/// Keep the original search contract when no policy needs version history. Ignoring the
/// field avoids allocating every historical version and tolerates unrelated wire changes.
async fn decode_search(
    response: reqwest::Response,
    history: bool,
) -> Result<NugetSearchResponse, CollectorError> {
    if history {
        return decode(response).await;
    }

    let result: NugetSearchResponse<serde::de::IgnoredAny> = decode(response).await?;
    let data = result
        .data
        .into_iter()
        .map(|package| NugetPackage {
            owners: package.owners,
            id: package.id,
            version: package.version,
            versions: Vec::new(),
            total_downloads: package.total_downloads,
        })
        .collect();

    Ok(NugetSearchResponse {
        total_hits: result.total_hits,
        data,
    })
}

/// NuGet exposes owner names as either a string or an array.
#[derive(Debug, Default, Deserialize)]
#[serde(untagged)]
enum NugetOwners {
    Names(Vec<String>),
    Name(String),
    #[default]
    Missing,
}

impl NugetOwners {
    fn contains(&self, owner: &str) -> bool {
        match self {
            Self::Names(names) => names.iter().any(|name| name.eq_ignore_ascii_case(owner)),
            Self::Name(name) => name.eq_ignore_ascii_case(owner),
            Self::Missing => false,
        }
    }
}

async fn decode<T: for<'de> Deserialize<'de>>(
    response: reqwest::Response,
) -> Result<T, CollectorError> {
    let bytes = bounded_body(response, MAX_RESPONSE_BYTES).await?;

    serde_json::from_slice(&bytes)
        .map_err(|_| CollectorError::Response("invalid response JSON".into()))
}

/// Enforce the caller's document budget for declared lengths and chunked responses alike.
async fn bounded_body(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, CollectorError> {
    let status = response.status();
    if !status.is_success() {
        return Err(CollectorError::Http { status });
    }

    if response
        .content_length()
        .is_some_and(|length| length > limit as u64)
    {
        return Err(CollectorError::Response(
            "response exceeds size limit".into(),
        ));
    }

    // Bound incremental reads even when the peer omits Content-Length or uses chunked transfer.
    let mut bytes = Vec::new();

    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > limit.saturating_sub(bytes.len()) {
            return Err(CollectorError::Response(
                "response exceeds size limit".into(),
            ));
        }

        bytes.extend_from_slice(&chunk);
    }

    Ok(bytes)
}

fn contribution_level(value: &str) -> u8 {
    match value {
        "FIRST_QUARTILE" => 1,
        "SECOND_QUARTILE" => 2,
        "THIRD_QUARTILE" => 3,
        "FOURTH_QUARTILE" => 4,
        _ => 0,
    }
}

fn u32_at(value: Option<&Value>) -> u32 {
    value.and_then(Value::as_u64).unwrap_or_default() as u32
}

/// Publish a stable source code instead of untrusted upstream diagnostics.
fn record(snapshot: &mut Snapshot, source: &str, complete: bool) {
    record_status(
        snapshot,
        source,
        if complete {
            DataStatus::Live
        } else {
            DataStatus::Missing
        },
    );
}

fn record_status(snapshot: &mut Snapshot, source: &str, status: DataStatus) {
    snapshot.sources.push(SourceStatus {
        source: source.into(),
        status,
    });

    if status != DataStatus::Live {
        snapshot.mode = SnapshotMode::Partial;
        snapshot
            .warnings
            .push(CollectorWarning::SourceUnavailable(source).to_string());
    }
}

#[cfg(test)]
mod tests {
    mod images;
    mod releases;

    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        sync::{Arc, Mutex},
        thread,
    };

    /// Bound accept and subsequent socket I/O so a failed request cannot strand a join.
    pub(crate) fn accept_fixture(listener: &TcpListener) -> Option<std::net::TcpStream> {
        listener.set_nonblocking(true).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);

        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    // Some platforms inherit O_NONBLOCK from the listener; use bounded blocking I/O.
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                        .unwrap();
                    stream
                        .set_write_timeout(Some(std::time::Duration::from_secs(2)))
                        .unwrap();

                    return Some(stream);
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    if std::time::Instant::now() >= deadline {
                        return None;
                    }

                    thread::sleep(std::time::Duration::from_millis(1));
                }
                Err(error) => panic!("fixture accept failed: {error}"),
            }
        }
    }

    /// Minimal real HTTP fixture; captured requests prove credential and query boundaries.
    fn fixture(
        responses: Vec<(u16, String)>,
    ) -> (String, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
        fixture_with_headers(responses, "")
    }

    fn fixture_with_headers(
        responses: Vec<(u16, String)>,
        headers: &'static str,
    ) -> (String, Arc<Mutex<Vec<String>>>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&requests);
        let fixture_endpoint = endpoint.clone();
        let worker = thread::spawn(move || {
            for (status, body) in responses {
                let body = body.replace("FIXTURE_ENDPOINT", &fixture_endpoint);

                let Some(mut stream) = accept_fixture(&listener) else {
                    return;
                };
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                    .unwrap();
                stream
                    .set_write_timeout(Some(std::time::Duration::from_secs(2)))
                    .unwrap();
                let mut bytes = Vec::new();

                loop {
                    let mut chunk = [0; 4096];
                    let count = stream.read(&mut chunk).unwrap();
                    if count == 0 {
                        break;
                    }

                    bytes.extend_from_slice(&chunk[..count]);
                    if let Some(end) = bytes.windows(4).position(|value| value == b"\r\n\r\n") {
                        let header = String::from_utf8_lossy(&bytes[..end]).to_lowercase();
                        let length = header
                            .lines()
                            .find_map(|line| {
                                line.strip_prefix("content-length:")
                                    .and_then(|value| value.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);

                        if bytes.len() >= end + 4 + length {
                            break;
                        }
                    }
                }

                captured
                    .lock()
                    .unwrap()
                    .push(String::from_utf8(bytes).unwrap());
                let _ = write!(
                    stream,
                    concat!(
                        "HTTP/1.1 {} Fixture\r\nContent-Type: application/json\r\n",
                        "{}Content-Length: {}\r\nConnection: close\r\n\r\n{}"
                    ),
                    status,
                    headers,
                    body.len(),
                    body
                );
            }
        });

        (endpoint, requests, worker)
    }

    /// Synthetic authored input keeps tests independent from either real consumer profile.
    fn full_config() -> Config {
        serde_json::from_value(json!({
            "schema_version": 1,
            "profile": {
                "variant": "personal", "username": "owner", "display_name": "Owner",
                "organization": "example-labs", "headline": "Tools", "tagline": "Tools",
                "pages_url": "https://example.invalid", "source_url": "https://github.com/owner/profile"
            },
            "collection": {"github_user":"owner", "nuget_owner":"example-labs"},
            "render": {"width":1200,"height":1200},
            "publications":[{
                "id":"safe-migrations", "label":"Example.Migrations", "surface_label":"Migrations",
                "domain":"example-labs", "registry":"nuget", "anchor":[100,100], "summary":"Tools",
                "discovery_prefixes":["Example.Migrations"],
                "packages":[{"id":"Example.Caching", "family":"Caching", "url":"https://www.nuget.org/packages/Example.Caching"}]
            }]
        })).unwrap()
    }

    fn config() -> Config {
        let mut config = full_config();
        config.collection.github_organizations.clear();
        config.collection.discover_public_repositories = false;
        config.collection.collect_contributions = false;
        config.collection.collect_private_repository_count = true;
        config.publications.clear();
        config.collection.nuget_owner = None;

        config
    }

    fn account() -> String {
        json!({
            "login": "owner",
            "name": null,
            "html_url": "https://github.com/owner",
            "public_repos": 2,
            "followers": 0
        })
        .to_string()
    }

    /// Organization fixtures must identify the organization requested by the collector.
    fn organization_account() -> String {
        account().replace("owner", "example-labs")
    }

    #[tokio::test]
    async fn account_identity_accepts_case_variations() {
        let (endpoint, _, worker) = fixture(vec![(200, account())]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let result = collector.fetch_account("Owner", AccountKind::User).await;

        worker.join().unwrap();
        assert_eq!(result.unwrap().login, "owner");
    }

    #[tokio::test]
    async fn account_identity_rejects_another_user_without_logging_the_login() {
        let (endpoint, _, worker) = fixture(vec![(200, account())]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let result = collector
            .fetch_account("different", AccountKind::User)
            .await;

        worker.join().unwrap();
        assert!(matches!(
            result,
            Err(CollectorError::Response(reason)) if reason == "GitHub account identity mismatch"
        ));
    }

    #[tokio::test]
    async fn account_identity_rejects_an_empty_organization_login() {
        let body = account().replace("owner", "");
        let (endpoint, _, worker) = fixture(vec![(200, body)]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let result = collector
            .fetch_account("labs", AccountKind::Organization)
            .await;

        worker.join().unwrap();
        assert!(matches!(
            result,
            Err(CollectorError::Response(reason)) if reason == "GitHub account identity mismatch"
        ));
    }

    /// The request identifies the actual crate version without a second maintained pin.
    #[tokio::test]
    async fn user_agent_tracks_the_package_version() {
        let (endpoint, requests, worker) = fixture(vec![(200, account())]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let result = collector.fetch_account("owner", AccountKind::User).await;

        worker.join().unwrap();
        assert!(result.is_ok());
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].lines().any(|line| {
            line.eq_ignore_ascii_case(concat!(
                "user-agent: sourcefield-profile/",
                env!("CARGO_PKG_VERSION")
            ))
        }));
    }

    /// Neither an upstream payload nor its sensitive URL may enter a decode diagnostic.
    #[tokio::test]
    async fn malformed_body_diagnostic_excludes_url_and_payload() {
        let (endpoint, _, worker) = fixture(vec![(200, "never-log-payload".into())]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let result = collector
            .get_github::<Value>("/private-path?credential=never-log-secret")
            .await;

        worker.join().unwrap();
        assert_eq!(
            result.unwrap_err().to_string(),
            "unexpected API response: invalid response JSON"
        );
    }

    /// A local service index still rejects non-HTTP resource schemes.
    #[tokio::test]
    async fn mock_index_rejects_non_http_loopback_resource() {
        let resource = "ftp://127.0.0.1/query";

        let (result, request_count) = resolve_fixture_resource(resource).await;

        assert_eq!(
            result.unwrap_err().to_string(),
            "unexpected API response: NuGet resource requires HTTPS"
        );
        assert_eq!(request_count, 1);
    }

    /// The mock exemption cannot admit another local service on a different port.
    #[tokio::test]
    async fn mock_index_rejects_other_loopback_origin() {
        let resource = "http://127.0.0.1:1/query";

        let (result, request_count) = resolve_fixture_resource(resource).await;

        assert_eq!(
            result.unwrap_err().to_string(),
            "unexpected API response: NuGet resource requires HTTPS"
        );
        assert_eq!(request_count, 1);
    }

    /// An untrusted remote HTTP resource is never admitted through a local fixture.
    #[tokio::test]
    async fn mock_index_rejects_remote_http_resource() {
        let resource = "http://example.invalid/query";

        let (result, request_count) = resolve_fixture_resource(resource).await;

        assert_eq!(
            result.unwrap_err().to_string(),
            "unexpected API response: NuGet resource requires HTTPS"
        );
        assert_eq!(request_count, 1);
    }

    /// The local exemption cannot bypass credential rejection.
    #[tokio::test]
    async fn mock_index_rejects_resource_credentials() {
        let resource = "http://never-log-secret@127.0.0.1/query";

        let (result, request_count) = resolve_fixture_resource(resource).await;

        assert_eq!(
            result.unwrap_err().to_string(),
            "unexpected API response: invalid NuGet resource URL"
        );
        assert_eq!(request_count, 1);
    }

    /// URL fragments remain forbidden for otherwise valid HTTPS resources.
    #[tokio::test]
    async fn service_index_rejects_resource_fragment() {
        let resource = "https://example.invalid/query#never-log-secret";

        let (result, request_count) = resolve_fixture_resource(resource).await;

        assert_eq!(
            result.unwrap_err().to_string(),
            "unexpected API response: invalid NuGet resource URL"
        );
        assert_eq!(request_count, 1);
    }

    #[tokio::test]
    async fn service_index_cannot_extend_the_search_origin_allowlist() {
        // Arrange
        let resource = "https://azuresearch-usnc.nuget.org.example.invalid/query";

        // Act
        let (result, request_count) = resolve_fixture_resource(resource).await;

        // Assert
        assert!(result.is_err());
        assert_eq!(request_count, 1);
    }

    /// Normal HTTPS service resources remain valid without contacting the resource.
    #[tokio::test]
    async fn service_index_accepts_https_resource() {
        let resource = "https://azuresearch-usnc.nuget.org/query";

        let (result, request_count) = resolve_fixture_resource(resource).await;

        assert_eq!(result.unwrap(), resource);
        assert_eq!(request_count, 1);
    }

    /// Serve only the service index so rejection is proven before a second request.
    async fn resolve_fixture_resource(resource: &str) -> (Result<String, CollectorError>, usize) {
        let index = json!({
            "resources": [{"@type": "SearchQueryService", "@id": resource}]
        })
        .to_string();
        let (endpoint, requests, worker) = fixture(vec![(200, index)]);
        let mut collector = Collector::new(None).unwrap();
        collector.nuget_api = endpoint;

        let result = collector.nuget_search_endpoint().await;

        worker.join().unwrap();
        let request_count = requests.lock().unwrap().len();

        (result, request_count)
    }

    #[tokio::test]
    async fn organization_collection_uses_only_public_org_endpoints_even_with_user_flags() {
        let (endpoint, requests, worker) =
            fixture(vec![(200, organization_account()), (200, "[]".into())]);
        let mut collector = Collector::new(Some("public-token".into()))
            .unwrap()
            .with_private_token(Some("private-token".into()));

        collector.github_api = endpoint.clone();
        collector.graphql_api = endpoint;
        let mut config = config();
        config.profile.variant = sourcefield_core::ProfileVariant::Organization;
        config.collection.github_user.clear();
        config.collection.github_organizations = vec!["example-labs".into()];
        config.collection.discover_public_repositories = true;
        config.collection.collect_contributions = true;

        let snapshot = collector.collect(&config, true).await.unwrap();

        worker.join().unwrap();
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].starts_with("GET /orgs/example-labs HTTP/1.1"));
        assert!(requests[1].starts_with("GET /orgs/example-labs/repos?type=public&sort=pushed"));
        assert!(
            requests
                .iter()
                .all(|request| !request.contains("private-token"))
        );
        assert_eq!(snapshot.mode, SnapshotMode::Live);
        assert!(snapshot.user.login.is_empty());
        assert!(snapshot.private_repository_count.is_none());
        assert!(snapshot.contributions.is_none());
    }

    #[tokio::test]
    async fn failed_org_only_collection_is_partial_and_redacts_response() {
        let (endpoint, requests, worker) = fixture(vec![(403, "SECRET".into())]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;
        let mut config = config();
        config.profile.variant = sourcefield_core::ProfileVariant::Organization;
        config.collection.github_user.clear();
        config.collection.github_organizations = vec!["example-labs".into()];

        let snapshot = collector.collect(&config, false).await.unwrap();

        worker.join().unwrap();
        assert_eq!(requests.lock().unwrap().len(), 1);
        assert_eq!(snapshot.mode, SnapshotMode::Partial);
        assert!(snapshot.organizations.is_empty());
        assert!(!serde_json::to_string(&snapshot).unwrap().contains("SECRET"));
    }

    #[tokio::test]
    async fn complete_public_collection_is_live_and_does_not_request_private_data() {
        let (endpoint, requests, worker) = fixture(vec![(200, account())]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let snapshot = collector.collect(&config(), false).await.unwrap();

        worker.join().unwrap();
        assert_eq!(snapshot.mode, SnapshotMode::Live);
        assert_eq!(snapshot.private_repository_count, None);
        assert_eq!(requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn organization_failure_is_partial_and_response_secrets_are_not_persisted() {
        let (endpoint, _, worker) = fixture(vec![
            (200, account()),
            (403, "SECRET-TOKEN user@example.invalid".into()),
        ]);

        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;
        let mut config = config();
        config
            .collection
            .github_organizations
            .push("organization".into());

        let snapshot = collector.collect(&config, false).await.unwrap();

        worker.join().unwrap();
        assert_eq!(snapshot.mode, SnapshotMode::Partial);
        let public = serde_json::to_string(&snapshot).unwrap();
        assert!(!public.contains("SECRET-TOKEN"));
        assert!(!public.contains("user@example.invalid"));
        assert!(public.contains("github:org:organization"));
    }

    #[tokio::test]
    async fn private_count_is_independent_and_uses_only_isolated_credentials() {
        let (endpoint, requests, worker) = fixture(vec![
            (200, account()),
            (
                200,
                json!({"data":{"user":{"repositories":{"totalCount":7}}}}).to_string(),
            ),
        ]);

        let mut collector = Collector::new(Some("public-secret".into()))
            .unwrap()
            .with_private_token(Some("private-secret".into()));

        collector.github_api = endpoint.clone();
        collector.graphql_api = endpoint;

        let snapshot = collector.collect(&config(), true).await.unwrap();

        worker.join().unwrap();
        assert_eq!(snapshot.private_repository_count, Some(7));
        assert!(snapshot.contributions.is_none());
        let requests = requests.lock().unwrap();
        assert!(requests[0].contains("public-secret"));
        assert!(!requests[0].contains("private-secret"));
        assert!(requests[1].contains("private-secret"));
        assert!(!requests[1].contains("public-secret"));
        assert!(requests[1].contains("ownerAffiliations:[OWNER]"));
        assert!(!requests[1].contains("contributionsCollection"));
    }

    #[tokio::test]
    async fn malformed_private_count_stays_unknown_and_partial() {
        let (endpoint, _, worker) = fixture(vec![
            (200, account()),
            (
                200,
                json!({"data":{"user":{"repositories":{"totalCount":-1}}}}).to_string(),
            ),
        ]);

        let mut collector = Collector::new(None)
            .unwrap()
            .with_private_token(Some("secret".into()));

        collector.github_api = endpoint.clone();
        collector.graphql_api = endpoint;

        let snapshot = collector.collect(&config(), true).await.unwrap();

        worker.join().unwrap();
        assert_eq!(snapshot.private_repository_count, None);
        assert_eq!(snapshot.mode, SnapshotMode::Partial);
    }

    #[tokio::test]
    async fn missing_contribution_token_marks_requested_source_missing() {
        let (endpoint, requests, worker) = fixture(vec![(200, account())]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;
        let mut config = config();
        config.collection.collect_contributions = true;

        let snapshot = collector.collect(&config, false).await.unwrap();

        worker.join().unwrap();
        assert_eq!(snapshot.mode, SnapshotMode::Partial);
        assert_eq!(requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn exact_nuget_package_is_live() {
        assert_exact_package(true).await;
    }

    #[tokio::test]
    async fn lookalike_nuget_package_is_missing() {
        assert_exact_package(false).await;
    }

    async fn assert_exact_package(exact: bool) {
        let index = json!({
            "resources": [{
                "@type": "SearchQueryService/3.5.0",
                "@id": "FIXTURE_ENDPOINT/query"
            }]
        })
        .to_string();

        let id = if exact {
            "Example.Caching"
        } else {
            "Different.Package"
        };

        let response =
            json!({"data":[{"id":id,"version":"10.3.0","totalDownloads":42}]}).to_string();

        let (endpoint, requests, worker) =
            fixture(vec![(200, account()), (200, index), (200, response)]);

        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint.clone();
        collector.nuget_api = endpoint;
        let mut config = config();
        config.publications = full_config().publications;

        let snapshot = collector.collect(&config, false).await.unwrap();

        worker.join().unwrap();
        assert_eq!(requests.lock().unwrap().len(), 3);
        assert_eq!(
            snapshot.mode,
            if exact {
                SnapshotMode::Live
            } else {
                SnapshotMode::Partial
            }
        );
        assert_eq!(
            snapshot.packages[0].version.as_deref(),
            if exact { Some("10.3.0") } else { None }
        );
    }

    #[tokio::test]
    async fn owner_discovery_paginates_includes_prereleases_and_filters_lookalikes() {
        let index =
            json!({"resources":[{"@type":"SearchQueryService","@id":"FIXTURE_ENDPOINT/query"}]})
                .to_string();

        let first = json!({"totalHits":3,"data":[
            {"id":"Example.Migrations.SqlServer","owners":["EXAMPLE-LABS"],"version":"10.0.0-rc.1","totalDownloads":1},
            {"id":"Example.MigrationsEvil","owners":["example-labs"],"version":"1.0.0","totalDownloads":1}
        ]}).to_string();

        let second = json!({"totalHits":3,"data":[{"id":"Example.Migrations.Other","owners":"someone-else","version":"1.0.0","totalDownloads":1}]}).to_string();
        let (endpoint, requests, worker) = fixture(vec![(200, index), (200, first), (200, second)]);
        let mut collector = Collector::new(Some("private-github-token".into())).unwrap();
        collector.nuget_api = endpoint;
        let mut config = full_config();
        config
            .publications
            .iter_mut()
            .find(|group| group.id == "safe-migrations")
            .unwrap()
            .discovery_prefixes = vec!["Example.Migrations".into()];

        let packages = collector
            .discover_packages(&config, "example-labs", None, &mut BTreeMap::new())
            .await
            .unwrap();

        worker.join().unwrap();
        assert_eq!(packages.len(), 1);
        assert_eq!(packages[0].version.as_deref(), Some("10.0.0-rc.1"));
        let requests = requests.lock().unwrap();
        assert!(requests[1].contains("prerelease=true"));
        assert!(requests[2].contains("skip=2"));
        assert!(
            requests
                .iter()
                .all(|request| !request.contains("private-github-token"))
        );
    }

    #[tokio::test]
    async fn changing_inventory_total_is_rejected() {
        let index =
            json!({"resources":[{"@type":"SearchQueryService","@id":"FIXTURE_ENDPOINT/query"}]})
                .to_string();

        let first = json!({"totalHits":2,"data":[{"id":"unrelated.one","version":"1","owners":[],"totalDownloads":0}]}).to_string();
        let second = json!({"totalHits":1,"data":[{"id":"unrelated.two","version":"1","owners":[],"totalDownloads":0}]}).to_string();
        let (endpoint, _, worker) = fixture(vec![(200, index), (200, first), (200, second)]);
        let mut collector = Collector::new(None).unwrap();
        collector.nuget_api = endpoint;

        let result = collector
            .discover_packages(&config(), "example-labs", None, &mut BTreeMap::new())
            .await;

        worker.join().unwrap();
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn incomplete_inventory_is_rejected() {
        assert_invalid_inventory(json!({"totalHits":1,"data":[]})).await;
    }

    #[tokio::test]
    async fn oversized_inventory_is_rejected() {
        assert_invalid_inventory(json!({"totalHits":1001,"data":[]})).await;
    }

    #[tokio::test]
    async fn missing_inventory_total_is_rejected() {
        assert_invalid_inventory(json!({"data":[]})).await;
    }

    #[tokio::test]
    async fn unsafe_package_id_is_rejected() {
        assert_invalid_inventory(json!({"totalHits":1,"data":[{"id":"Example.Migrations.X](https://evil.test)","owners":["example-labs"],"version":"1","totalDownloads":0}]})).await;
    }

    #[tokio::test]
    async fn empty_package_version_is_rejected() {
        assert_invalid_inventory(json!({"totalHits":1,"data":[{"id":"Example.Migrations.SqlServer","owners":["example-labs"],"version":""}]})).await;
    }

    #[tokio::test]
    async fn duplicate_inventory_entry_is_rejected() {
        assert_invalid_inventory(json!({"totalHits":2,"data":[{"id":"Example.Migrations.SqlServer","owners":["example-labs"],"version":"1","totalDownloads":0},{"id":"Example.Migrations.SqlServer","owners":["example-labs"],"version":"1","totalDownloads":0}]})).await;
    }

    async fn assert_invalid_inventory(response: Value) {
        let index =
            json!({"resources":[{"@type":"SearchQueryService","@id":"FIXTURE_ENDPOINT/query"}]})
                .to_string();

        let (endpoint, _, worker) = fixture(vec![(200, index), (200, response.to_string())]);
        let mut collector = Collector::new(None).unwrap();
        collector.nuget_api = endpoint;
        let mut config = full_config();
        config
            .publications
            .iter_mut()
            .find(|group| group.id == "safe-migrations")
            .unwrap()
            .discovery_prefixes = vec!["Example.Migrations".into()];

        let result = collector
            .discover_packages(&config, "example-labs", None, &mut BTreeMap::new())
            .await;

        worker.join().unwrap();
        assert!(result.is_err());
    }

    fn contribution_body() -> String {
        let collection = json!({
            "totalCommitContributions": 1,
            "totalIssueContributions": 0,
            "totalPullRequestContributions": 0,
            "totalPullRequestReviewContributions": 0,
            "restrictedContributionsCount": 0,
            "contributionCalendar": {
                "totalContributions": 1,
                "weeks": [
                    {
                        "contributionDays": [
                            {
                                "date": "2026-09-05",
                                "contributionCount": 1,
                                "contributionLevel": "FIRST_QUARTILE"
                            }
                        ]
                    }
                ]
            }
        });

        json!({"data":{"user":{"contributionsCollection":collection}}}).to_string()
    }

    #[tokio::test]
    async fn valid_contribution() {
        assert_contribution(contribution_body(), true).await;
    }

    #[tokio::test]
    async fn invalid_contribution_date() {
        assert_contribution(
            contribution_body().replace("2026-09-05", "invalid-date"),
            false,
        )
        .await;
    }

    #[tokio::test]
    async fn contribution_calendar_rejects_nonexistent_leap_day() {
        let body = contribution_body().replace("2026-09-05", "2026-02-29");
        let (endpoint, _, worker) = fixture(vec![(200, body)]);
        let mut collector = Collector::new(Some("token".into())).unwrap();
        collector.graphql_api = endpoint;

        let result = collector.fetch_contributions("owner").await;

        worker.join().unwrap();
        assert!(matches!(
            result,
            Err(CollectorError::Response(reason)) if reason == "invalid contribution date"
        ));
    }

    #[tokio::test]
    async fn invalid_contribution_level() {
        assert_contribution(
            contribution_body().replace("FIRST_QUARTILE", "UNKNOWN"),
            false,
        )
        .await;
    }

    #[tokio::test]
    async fn graphql_error_redacted() {
        assert_contribution(
            json!({"errors":[{"message":"secret-payload"}]}).to_string(),
            false,
        )
        .await;
    }

    #[tokio::test]
    async fn missing_contribution_counters() {
        assert_contribution(
            json!({"data":{"user":{"contributionsCollection":{}}}}).to_string(),
            false,
        )
        .await;
    }

    async fn assert_contribution(body: String, valid: bool) {
        let (endpoint, _, worker) = fixture(vec![(200, body)]);
        let mut collector = Collector::new(Some("token".into())).unwrap();
        collector.graphql_api = endpoint;

        let result = collector.fetch_contributions("owner").await;

        worker.join().unwrap();
        assert_eq!(result.is_ok(), valid);
        if let Err(error) = result {
            assert!(!format!("{error:?}").contains("secret-payload"));
        }
    }

    #[tokio::test]
    async fn missing_user_counter_is_not_reported_as_zero() {
        let mut response: Value = serde_json::from_str(&account()).unwrap();
        response.as_object_mut().unwrap().remove("followers");
        let (endpoint, _, worker) = fixture(vec![(200, response.to_string())]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let result = collector.collect(&config(), false).await;

        worker.join().unwrap();
        assert!(result.is_err());
    }
    #[tokio::test]
    async fn owner_cannot_admit_another_organizations_package_family() {
        let index =
            json!({"resources":[{"@type":"SearchQueryService","@id":"FIXTURE_ENDPOINT/query"}]})
                .to_string();

        let response = json!({"totalHits":1,"data":[{"id":"Example.Migrations.Core","owners":["second-labs"],"version":"1.0.0","totalDownloads":3}]}).to_string();
        let (endpoint, _, worker) = fixture(vec![(200, index), (200, response)]);
        let mut collector = Collector::new(None).unwrap();
        collector.nuget_api = endpoint;
        let config = full_config();

        let result = collector
            .discover_packages(&config, "second-labs", None, &mut BTreeMap::new())
            .await
            .unwrap();

        worker.join().unwrap();
        assert!(result.is_empty());
    }

    #[tokio::test]
    async fn group_owner_overrides_legacy_single_owner() {
        let index =
            json!({"resources":[{"@type":"SearchQueryService","@id":"FIXTURE_ENDPOINT/query"}]})
                .to_string();

        let response = json!({"totalHits":1,"data":[{"id":"Example.Migrations.Core","owners":["second-labs"],"version":"1.0.0","totalDownloads":3}]}).to_string();
        let (endpoint, _, worker) = fixture(vec![(200, index), (200, response)]);
        let mut collector = Collector::new(None).unwrap();
        collector.nuget_api = endpoint;
        let mut config = full_config();
        config.publications[0].owner = Some("second-labs".into());

        let result = collector
            .discover_packages(&config, "second-labs", None, &mut BTreeMap::new())
            .await
            .unwrap();

        worker.join().unwrap();
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].owner.as_deref(), Some("second-labs"));
    }

    #[tokio::test]
    async fn configured_packages_keep_each_groups_owner_and_query_each_id_once() {
        let first = json!({"data": [{
            "id": "Example.Caching", "owners": ["example-labs"], "version": "1.2.3"
        }]});

        let second = json!({"data": [{
            "id": "Example.Other", "owners": ["other-labs"], "version": "2.3.4"
        }]});

        let (endpoint, requests, worker) =
            fixture(vec![(200, first.to_string()), (200, second.to_string())]);

        let mut config = full_config();
        let mut group = config.publications[0].clone();
        group.id = "other".into();
        group.owner = Some("other-labs".into());
        group.packages[0].id = "Example.Other".into();
        group.packages[0].url = "https://www.nuget.org/packages/Example.Other".into();
        group
            .packages
            .push(config.publications[0].packages[0].clone());
        config.publications.push(group);
        let collector = Collector::new(None).unwrap();
        let mut warnings = Vec::new();

        let packages = collector
            .collect_packages(
                &config,
                &mut warnings,
                &mut BTreeSet::new(),
                &endpoint,
                &mut BTreeMap::new(),
            )
            .await;

        worker.join().unwrap();
        assert_eq!(requests.lock().unwrap().len(), 2);
        assert!(warnings.is_empty());
        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0].owner.as_deref(), Some("example-labs"));
        assert_eq!(packages[1].owner.as_deref(), Some("other-labs"));
        assert_eq!(packages[1].version.as_deref(), Some("2.3.4"));
    }

    #[tokio::test]
    async fn configured_package_with_wrong_owner_is_not_accepted() {
        let response = json!({"data":[{"id":"Example.Caching","owners":["other-owner"],"version":"1.0.0","totalDownloads":3}]}).to_string();
        let (endpoint, _, worker) = fixture(vec![(200, response)]);
        let collector = Collector::new(None).unwrap();
        let mut warnings = Vec::new();

        let result = collector
            .collect_packages(
                &full_config(),
                &mut warnings,
                &mut BTreeSet::new(),
                &endpoint,
                &mut BTreeMap::new(),
            )
            .await;

        worker.join().unwrap();
        assert_eq!(result.len(), 1);
        assert!(result[0].version.is_none());
        assert!(!warnings.is_empty());
    }

    #[tokio::test]
    async fn effective_private_authorization_does_not_require_a_second_config_opt_in() {
        let (endpoint, requests, worker) = fixture(vec![
            (200, account()),
            (
                200,
                json!({"data":{"user":{"repositories":{"totalCount":7}}}}).to_string(),
            ),
        ]);
        let mut collector = Collector::new(None)
            .unwrap()
            .with_private_token(Some("private-token".into()));

        collector.github_api = endpoint.clone();
        collector.graphql_api = endpoint;
        let mut config = config();
        config.collection.collect_private_repository_count = false;

        let result = collector.collect(&config, true).await.unwrap();

        worker.join().unwrap();
        assert_eq!(requests.lock().unwrap().len(), 2);
        assert_eq!(result.private_repository_count, Some(7));
    }

    #[tokio::test]
    async fn oversized_http_body_is_rejected_before_decoding() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let worker = thread::spawn(move || {
            let Some(mut stream) = accept_fixture(&listener) else {
                return;
            };
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).unwrap();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                MAX_RESPONSE_BYTES + 1
            )
            .unwrap();
        });

        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let result = collector.fetch_account("owner", AccountKind::User).await;

        worker.join().unwrap();
        assert!(result.unwrap_err().to_string().contains("size limit"));
    }

    #[tokio::test]
    async fn repository_page_cannot_introduce_an_unselected_owner() {
        let response = json!([{"owner":{"login":"different"},"name":"project","full_name":"different/project","html_url":"https://github.com/different/project","description":null,"language":null,"pushed_at":null}]).to_string();
        let (endpoint, _, worker) = fixture(vec![(200, response)]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let result = collector
            .list_repositories("owner", AccountKind::User, 100)
            .await;

        worker.join().unwrap();
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("invalid public repository page")
        );
    }
    fn repository_page(count: usize) -> String {
        serde_json::to_string(&(0..count).map(|index| json!({
            "owner":{"login":"owner"}, "name":format!("project-{index}"),
            "full_name":format!("owner/project-{index}"), "html_url":format!("https://github.com/owner/project-{index}"),
            "description":null, "language":null, "pushed_at":null
        })).collect::<Vec<_>>()).unwrap()
    }

    #[tokio::test]
    async fn configured_repository_limit_marks_collected_snapshot_incomplete() {
        let (endpoint, _, worker) = fixture(vec![(200, account()), (200, repository_page(2))]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;
        let mut config = config();
        config.collection.repository_limit = 1;
        config.collection.discover_public_repositories = true;

        let snapshot = collector.collect(&config, false).await.unwrap();

        worker.join().unwrap();
        assert_eq!(snapshot.repositories.len(), 1);
        assert_eq!(snapshot.mode, SnapshotMode::Partial);
        assert!(
            snapshot
                .sources
                .iter()
                .any(|source| source.source == "github:repositories:owner"
                    && source.status == DataStatus::Missing)
        );
    }

    #[tokio::test]
    async fn exhausted_repository_page_is_complete() {
        let (endpoint, _, worker) = fixture(vec![(200, repository_page(2))]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let inventory = collector
            .list_repositories("owner", AccountKind::User, 3)
            .await
            .unwrap();

        worker.join().unwrap();
        assert_eq!(inventory.repositories.len(), 2);
        assert!(inventory.complete);
    }

    #[tokio::test]
    async fn full_page_at_repository_limit_cannot_claim_exhaustion() {
        let (endpoint, _, worker) = fixture(vec![(200, repository_page(100))]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let inventory = collector
            .list_repositories("owner", AccountKind::User, 100)
            .await
            .unwrap();

        worker.join().unwrap();
        assert_eq!(inventory.repositories.len(), 100);
        assert!(!inventory.complete);
    }

    #[tokio::test]
    async fn absent_effective_authorization_never_requests_private_count() {
        let (endpoint, requests, worker) = fixture(vec![(200, account())]);
        let mut collector = Collector::new(None)
            .unwrap()
            .with_private_token(Some("private-token".into()));
        collector.github_api = endpoint.clone();
        collector.graphql_api = endpoint;
        let mut config = config();
        config.collection.collect_private_repository_count = true;

        let snapshot = collector.collect(&config, false).await.unwrap();

        worker.join().unwrap();
        assert_eq!(requests.lock().unwrap().len(), 1);
        assert!(snapshot.private_repository_count.is_none());
    }

    fn test_retry_policy() -> RetryPolicy {
        RetryPolicy {
            budget: std::time::Duration::from_secs(2),
            initial_delay: std::time::Duration::from_millis(1),
            attempts: 3,
        }
    }

    #[tokio::test]
    async fn transient_response_retries_same_origin_and_credentials() {
        let (endpoint, requests, worker) =
            fixture(vec![(503, "temporary".into()), (200, account())]);
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let request = client
            .get(&endpoint)
            .header(AUTHORIZATION, "Bearer isolated-test-token");

        let response = send_with_policy(request, test_retry_policy())
            .await
            .unwrap();

        worker.join().unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0], requests[1]);
    }

    #[tokio::test]
    async fn transient_retries_stop_at_attempt_bound() {
        let (endpoint, requests, worker) = fixture(vec![
            (503, "temporary".into()),
            (503, "temporary".into()),
            (503, "temporary".into()),
        ]);
        let request = Client::new().get(&endpoint);

        let response = send_with_policy(request, test_retry_policy())
            .await
            .unwrap();

        worker.join().unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(requests.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn github_throttle_preserves_legacy_outage_fallback() {
        // Arrange
        let config = config();
        let fallback = Snapshot::default();
        let (endpoint, requests, worker) = fixture_with_headers(
            vec![(403, "rate limited".into())],
            "X-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: 9999999999\r\n",
        );

        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        // Act
        let result = collector
            .collect_with_policy_cache(&config, false, Some(&fallback))
            .await;

        // Assert
        worker.join().unwrap();
        assert_eq!(requests.lock().unwrap().len(), 1);
        assert!(result.is_err_and(|error| error.source_status() == DataStatus::Missing));
    }

    async fn mixed_accounts(
        headers: &'static str,
        prior_login: &str,
        age: time::Duration,
    ) -> Snapshot {
        let mut config = config();
        config.collection.github_organizations.push("lab".into());
        config.distributions.push(
            serde_json::from_value(json!({
                "id":"kit-main", "domain":"lab", "family":"kit", "label":"Kit",
                "provider":"npm", "members":[{"name":"@kit/core"}]
            }))
            .unwrap(),
        );

        let mut fallback = Snapshot {
            mode: SnapshotMode::Live,
            fetched_at: (OffsetDateTime::now_utc() - age).format(&Rfc3339).unwrap(),
            private_repository_count: Some(3),
            ..Snapshot::default()
        };

        fallback.user.login = prior_login.to_owned();
        fallback.organizations.push(AccountSnapshot {
            login: "lab".into(),
            ..Default::default()
        });

        record(&mut fallback, "github:user", true);
        record(&mut fallback, "github:org:lab", true);

        let (endpoint, _, worker) = fixture_with_headers(vec![(403, String::new()); 2], headers);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let result = collector
            .collect_with_policy_cache(&config, false, Some(&fallback))
            .await;

        worker.join().unwrap();

        result.unwrap()
    }

    const LIMITED: &str = "X-RateLimit-Remaining: 0\r\nX-RateLimit-Reset: 9999999999\r\n";

    #[tokio::test]
    async fn mixed_throttle_recovers_dated_public_accounts_only() {
        let age = time::Duration::days(1);

        let result = mixed_accounts(LIMITED, "owner", age).await;

        assert_eq!(result.user.login, "owner");
        assert_eq!(result.organizations[0].login, "lab");
        assert_eq!(result.mode, SnapshotMode::Partial);
        assert!(result.private_repository_count.is_none());
        assert_eq!(result.legacy_observed_at.len(), 2);
        assert!(
            result
                .sources
                .iter()
                .all(|entry| entry.status == DataStatus::Fallback
                    && result.legacy_observed_at[&entry.source] != result.fetched_at)
        );
    }

    #[tokio::test]
    async fn mixed_throttle_never_recovers_another_user() {
        let age = time::Duration::hours(1);

        let result = mixed_accounts(LIMITED, "other", age).await;

        assert!(result.user.login.is_empty());
        assert_eq!(result.organizations.len(), 1);
    }

    #[tokio::test]
    async fn mixed_throttle_excludes_expired_accounts() {
        let age = time::Duration::hours(36);

        let result = mixed_accounts(LIMITED, "owner", age).await;

        assert!(result.user.login.is_empty());
        assert!(result.organizations.is_empty());
    }

    #[tokio::test]
    async fn mixed_denial_excludes_recent_accounts() {
        let age = time::Duration::hours(1);

        let result = mixed_accounts("", "owner", age).await;

        assert!(result.user.login.is_empty());
        assert!(result.organizations.is_empty());
    }

    #[tokio::test]
    async fn github_throttle_never_converts_policy_denial_to_an_outage() {
        // Arrange
        let config = config();
        let fallback = Snapshot::default();
        let (endpoint, requests, worker) = fixture(vec![(403, "denied".into())]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        // Act
        let result = collector
            .collect_with_policy_cache(&config, false, Some(&fallback))
            .await;

        // Assert
        worker.join().unwrap();
        assert_eq!(requests.lock().unwrap().len(), 1);
        let snapshot = result.unwrap();
        assert_eq!(snapshot.mode, SnapshotMode::Partial);
        assert!(
            snapshot.sources.iter().any(|entry| {
                entry.source == "github:user" && entry.status == DataStatus::Partial
            })
        );
    }

    #[tokio::test]
    async fn ordinary_forbidden_response_is_not_retried() {
        let (endpoint, requests, worker) = fixture(vec![(403, "private-error".into())]);
        let request = Client::new().get(&endpoint);

        let response = send_with_policy(request, test_retry_policy())
            .await
            .unwrap();

        worker.join().unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn retry_after_longer_than_budget_is_never_shortened() {
        let (endpoint, requests, worker) =
            fixture_with_headers(vec![(429, "rate-limit".into())], "Retry-After: 60\r\n");
        let request = Client::new().get(&endpoint);

        let response = send_with_policy(request, test_retry_policy())
            .await
            .unwrap();

        worker.join().unwrap();
        assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn primary_limit_uses_later_reset_instead_of_shorter_retry_after() {
        let now = 1_700_000_000;
        let mut headers = HeaderMap::new();
        headers.insert("retry-after", HeaderValue::from_static("1"));
        headers.insert("x-ratelimit-remaining", HeaderValue::from_static("0"));
        headers.insert(
            "x-ratelimit-reset",
            HeaderValue::from_str(&(now + 120).to_string()).unwrap(),
        );

        let delay = retry_delay_at(
            StatusCode::FORBIDDEN,
            &headers,
            std::time::Duration::from_millis(1),
            now,
        );

        assert_eq!(delay, Some(std::time::Duration::from_secs(120)));
    }

    #[test]
    fn http_date_retry_after_is_honored() {
        let now = 1_700_000_000;
        let mut headers = HeaderMap::new();
        headers.insert(
            "retry-after",
            HeaderValue::from_static("Tue, 14 Nov 2023 22:15:20 GMT"),
        );

        let delay = retry_delay_at(
            StatusCode::SERVICE_UNAVAILABLE,
            &headers,
            std::time::Duration::from_millis(1),
            now,
        );

        assert_eq!(delay, Some(std::time::Duration::from_secs(120)));
    }

    #[test]
    fn secondary_limit_without_headers_waits_at_least_one_minute() {
        let delay = retry_delay(
            StatusCode::TOO_MANY_REQUESTS,
            &HeaderMap::new(),
            std::time::Duration::from_millis(1),
        );

        assert_eq!(delay, Some(std::time::Duration::from_secs(60)));
    }

    #[test]
    fn malformed_retry_after_stops_instead_of_guessing_an_earlier_delay() {
        let mut headers = HeaderMap::new();
        headers.insert("retry-after", HeaderValue::from_static("invalid"));

        let delay = retry_delay(
            StatusCode::SERVICE_UNAVAILABLE,
            &headers,
            std::time::Duration::from_millis(1),
        );

        assert_eq!(delay, None);
    }
    #[tokio::test]
    async fn malformed_success_body_is_not_retried() {
        let (endpoint, requests, worker) = fixture(vec![(200, "not-json".into())]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let result = collector.fetch_account("owner", AccountKind::User).await;

        worker.join().unwrap();
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("invalid response JSON")
        );
        assert_eq!(requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn network_failure_exhaustion_retains_only_redacted_error_category() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/private-path", listener.local_addr().unwrap());
        drop(listener);
        let request = Client::new()
            .get(&endpoint)
            .header(AUTHORIZATION, "Bearer never-log-token");

        let result = send_with_policy(request, test_retry_policy()).await;

        assert_eq!(
            result.unwrap_err().to_string(),
            "HTTP transport or decoding failed"
        );
    }

    #[tokio::test]
    async fn pagination_page_bound_cannot_claim_complete_inventory() {
        let responses = (0..10).map(|_| (200, repository_page(100))).collect();
        let (endpoint, requests, worker) = fixture(responses);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;

        let inventory = collector
            .list_repositories("owner", AccountKind::User, 1000)
            .await
            .unwrap();

        worker.join().unwrap();
        assert_eq!(requests.lock().unwrap().len(), 10);
        assert_eq!(inventory.repositories.len(), 1000);
        assert!(!inventory.complete);
    }

    #[test]
    fn later_attempt_receives_only_the_unspent_shared_budget() {
        let start = tokio::time::Instant::now();
        let deadline = start + std::time::Duration::from_secs(24);
        let after_previous_attempt = start + std::time::Duration::from_secs(17);
        let original = Client::new().get("https://api.github.com");

        let request = request_with_remaining_budget(&original, deadline, after_previous_attempt)
            .unwrap()
            .build()
            .unwrap();

        assert_eq!(
            request.timeout().copied(),
            Some(std::time::Duration::from_secs(7))
        );
    }

    #[test]
    fn expired_shared_budget_prevents_another_request() {
        let deadline = tokio::time::Instant::now();
        let original = Client::new().get("https://api.github.com");

        let result = request_with_remaining_budget(&original, deadline, deadline);

        assert!(matches!(result, Err(CollectorError::Client)));
    }

    #[tokio::test]
    async fn response_body_keeps_the_remaining_deadline_after_a_retry() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let (release, held_body) = std::sync::mpsc::channel();
        let worker = thread::spawn(move || {
            let Some(mut first) = accept_fixture(&listener) else {
                return;
            };
            let mut request = [0; 4096];
            let _ = first.read(&mut request).unwrap();
            write!(
                first,
                "HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            drop(first);
            let Some(mut second) = accept_fixture(&listener) else {
                return;
            };
            let _ = second.read(&mut request).unwrap();
            write!(
                second,
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            second.flush().unwrap();

            // Hold the body until the assertion's read completes; no competing timed body delivery.
            let _ = held_body.recv_timeout(std::time::Duration::from_secs(5));
        });
        let request = Client::new().get(&endpoint);
        let policy = RetryPolicy {
            budget: std::time::Duration::from_secs(3),
            initial_delay: std::time::Duration::from_millis(1),
            attempts: 3,
        };

        let response = send_with_policy(request, policy).await;
        let body_timed_out = match response {
            Ok(response) => response
                .bytes()
                .await
                .is_err_and(|error| error.is_timeout()),
            Err(_) => false,
        };

        let _ = release.send(());
        worker.join().unwrap();
        assert!(
            body_timed_out,
            "response headers must succeed and the withheld body must time out"
        );
    }
    #[tokio::test]
    async fn scoped_organization_repository_failure_keeps_its_selected_cause() {
        let (endpoint, _, worker) = fixture(vec![
            (200, organization_account()),
            (403, "SECRET remote failure".into()),
        ]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint;
        let mut config = config();
        config.profile.variant = sourcefield_core::ProfileVariant::Organization;
        config.collection.github_user.clear();
        config.collection.github_organizations = vec!["example-labs".into()];
        config.collection.discover_public_repositories = true;

        let snapshot = collector.collect(&config, false).await.unwrap();
        let scoped = sourcefield_core::scope_snapshot(&config, &snapshot);

        worker.join().unwrap();
        assert_eq!(scoped.mode, SnapshotMode::Partial);
        assert!(
            scoped
                .sources
                .iter()
                .any(|source| source.source == "github:repositories:example-labs"
                    && source.status == DataStatus::Missing)
        );
        assert!(
            !scoped
                .sources
                .iter()
                .any(|source| source.source == "github:repositories")
        );
        assert!(scoped.warnings.is_empty());
    }

    #[tokio::test]
    async fn scoped_nuget_discovery_failure_keeps_service_and_authored_package_causes() {
        let (endpoint, _, worker) = fixture(vec![
            (200, organization_account()),
            (429, "SECRET registry failure".into()),
        ]);
        let mut collector = Collector::new(None).unwrap();
        collector.github_api = endpoint.clone();
        collector.nuget_api = endpoint;
        let mut config = config();
        config.profile.variant = sourcefield_core::ProfileVariant::Organization;
        config.collection.github_user.clear();
        config.collection.github_organizations = vec!["example-labs".into()];
        config.publications = full_config().publications;
        config.collection.nuget_owner = Some("example-labs".into());

        let snapshot = collector.collect(&config, false).await.unwrap();
        let scoped = sourcefield_core::scope_snapshot(&config, &snapshot);

        worker.join().unwrap();
        assert_eq!(scoped.mode, SnapshotMode::Partial);
        assert!(
            scoped
                .sources
                .iter()
                .any(|source| source.source == "nuget:service-index"
                    && source.status == DataStatus::Missing)
        );
        assert!(
            scoped
                .sources
                .iter()
                .any(|source| source.source == "nuget:example.caching"
                    && source.status == DataStatus::Missing)
        );
        assert!(scoped.warnings.is_empty());
    }
}
