//! Coordinate authorized public acquisitions and reduce them in configuration order.

mod channels;
pub(crate) mod nuget;
mod packages;
mod transport;
mod trust;

#[cfg(test)]
mod tests;

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::Arc,
};

use sourcefield_core::{
    Config, DataStatus, Distribution, DistributionMember, Observation, Provider, ReleaseFacts,
    Snapshot, SnapshotMode, SourceStatus, distribution_authority,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tokio::task::JoinSet;

use crate::CollectorError;
pub use transport::within_acquisition_budget;
use transport::{ACTIVE, Run, Transport};
pub(crate) use transport::{charge_legacy_attempt, transient};

/// Only unavailable evidence is recoverable from a dated observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Failure {
    Missing,
    Invalid,
    /// A scoped npm tag denial needs independent evidence before classifying absence.
    ScopedTagsDenied,
    Unavailable,
    Withdrawn,
}

impl Failure {
    fn status(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Invalid | Self::ScopedTagsDenied => "invalid",
            Self::Unavailable => "unavailable",
            Self::Withdrawn => "withdrawn",
        }
    }
}

#[derive(Debug)]
struct Selection {
    version: String,
    facts: ReleaseFacts,
    verified: bool,
    observed_at: Option<String>,
}

impl Selection {
    fn new(version: impl Into<String>) -> Self {
        Self {
            version: version.into(),
            facts: ReleaseFacts::default(),
            verified: false,
            observed_at: None,
        }
    }

    fn signed_negative(&self, provider: Provider, now: OffsetDateTime) -> bool {
        matches!(provider, Provider::WinGet | Provider::VsCodeMarketplace)
            && self.version.is_empty()
            && self
                .facts
                .evidence
                .iter()
                .any(|entry| entry == "listing:absent")
            && self
                .facts
                .evidence
                .iter()
                .any(|entry| entry == "github-attestation:v1")
            && self
                .observed_at
                .as_ref()
                .is_some_and(|date| fresh(date, None, None, now))
    }
}

/// Check both public visibility markers and the stable numeric repository identifier.
fn repository_id(record: &serde_json::Value, name: &str) -> Result<u64, Failure> {
    if record["private"] != false
        || record["visibility"] != "public"
        || !record["full_name"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case(name))
    {
        return Err(Failure::Invalid);
    }

    positive_id(record)
}

/// Reject missing, negative and placeholder identifiers.
fn positive_id(record: &serde_json::Value) -> Result<u64, Failure> {
    record["id"]
        .as_u64()
        .filter(|id| *id != 0)
        .ok_or(Failure::Invalid)
}

/// Keep dispatch exhaustive so a new provider requires a concrete acquisition path.
async fn fetch(
    ctx: &Transport,
    provider: Provider,
    member: &DistributionMember,
    selector: &str,
    batch: &mut packages::Batch,
) -> Result<Selection, Failure> {
    use Provider::*;

    match provider {
        NuGet => nuget::fetch(ctx, provider, member, selector).await,
        Npm | VsCodeMarketplace | WinGet => trust::fetch(ctx, provider, member, selector).await,
        CratesIo | PyPi | GoModules | Packagist | Hex | Opam | LuaRocks | MavenCentral => {
            packages::fetch(ctx, provider, member, selector, batch).await
        }
        GitHubReleases | GitHubContainerRegistry | DockerHub | OpenVsx | Homebrew | McpRegistry => {
            channels::fetch(ctx, provider, member, selector).await
        }
    }
}

/// An admitted roster. Only active workers own a copy of their current member.
struct Roster<'a> {
    binding: &'a Distribution,
    authority: String,
    inventory: Option<Arc<trust::Inventory>>,
    discovery_error: Option<Failure>,
    members: Vec<DistributionMember>,
    prior: Vec<Observation>,
}

