//! Version-one inventory grammar, lifecycle checks and independent per-channel promotion.

use super::{
    Failure, ManifestSource, Provider, Selection, Transport, commit, document, key, npm, proof,
};
use serde::Deserialize;
use sourcefield_core::{Distribution, DistributionMember, Observation};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    project: String,
    repository: String,
    release: Release,
    #[serde(deserialize_with = "bounded::<_, _, 64>")]
    groups: Vec<Group>,
    #[serde(deserialize_with = "bounded::<_, _, 512>")]
    members: Vec<Member>,
    #[serde(deserialize_with = "bounded::<_, _, 512>")]
    successions: Vec<Succession>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    id: String,
    status: String,
    source_commit: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    id: String,
    label: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Member {
    provider: Provider,
    source: String,
    name: String,
    group: String,
    status: String,
    #[serde(deserialize_with = "bounded::<_, _, 4>")]
    channels: Vec<Channel>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Channel {
    selector: String,
    version: String,
    evidence: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Succession {
    kind: String,
    #[serde(deserialize_with = "bounded::<_, _, 512>")]
    from: Vec<Identity>,
    #[serde(deserialize_with = "bounded::<_, _, 512>")]
    to: Vec<Identity>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Identity {
    provider: Provider,
    source: String,
    name: String,
}

fn bounded<'de, D, T, const LIMIT: usize>(input: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    use serde::de::{Error, SeqAccess, Visitor};
    use std::{fmt, marker::PhantomData};

    struct Array<T, const LIMIT: usize>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>, const LIMIT: usize> Visitor<'de> for Array<T, LIMIT> {
        type Value = Vec<T>;

        fn expecting(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(out, "at most {LIMIT} entries")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut rows = Vec::new();
            while let Some(row) = seq.next_element()? {
                if rows.len() == LIMIT {
                    return Err(A::Error::custom("inventory limit exceeded"));
                }
                rows.push(row);
            }

            Ok(rows)
        }
    }

    input.deserialize_seq(Array::<T, LIMIT>(PhantomData))
}

fn allowed(source: &ManifestSource, name: &str) -> bool {
    source.allowed.iter().any(|entry| {
        entry == name
            || entry.strip_suffix("/*").is_some_and(|scope| {
                scope.starts_with('@')
                    && name
                        .split_once('/')
                        .is_some_and(|(owner, _)| scope == owner)
            })
    })
}

fn npm_id(provider: Provider, source: &str, name: &str) -> bool {
    provider == Provider::Npm
        && source == "npmjs"
        && provider.canonical(name).as_deref() == Some(name)
}

fn lifecycle(
    transitions: &[Succession],
    source: &ManifestSource,
    current: &BTreeMap<String, &str>,
    prior: &BTreeSet<String>,
) -> Result<Vec<String>, Failure> {
    let mut predecessors = BTreeSet::new();
    let mut successors = BTreeSet::new();
    let mut edges = Vec::new();
    for change in transitions {
        let shape = (change.kind.as_str(), change.from.len(), change.to.len());
        if !matches!(
            shape,
            ("rename", 1, 1) | ("split", 1, 2..) | ("merge", 2.., 1)
        ) {
            return Err(Failure::Invalid);
        }

        for id in change.from.iter().chain(&change.to) {
            if !npm_id(id.provider, &id.source, &id.name) || !allowed(source, &id.name) {
                return Err(Failure::Invalid);
            }
        }

        for previous in &change.from {
            if !predecessors.insert(&previous.name)
                || match current.get(&previous.name) {
                    Some(status) => !matches!(*status, "retired" | "withdrawn"),
                    None => !prior.contains(&previous.name),
                }
            {
                return Err(Failure::Invalid);
            }
        }

        for next in &change.to {
            if !successors.insert(&next.name)
                || !matches!(
                    current.get(&next.name),
                    Some(&"published" | &"deprecated" | &"pending")
                )
            {
                return Err(Failure::Invalid);
            }

            for previous in &change.from {
                edges.push(format!("{}:{}:{}", change.kind, previous.name, next.name));
            }
        }
    }

    // One release cannot simultaneously replace and introduce the same identity.
    if !predecessors.is_disjoint(&successors) || edges.len() > 512 {
        return Err(Failure::Invalid);
    }

    Ok(edges)
}

pub(in crate::providers) struct Inventory {
    pub(in crate::providers) revision: String,
    pub(in crate::providers) fallback_until: Option<time::OffsetDateTime>,
    pub(in crate::providers) members: Vec<DistributionMember>,
    pub(in crate::providers) partial: bool,
    pub(in crate::providers) outcomes: Vec<(String, Failure)>,
    pub(in crate::providers) retired: Vec<String>,
    source: ManifestSource,
    digest: String,
    release: Release,
    records: BTreeMap<String, Member>,
    labels: BTreeMap<String, String>,
    previous: BTreeMap<(String, String), (String, String)>,
    edges: Vec<String>,
}

pub(in crate::providers) async fn discover(
    ctx: &Transport,
    distribution: &Distribution,
    previous: &[Observation],
) -> Result<Inventory, Failure> {
    let source = distribution.manifest.as_ref().ok_or(Failure::Invalid)?;
    let file = document(ctx, source).await?;
    ctx.reserve_manifest(file.bytes.len())?;

    let mut inventory = parse(
        distribution,
        previous,
        &file.bytes,
        file.revision,
        file.digest,
    )?;

    // Return the decode permit before another network read can need one.
    drop(file.bytes);
    ctx.confirm_repository(&source.repository, source.repository_id)
        .await?;

    inventory.fallback_until = ctx.fallback_until();

    Ok(inventory)
}

pub(super) fn parse(
    distribution: &Distribution,
    previous: &[Observation],
    bytes: &[u8],
    revision: String,
    digest: String,
) -> Result<Inventory, Failure> {
    let source = distribution.manifest.as_ref().ok_or(Failure::Invalid)?;
    let manifest: Manifest = serde_json::from_slice(bytes).map_err(|_| Failure::Invalid)?;

    // Composition adds the owning domain. Publishers sign only the local project ID.
    let project = distribution.project.as_deref().ok_or(Failure::Invalid)?;
    let local = match project.split_once('/') {
        Some((domain, id)) if domain == distribution.domain => id,
        Some(_) => return Err(Failure::Invalid),
        None => project,
    };

    if distribution.provider != Provider::Npm
        || manifest.schema_version != 1
        || !key(&manifest.project)
        || manifest.project != local
        || manifest.repository != source.repository
        || !key(&manifest.release.id)
        || !commit(&manifest.release.source_commit)
        || !matches!(manifest.release.status.as_str(), "partial" | "complete")
        || manifest.groups.is_empty()
    {
        return Err(Failure::Invalid);
    }

    let mut order = BTreeMap::new();
    for (index, group) in manifest.groups.iter().enumerate() {
        if !key(&group.id)
            || group.label.is_empty()
            || group.label.trim() != group.label
            || group.label.len() > 100
            || !group.label.is_ascii()
            || group.label.chars().any(char::is_control)
            || order.insert(group.id.clone(), index).is_some()
        {
            return Err(Failure::Invalid);
        }
    }

    let mut members = Vec::new();
    let mut records = BTreeMap::new();
    let mut current = BTreeMap::new();
    for entry in manifest.members {
        if !npm_id(entry.provider, &entry.source, &entry.name)
            || !order.contains_key(&entry.group)
            || !matches!(
                entry.status.as_str(),
                "published" | "deprecated" | "pending" | "withdrawn" | "retired"
            )
        {
            return Err(Failure::Invalid);
        }

        let active = matches!(entry.status.as_str(), "published" | "deprecated");
        let mut selectors = Vec::new();
        if active == entry.channels.is_empty() {
            return Err(Failure::Invalid);
        }
        for channel in &entry.channels {
            if !key(&channel.selector)
                || !key(&channel.version)
                || !key(&channel.evidence)
                || selectors.contains(&channel.selector)
            {
                return Err(Failure::Invalid);
            }

            selectors.push(channel.selector.clone());
        }
        if !allowed(source, &entry.name) {
            continue;
        }

        if active {
            members.push(DistributionMember {
                name: entry.name.clone(),
                label: entry.name.clone(),
                summary: String::new(),
                group: entry.group.clone(),
                selectors,
                target: None,
                planned: false,
                report: None,
            });
        }
        if records.insert(entry.name.clone(), entry).is_some() {
            return Err(Failure::Invalid);
        }
    }
    members.sort_by_key(|member| order[&member.group]);
    for (name, entry) in &records {
        current.insert(name.clone(), entry.status.as_str());
    }

    let mut builds = BTreeMap::new();
    let mut prior = BTreeSet::new();
    let authority = sourcefield_core::distribution_authority(distribution);
    for item in previous.iter().filter(|item| {
        item.distribution == distribution.id
            && item.verified
            && item.authority == authority
            && matches!(item.status.as_str(), "live" | "fallback")
    }) {
        prior.insert(item.name.clone());
        let Some(build) = item
            .facts
            .evidence
            .iter()
            .find_map(|e| e.strip_prefix("build:"))
        else {
            continue;
        };
        if let Some(digest) = &item.facts.digest {
            let identity = (item.name.clone(), item.version.clone());
            let artifact = (digest.clone(), build.to_owned());
            if builds
                .insert(identity, artifact.clone())
                .is_some_and(|old| old != artifact)
            {
                return Err(Failure::Invalid);
            }
        }
    }
    let edges = lifecycle(&manifest.successions, source, &current, &prior)?;

    let mut outcomes = Vec::new();
    let mut retired = Vec::new();
    for (name, status) in &current {
        if *status == "withdrawn" {
            outcomes.push((name.clone(), Failure::Withdrawn));
        } else if *status == "retired" {
            retired.push(name.clone());
        }
    }

    for name in prior {
        if allowed(source, &name) && !current.contains_key(&name) {
            outcomes.push((name, Failure::Missing));
        }
    }

    Ok(Inventory {
        fallback_until: None,
        partial: manifest.release.status == "partial",
        outcomes,
        retired,
        revision,
        members,
        source: source.clone(),
        digest,
        release: manifest.release,
        records,
        labels: manifest
            .groups
            .into_iter()
            .map(|g| (g.id, g.label))
            .collect(),
        previous: builds,
        edges,
    })
}

impl Inventory {
    pub(super) fn carried(
        &self,
        name: &str,
        version: &str,
        digest: &str,
        build: &str,
    ) -> Result<bool, Failure> {
        if let Some((old_digest, old_build)) = self.previous.get(&(name.into(), version.into())) {
            if old_digest != digest || old_build != build {
                return Err(Failure::Invalid);
            }

            return Ok(build != self.release.source_commit);
        }
        if build != self.release.source_commit {
            return Err(Failure::Invalid);
        }

        Ok(false)
    }
}

pub(in crate::providers) async fn fetch_discovered(
    ctx: &Transport,
    inventory: &Inventory,
    member: &DistributionMember,
    selector: &str,
) -> Result<Selection, Failure> {
    let entry = inventory
        .records
        .get(&member.name)
        .ok_or(Failure::Invalid)?;
    let channel = entry
        .channels
        .iter()
        .find(|item| item.selector == selector)
        .ok_or(Failure::Missing)?;
    let mut observed = npm::observe(ctx, &entry.name, selector).await?;
    if observed.version != channel.version {
        return Err(Failure::Invalid);
    }

    let digest = observed.facts.digest.as_ref().ok_or(Failure::Missing)?;
    if observed.facts.evidence.is_empty() {
        return Err(Failure::Missing);
    }

    let build = proof::npm(
        ctx,
        &inventory.source,
        &entry.name,
        &observed.version,
        digest,
    )
    .await?;
    if inventory.carried(&entry.name, &observed.version, digest, &build)? {
        observed.facts.evidence.push("carried:v1".into());
    }
    observed.verified = true;
    observed.facts.revision = Some(inventory.revision.clone());
    observed.facts.deprecated |= entry.status == "deprecated";
    observed.facts.evidence.extend([
        format!("group:{}", entry.group),
        format!("group-label:{}", inventory.labels[&entry.group]),
        format!("label:{}", entry.name),
        format!("manifest:{}", inventory.digest),
        format!("release:{}", inventory.release.id),
        format!("status:{}", inventory.release.status),
        format!("source:{}", inventory.release.source_commit),
        format!("build:{build}"),
        format!("proof:{}", channel.evidence),
        format!("repository:{}", inventory.source.repository_id),
        "npm-sigstore:v1".into(),
    ]);
    observed.facts.evidence.extend(
        inventory
            .edges
            .iter()
            .filter(|edge| edge.rsplit(':').next() == Some(&entry.name))
            .cloned(),
    );

    Ok(observed)
}
