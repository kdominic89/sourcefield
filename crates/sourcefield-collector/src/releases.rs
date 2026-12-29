//! Combine public build declarations with owner-verified NuGet search results.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU64;

use reqwest::{RequestBuilder, StatusCode, header::ACCEPT};
use serde::Deserialize;
use sourcefield_core::{
    Config, PublicationConfig, RELEASE_POLICY_SOURCE, ReleaseLine, ReleaseLines, ReleaseVersion,
    Snapshot, release_repository, validate_repository_name,
};

use super::{Collector, NugetPackage, bounded_body, record, release_policy, send_read_request};

/// Require both visibility fields so incomplete or inconsistent evidence cannot authorize reads.
#[derive(Deserialize)]
struct RepositoryAccess<'a> {
    id: NonZeroU64,
    full_name: &'a str,
    private: bool,
    visibility: &'a str,
}

impl Collector {
    /// Resolve active lines independently of NuGet availability, including planned-only families.
    pub(super) async fn collect_release_lines(&self, config: &Config, snapshot: &mut Snapshot) {
        let repositories = config
            .publications
            .iter()
            .filter_map(|group| release_repository(config, group))
            .filter(|repo| validate_repository_name(repo).is_ok())
            .collect::<BTreeSet<_>>();

        for repository in repositories {
            let lines = self.fetch_release_lines(repository).await;
            record(
                snapshot,
                &format!("{RELEASE_POLICY_SOURCE}{repository}"),
                lines.is_some(),
            );

            if let Some(lines) = lines {
                snapshot.release_lines.insert(repository.into(), lines);
            }
        }
    }

    /// Keep a repository atomic. A missing branch cannot stand in for a retired line.
    async fn fetch_release_lines(&self, repository: &str) -> Option<Vec<ReleaseLine>> {
        // An anonymous read is already limited to public content by GitHub. A token
        // may see more, so require evidence of public visibility before using it.
        let identity = if self.token.is_some() {
            Some(self.public_repository_id(repository).await?)
        } else {
            None
        };

        let policy = self.public_document(repository, None).await?;
        let active = release_policy::active_lines(&policy, repository)?;
        let mut lines = Vec::with_capacity(active.len());

        // The parser bounds the active line count and rejects duplicate branches.
        for (major, branch) in active {
            let props = self.public_document(repository, Some(&branch)).await?;

            lines.push(ReleaseLine {
                major,
                frameworks: release_policy::frameworks(&props)?,
                versions: BTreeMap::new(),
            });
        }

        // A transfer, deletion or visibility change during collection invalidates the
        // whole set. The same owner/name alone cannot rule out a replacement repository.
        if let Some(id) = identity
            && self.public_repository_id(repository).await? != id
        {
            return None;
        }

        Some(lines)
    }

    /// Check the exact GitHub repository, regardless of inventory filters or pagination.
    async fn public_repository_id(&self, repository: &str) -> Option<NonZeroU64> {
        let url = format!("{}/repos/{repository}", self.github_api);
        let bytes = self.repository_response(self.client.get(url)).await?;
        let access: RepositoryAccess<'_> = serde_json::from_slice(&bytes).ok()?;

        (access.full_name.eq_ignore_ascii_case(repository)
            && !access.private
            && access.visibility == "public")
            .then_some(access.id)
    }

    /// Only the two fixed document paths can be requested. A branch is always a query value.
    async fn public_document(&self, repository: &str, branch: Option<&str>) -> Option<Vec<u8>> {
        let path = if branch.is_some() {
            "Directory.Build.props"
        } else {
            ".github/release-policy.json"
        };

        let url = format!("{}/repos/{repository}/contents/{path}", self.github_api);
        let mut request = self
            .client
            .get(url)
            .header(ACCEPT, "application/vnd.github.raw+json");

        if let Some(branch) = branch {
            request = request.query(&[("ref", branch)]);
        }

        self.repository_response(request).await
    }

    /// Share the no-redirect client and public token. Partial content cannot establish
    /// either repository identity or a complete release policy.
    async fn repository_response(&self, request: RequestBuilder) -> Option<Vec<u8>> {
        let response = send_read_request(self.authorized(request)).await.ok()?;

        if response.status() != StatusCode::OK {
            return None;
        }

        bounded_body(response, release_policy::MAX_DOCUMENT_BYTES)
            .await
            .ok()
    }
}

/// Buffer at most one candidate per active major and package until pagination is complete.
#[derive(Default)]
pub(super) struct VerifiedVersions<'a> {
    values: Vec<(&'a str, String, u32, String)>,
}

impl<'a> VerifiedVersions<'a> {
    /// Select a stable release when available, otherwise the newest prerelease per active line.
    pub(super) fn observe(
        &mut self,
        config: &'a Config,
        group: &PublicationConfig,
        package: &NugetPackage,
        lines: &ReleaseLines,
    ) {
        if lines.is_empty() {
            return;
        }

        let Some(repository) = release_repository(config, group) else {
            return;
        };

        let Some(active) = lines.get(repository) else {
            return;
        };

        let versions = package
            .versions
            .iter()
            .map(|entry| entry.version.as_str())
            .chain(std::iter::once(package.version.as_str()))
            .filter_map(ReleaseVersion::parse);

        // A single pass covers both the response head and all listed versions. Only the
        // bounded winners survive the current page, regardless of package age or popularity.
        let mut latest = [None::<ReleaseVersion>; release_policy::MAX_LINES];

        for version in versions {
            if let Some(index) = active.iter().position(|line| line.major == version.major())
                && latest[index].is_none_or(|current| version.preferred_to(current))
            {
                latest[index] = Some(version);
            }
        }

        for version in latest.into_iter().flatten() {
            self.values.push((
                repository,
                package.id.to_ascii_lowercase(),
                version.major(),
                version.normalized(),
            ));
        }
    }

    /// Reconcile overlapping exact and owner queries without letting an older response win.
    pub(super) fn commit(self, lines: &mut ReleaseLines) {
        for (repository, id, major, latest) in self.values {
            let Some(line) = lines
                .get_mut(repository)
                .and_then(|active| active.iter_mut().find(|line| line.major == major))
            else {
                continue;
            };

            if let Some(current) = line
                .versions
                .get(&id)
                .and_then(|v| ReleaseVersion::parse(v))
                && !ReleaseVersion::parse(&latest).is_some_and(|v| v.preferred_to(current))
            {
                continue;
            }

            line.versions.insert(id, latest);
        }
    }
}