impl<'a> Roster<'a> {
    async fn resolve(run: &Arc<Run>, binding: &'a Distribution, previous: &Snapshot) -> Self {
        let authority = distribution_authority(binding);
        let source_key = format!("distribution:{}", binding.id);
        let captured = previous.schema_version == 2 && previous.mode != SnapshotMode::Preview;
        let allowed = captured
            && previous.sources.iter().any(|source| {
                source.source == source_key
                    && matches!(
                        source.status,
                        DataStatus::Live | DataStatus::Fallback | DataStatus::Partial
                    )
            });
        let prior = previous
            .observations
            .iter()
            .filter(|item| {
                // A fully withdrawn distribution has no live coverage. Keep that
                // negative evidence without admitting any additional fallback rows.
                let withdrawn = captured
                    && binding.provider == Provider::GoModules
                    && item.status == "withdrawn";

                (allowed || withdrawn)
                    && item.distribution == binding.id
                    && item.authority == authority
            })
            .cloned()
            .collect::<Vec<_>>();
        let mut inventory = None;
        let mut discovery_error = None;

        if binding.manifest.is_some() {
            let ctx = Transport::new(run.clone(), binding.provider, authority.clone());
            let result = trust::discover(&ctx, binding, &prior).await;
            ctx.finish(result.is_ok());

            match result {
                Ok(found) => inventory = Some(Arc::new(found)),
                Err(error) => discovery_error = Some(error),
            }
        }

        let mut members = binding.members.clone();

        if let Some(found) = &inventory {
            members.retain(|member| !found.retired.contains(&member.name));

            for discovered in &found.members {
                if let Some(explicit) = members.iter_mut().find(|m| m.name == discovered.name) {
                    if explicit.planned {
                        *explicit = discovered.clone();
                    } else {
                        let mut selectors =
                            explicit.channels().map(String::from).collect::<Vec<_>>();

                        for selector in discovered.channels() {
                            if !selectors.iter().any(|name| name == selector) {
                                selectors.push(selector.to_owned());
                            }
                        }

                        explicit.selectors = selectors;
                    }
                } else {
                    members.push(discovered.clone());
                }
            }

            for (name, _) in &found.outcomes {
                if !members.iter().any(|member| member.name == *name) {
                    let selectors = prior
                        .iter()
                        .filter(|item| item.name == *name)
                        .map(|item| item.selector.clone())
                        .collect();

                    members.push(DistributionMember {
                        name: name.clone(),
                        selectors,
                        ..DistributionMember::default()
                    });
                }
            }
        } else if discovery_error.is_some() {
            // WHY: An unreachable manifest cannot authorize any new identity. Keep
            // prior verified subjects addressable only to evaluate dated recovery.
            for item in prior.iter().filter(|item| item.verified) {
                if let Some(member) = members.iter_mut().find(|m| m.name == item.name) {
                    if member.planned {
                        member.planned = false;
                        member.selectors = vec![item.selector.clone()];
                    }
                    if !member.channels().any(|selector| selector == item.selector) {
                        let mut selectors = member.channels().map(String::from).collect::<Vec<_>>();
                        selectors.push(item.selector.clone());
                        member.selectors = selectors;
                    }
                } else {
                    members.push(DistributionMember {
                        name: item.name.clone(),
                        selectors: vec![item.selector.clone()],
                        ..DistributionMember::default()
                    });
                }
            }
        }

        members.retain(|member| !member.planned);

        Self {
            binding,
            authority,
            inventory,
            discovery_error,
            members,
            prior,
        }
    }

    fn job(&self, run: Arc<Run>, member: &DistributionMember) -> Job {
        let inventory = self.inventory.clone();
        let error = inventory
            .as_ref()
            .and_then(|found| {
                found
                    .outcomes
                    .iter()
                    .find(|(name, _)| name == &member.name)
                    .map(|(_, reason)| *reason)
            })
            .or_else(|| {
                self.discovery_error.filter(|error| {
                    *error != Failure::Unavailable
                        || !self
                            .binding
                            .members
                            .iter()
                            .any(|item| item.name == member.name && !item.planned)
                })
            });
        let prior = self
            .prior
            .iter()
            .filter(|item| item.name == member.name)
            .cloned()
            .collect();

        Job {
            run,
            provider: self.binding.provider,
            distribution: self.binding.id.clone(),
            authority: self.authority.clone(),
            inventory,
            member: member.clone(),
            error,
            prior,
        }
    }
}

struct Job {
    run: Arc<Run>,
    provider: Provider,
    distribution: String,
    authority: String,
    inventory: Option<Arc<trust::Inventory>>,
    member: DistributionMember,
    error: Option<Failure>,
    prior: Vec<Observation>,
}

impl Job {
    fn discovered(&self, selector: &str) -> Option<&trust::Inventory> {
        self.inventory.as_deref().filter(|inventory| {
            inventory.members.iter().any(|member| {
                member.name == self.member.name && member.channels().any(|name| name == selector)
            })
        })
    }

    async fn execute(self, strict: bool) -> Vec<Observation> {
        let mut observations = Vec::new();
        let mut seen = BTreeSet::new();

        // The entire PyPI project comes from one revision. Keep its evidence
        // deadline and revalidation status with all selections, even on no-store.
        let mut batch = packages::Batch::default();
        let mut shared = None;

        for selector in self.member.channels() {
            if !seen.insert(selector) {
                continue;
            }

            let discovered = self.discovered(selector);
            let policy = discovered.map_or_else(
                || self.authority.clone(),
                |inventory| format!("{}:{}", self.authority, inventory.revision),
            );
            let ctx = shared
                .take()
                .unwrap_or_else(|| Transport::new(self.run.clone(), self.provider, policy));

            let result = match (self.error, discovered) {
                (Some(error), _) => Err(error),
                (None, Some(inventory)) => {
                    trust::fetch_discovered(&ctx, inventory, &self.member, selector).await
                }
                (None, None) => {
                    fetch(&ctx, self.provider, &self.member, selector, &mut batch).await
                }
            };

            let now = OffsetDateTime::now_utc();
            // Only discovered selectors depend on both the inventory and the channel.
            let fallback_until = discovered
                .and_then(|inventory| inventory.fallback_until)
                .into_iter()
                .chain(ctx.fallback_until())
                .min();

            // Preserve the complete prior set. Filtering a withdrawn row out of a
            // conflicting pair would make the remaining row look unambiguous.
            let block_fallback = strict
                || (self.provider == Provider::GoModules
                    && matches!(result, Err(Failure::Unavailable))
                    && self
                        .prior
                        .iter()
                        .any(|row| row.selector == selector && !batch.permits_fallback(row)));

            let mut observation =
                self.resolve(selector, result, block_fallback, now, fallback_until);

            if ctx.revalidated()
                && observation.status == "live"
                && self.member.report.is_none()
                && let Some(previous) = self.prior.iter().find(|row| {
                    row.selector == selector
                        && matches!(row.status.as_str(), "live" | "fallback")
                        && row.version == observation.version
                        && row.facts == observation.facts
                        && row.verified == observation.verified
                        && fresh(
                            &row.observed_at,
                            row.revalidated_at.as_deref(),
                            row.fallback_until.as_deref(),
                            now,
                        )
                })
            {
                observation.revalidated_at = Some(std::mem::replace(
                    &mut observation.observed_at,
                    previous.observed_at.clone(),
                ));
            }

            ctx.finish(observation.status == "live");

            if self.provider == Provider::PyPi {
                shared = Some(ctx);
            }

            observations.push(observation);
        }

        observations
    }

    fn resolve(
        &self,
        selector: &str,
        result: Result<Selection, Failure>,
        block_fallback: bool,
        now: OffsetDateTime,
        fallback_until: Option<OffsetDateTime>,
    ) -> Observation {
        let mut observation = Observation {
            distribution: self.distribution.clone(),
            name: self.member.name.clone(),
            selector: selector.into(),
            version: String::new(),
            status: String::new(),
            observed_at: now.format(&Rfc3339).unwrap_or_default(),
            authority: self.authority.clone(),
            facts: ReleaseFacts::default(),
            fallback_until: None,
            revalidated_at: None,
            verified: false,
        };

        match result {
            Ok(selection) if self.admissible(&selection, selector, now) => {
                observation.status = "live".into();
                observation.version = selection.version;
                observation.facts = selection.facts;
                observation.verified = selection.verified;

                if let Some(date) = selection.observed_at {
                    observation.observed_at = date;
                }
            }
            // Retain a signed negative listing without creating a catalog version or fallback.
            Ok(selection) if selection.signed_negative(self.provider, now) => {
                observation.status = "missing".into();
                observation.facts = selection.facts;
                if let Some(date) = selection.observed_at {
                    observation.observed_at = date;
                }
            }
            Ok(_) => observation.status = "invalid".into(),
            Err(Failure::Unavailable) if !block_fallback => {
                if fallback_until.is_none_or(|limit| now < limit)
                    && let Some(prior) = self.fallback(selector, now)
                {
                    observation = prior.clone();
                    observation.status = "fallback".into();
                } else {
                    observation.status = "unavailable".into();
                }
            }
            Err(error) => observation.status = error.status().into(),
        }

        // Only a checked live pin can undo a withdrawal. Preserve its original
        // date through inconclusive polls without carrying any release facts.
        if self.provider == Provider::GoModules
            && !matches!(selector, "latest" | "prerelease")
            && observation.status != "withdrawn"
            && (observation.status != "live" || crate::go_retractions_unchecked(&observation.facts))
            && let Some(previous) = self
                .prior
                .iter()
                .find(|row| row.selector == selector && row.status == "withdrawn")
        {
            observation.status = "withdrawn".into();
            observation.observed_at.clone_from(&previous.observed_at);
            observation.version.clear();
            observation.facts = ReleaseFacts::default();
            observation.verified = false;
        }

        // A newly fetched restriction can shorten, but never extend, an older deadline.
        if let Some(limit) = fallback_until
            && observation.fallback_until.as_deref().is_none_or(|prior| {
                OffsetDateTime::parse(prior, &Rfc3339).is_ok_and(|old| limit < old)
            })
        {
            observation.fallback_until = limit.format(&Rfc3339).ok();
        }

        observation
    }

    fn admissible(&self, selection: &Selection, selector: &str, now: OffsetDateTime) -> bool {
        if selection.version.is_empty()
            || self
                .provider
                .link(&self.member.name, &selection.version, &selection.facts)
                .is_none()
            || selection
                .observed_at
                .as_ref()
                .is_some_and(|date| !fresh(date, None, None, now))
            || self.discovered(selector).is_some() && !selection.verified
        {
            return false;
        }

        // Immutable archive checksums cannot legitimately follow a moving tag.
        if matches!(self.provider, Provider::CratesIo | Provider::Hex)
            && selection.facts.digest.is_none()
        {
            return false;
        }

        !matches!(
            self.provider,
            Provider::CratesIo | Provider::Hex | Provider::Npm
        ) || !self.prior.iter().any(|old| {
            old.version == selection.version
                && old.facts.digest.is_some()
                && old.facts.digest != selection.facts.digest
        })
    }

    fn fallback(&self, selector: &str, now: OffsetDateTime) -> Option<&Observation> {
        let mut matching = self.prior.iter().filter(|item| {
            item.selector == selector
                && item.name == self.member.name
                && item.distribution == self.distribution
                && item.authority == self.authority
        });
        let item = matching.next()?;

        if matching.next().is_some()
            || !matches!(item.status.as_str(), "live" | "fallback")
            || !fresh(
                &item.observed_at,
                item.revalidated_at.as_deref(),
                item.fallback_until.as_deref(),
                now,
            )
            || self
                .provider
                .link(&item.name, &item.version, &item.facts)
                .is_none()
            || self.discovered(selector).is_some_and(|inventory| {
                !item.verified || item.facts.revision.as_ref() != Some(&inventory.revision)
            })
            || matches!(self.provider, Provider::CratesIo | Provider::Hex)
                && item.facts.digest.is_none()
            || matches!(
                self.provider,
                Provider::VsCodeMarketplace | Provider::WinGet
            ) && !item
                .facts
                .evidence
                .iter()
                .any(|fact| fact == "github-attestation:v1")
            || self.provider == Provider::GoModules
                && (crate::go_retractions_unchecked(&item.facts)
                    || !item
                        .facts
                        .evidence
                        .iter()
                        .any(|fact| fact == packages::go_policy(selector)))
            || self.provider == Provider::NuGet
                && !item
                    .facts
                    .metrics
                    .iter()
                    .any(|metric| metric.kind == "downloads" && metric.period == "lifetime")
        {
            return None;
        }

        Some(item)
    }
}

fn fresh(date: &str, revalidated: Option<&str>, until: Option<&str>, now: OffsetDateTime) -> bool {
    let Ok(observed) = OffsetDateTime::parse(date, &Rfc3339) else {
        return false;
    };

    let Ok(checked) = revalidated
        .map(|v| OffsetDateTime::parse(v, &Rfc3339))
        .transpose()
    else {
        return false;
    };
    let checked = checked.unwrap_or(observed);

    observed <= checked
        && checked <= now
        && now - checked < time::Duration::hours(36)
        && until
            .is_none_or(|date| OffsetDateTime::parse(date, &Rfc3339).is_ok_and(|limit| now < limit))
}

type Results = BTreeMap<(usize, usize), Vec<Observation>>;

/// Round-robin across bindings. Job creation is lazy and task completion never sets display order.
async fn schedule(
    run: Arc<Run>,
    rosters: &[Roster<'_>],
    strict: bool,
) -> Result<Results, CollectorError> {
    let mut tasks = JoinSet::new();
    let mut positions = rosters
        .iter()
        .enumerate()
        .filter(|(_, roster)| !roster.members.is_empty())
        .map(|(index, _)| (index, 0))
        .collect::<VecDeque<_>>();
    let mut results = BTreeMap::new();

    loop {
        while tasks.len() < ACTIVE {
            let Some((index, offset)) = positions.pop_front() else {
                break;
            };

            if let Err(error) = run.check() {
                tasks.shutdown().await;
                return Err(error);
            }

            let roster = &rosters[index];
            let job = roster.job(run.clone(), &roster.members[offset]);

            if offset + 1 < roster.members.len() {
                positions.push_back((index, offset + 1));
            }

            tasks.spawn(async move { ((index, offset), job.execute(strict).await) });
        }

        match tasks.join_next().await {
            Some(Ok((position, rows))) => {
                results.insert(position, rows);
            }
            Some(Err(_)) => {
                tasks.shutdown().await;
                return Err(CollectorError::Client);
            }
            None => break,
        }
    }

    run.check()?;
    Ok(results)
}

fn coverage(rows: &[Observation], incomplete: bool) -> DataStatus {
    if !rows.is_empty() && rows.iter().all(|row| row.status == "fallback") {
        DataStatus::Fallback
    } else if !incomplete && rows.iter().all(|row| row.status == "live") {
        DataStatus::Live
    } else if rows
        .iter()
        .any(|row| matches!(row.status.as_str(), "live" | "fallback"))
    {
        DataStatus::Partial
    } else {
        DataStatus::Missing
    }
}

/// Acquire enabled distributions after legacy collection. Strict failures leave the candidate
/// unchanged. Offline and locked modes must never call this live-only entry point.
/// Supply only the public GitHub credential. Private aggregate credentials belong exclusively
/// to the account collector.
pub async fn collect_distributions(
    config: &Config,
    snapshot: &mut Snapshot,
    previous: &Snapshot,
    strict: bool,
    github_token: Option<&str>,
) -> Result<(), CollectorError> {
    let mut enabled = config
        .distributions
        .iter()
        .filter(|binding| binding.enabled)
        .peekable();

    if enabled.peek().is_none() {
        snapshot.observations.clear();
        snapshot
            .sources
            .retain(|source| !source.source.starts_with("distribution:"));
        return Ok(());
    }

    let run = Arc::new(Run::new(
        OffsetDateTime::now_utc().format(&Rfc3339)?,
        github_token,
    )?);

    collect_enabled(enabled, snapshot, previous, strict, run).await
}

async fn collect_enabled<'a>(
    enabled: impl Iterator<Item = &'a Distribution>,
    snapshot: &mut Snapshot,
    previous: &Snapshot,
    strict: bool,
    run: Arc<Run>,
) -> Result<(), CollectorError> {
    let mut rosters = Vec::new();
    let mut selectors = 0;
    let mut owners = BTreeSet::new();

    for binding in enabled {
        let roster = Roster::resolve(&run, binding, previous).await;

        for member in &roster.members {
            let name = binding
                .provider
                .canonical(&member.name)
                .ok_or_else(|| CollectorError::Response("invalid distribution identity".into()))?;

            if !owners.insert((binding.provider, &binding.source, name)) {
                return Err(CollectorError::Response(
                    "duplicate distribution identity".into(),
                ));
            }

            selectors += member.channels().count();
        }

        // Distribution rows do not create project nodes. Bound the composed selector
        // count independently, including additions from approved publication inventories.
        if selectors > 4096 {
            return Err(CollectorError::Response(
                "distribution selector limit exceeded".into(),
            ));
        }

        rosters.push(roster);
    }

    let mut collected = schedule(run, &rosters, strict).await?;
    let mut observations = Vec::with_capacity(selectors);
    let mut ranges = Vec::with_capacity(rosters.len());

    for (index, roster) in rosters.iter().enumerate() {
        let start = observations.len();

        for offset in 0..roster.members.len() {
            let rows = collected
                .remove(&(index, offset))
                .ok_or(CollectorError::Client)?;
            observations.extend(rows);
        }

        ranges.push(start..observations.len());
    }

    // References can point at later bindings. Resolve them before computing coverage
    // so a conflict affects only the referencing entry and strict publication stays atomic.
    let bindings = rosters.iter().map(|roster| roster.binding);
    for index in sourcefield_core::conflicting_registry_entries(bindings, &observations) {
        let row = &mut observations[index];
        row.status = Failure::Invalid.status().into();
        row.version.clear();
        row.facts = ReleaseFacts::default();
        row.verified = false;
        row.fallback_until = None;
        row.revalidated_at = None;
    }

    let mut sources = Vec::with_capacity(rosters.len());
    for (roster, range) in rosters.iter().zip(ranges) {
        let rows = &observations[range];
        let incomplete = roster.discovery_error.is_some()
            || roster
                .inventory
                .as_ref()
                .is_some_and(|inventory| inventory.partial || inventory.members.is_empty());
        let status = coverage(rows, incomplete);

        if strict && status != DataStatus::Live {
            return Err(CollectorError::Response(
                "required distribution evidence unavailable".into(),
            ));
        }

        if !rows.is_empty() || roster.binding.manifest.is_some() {
            sources.push(SourceStatus {
                source: format!("distribution:{}", roster.binding.id),
                status,
            });
        }
    }

    sources.sort_by(|left, right| left.source.cmp(&right.source));
    snapshot
        .sources
        .retain(|source| !source.source.starts_with("distribution:"));
    snapshot.sources.extend(sources);
    if !observations.is_empty() {
        snapshot.schema_version = 2;
    }

    snapshot.observations = observations;

    if !snapshot.sources.is_empty()
        && snapshot
            .sources
            .iter()
            .all(|source| source.status == DataStatus::Fallback)
    {
        snapshot.mode = SnapshotMode::Fallback;
    } else if snapshot
        .sources
        .iter()
        .any(|source| source.status != DataStatus::Live)
    {
        snapshot.mode = SnapshotMode::Partial;
    } else if !snapshot.observations.is_empty() {
        snapshot.mode = SnapshotMode::Live;
    }

    Ok(())
}
