//! Unbounded daily counters and inventory changes, independent of retained full snapshots.
//!
//! The document can be expanded to one record per day and built again without loss. Appending,
//! replacing today's record, importing older days and validation all use that single conversion.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

use crate::{NodeKind, ProfileState, Provider, ValidationError};

/// Current timeline document version.
const TIMELINE_SCHEMA_VERSION: u32 = 1;
/// Channel of the newest version, independent of any release line.
const LATEST: &str = "latest";
/// Counter period that only ever grows, so a gap can be spread over the days it covers.
const LIFETIME: &str = "lifetime";

/// Counters for every recorded day and each change of the public inventory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timeline {
    /// Independent document version.
    pub schema_version: u32,
    /// Recorded UTC days in ascending order.
    pub dates: Vec<String>,
    /// Per provider: a day whose lifetime increase covers more than one day, and the day it began.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub since: BTreeMap<Provider, BTreeMap<String, String>>,
    /// One counter per package, unit and period, aligned with the recorded days.
    pub series: Vec<TimelineSeries>,
    /// Changes in date order. The first day lists the initial inventory.
    pub changes: Vec<TimelineChange>,
}

/// One provider counter. Values with different periods or providers are never added.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineSeries {
    /// Package registry.
    pub provider: Provider,
    /// Native package name.
    pub id: String,
    /// Counter unit, such as downloads.
    pub kind: String,
    /// Source-defined period.
    pub period: String,
    /// One value per recorded day, absent when the source supplied none.
    pub values: Vec<Option<u64>>,
}

/// What happened to a project or package.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TimelineChangeKind {
    /// A project appeared.
    ProjectAdded,
    /// A project left the profile.
    ProjectRemoved,
    /// A package appeared.
    PackageAdded,
    /// A package left the profile or was withdrawn.
    PackageRemoved,
    /// A channel was seen for the first time, which does not prove a new release.
    Baseline,
    /// A known channel changed or ended, or a known package opened a new one.
    Version,
}

/// One dated change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TimelineChange {
    /// Recorded UTC day.
    pub date: String,
    /// Type of change.
    pub kind: TimelineChangeKind,
    /// Registry, absent for projects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<Provider>,
    /// Project ID without the graph prefix, or the native package name.
    pub id: String,
    /// Project name at the time it was added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Version channel: latest, a NuGet package major or a provider selector.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    /// Previous version, absent for a new channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// New version, absent for a removed channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

type PackageKey = (Provider, String);
type CounterKey = (Provider, String, String, String);

/// Everything the timeline keeps about one day.
#[derive(Clone, Default)]
struct Day {
    projects: BTreeMap<String, String>,
    packages: BTreeMap<PackageKey, BTreeMap<String, String>>,
    /// Members whose source failed. They keep an earlier record and never start a new one.
    uncertain: BTreeSet<PackageKey>,
    counters: BTreeMap<CounterKey, u64>,
}

fn invalid(reason: &str) -> ValidationError {
    ValidationError::InvalidValue(format!("history timeline: {reason}"))
}

/// UTC calendar day of an RFC 3339 timestamp.
pub fn utc_date(timestamp: &str) -> Option<Date> {
    let moment = OffsetDateTime::parse(timestamp, &Rfc3339).ok()?;

    Some(moment.checked_to_offset(UtcOffset::UTC)?.date())
}

fn parse_date(value: &str) -> Option<Date> {
    let date = utc_date(&format!("{value}T00:00:00Z"))?;

    (date.to_string() == value).then_some(date)
}

impl Day {
    fn observe(state: &ProfileState) -> Self {
        let mut day = Self::default();
        let observed = crate::PackageIndex::new(&state.packages);

        for node in &state.nodes {
            if node.kind == NodeKind::Project {
                let id = node.id.strip_prefix("project:").unwrap_or(&node.id);
                day.projects.insert(id.into(), node.label.clone());
            }

            if node.kind != NodeKind::Package {
                continue;
            }

            let key = (Provider::NuGet, node.label.clone());
            let package = observed.get(&node.label);
            let channels = day.packages.entry(key).or_default();

            if let Some(version) = package
                .and_then(|package| package.version.clone())
                .filter(|version| !version.is_empty())
            {
                channels.insert(LATEST.into(), version);
            } else {
                day.uncertain.insert((Provider::NuGet, node.label.clone()));
            }

            for line in state.release_lines.values().flatten() {
                if let Some(version) = line.version(&node.label) {
                    channels.insert(line.major.to_string(), version.into());
                }
            }

            if let Some(value) = package.and_then(|package| package.total_downloads) {
                let id = node.label.clone();
                let counter = (Provider::NuGet, id, "downloads".into(), LIFETIME.into());
                day.counters.insert(counter, value);
            }
        }

        for section in &state.sections {
            for row in &section.rows {
                let key = (section.provider, row.name.clone());

                match row.status.as_str() {
                    "planned" | "withdrawn" => continue,
                    "live" | "fallback" => {
                        day.packages
                            .entry(key)
                            .or_default()
                            .insert(row.selector.clone(), row.version.clone());
                    }
                    _ => {
                        day.packages.entry(key.clone()).or_default();
                        day.uncertain.insert(key);
                    }
                }

                for metric in &row.metrics {
                    let (kind, period) = (metric.kind.clone(), metric.period.clone());
                    day.counters
                        .entry((section.provider, row.name.clone(), kind, period))
                        .or_insert(metric.value);
                }
            }
        }

        day
    }
}

fn project_change(date: &str, kind: TimelineChangeKind, id: &str) -> TimelineChange {
    TimelineChange {
        date: date.into(),
        kind,
        provider: None,
        id: id.into(),
        label: None,
        channel: None,
        from: None,
        to: None,
    }
}

fn package_change(date: &str, kind: TimelineChangeKind, key: &PackageKey) -> TimelineChange {
    TimelineChange {
        provider: Some(key.0),
        ..project_change(date, kind, &key.1)
    }
}

impl Timeline {
    /// Start with an empty record.
    pub fn new() -> Self {
        Self::build(BTreeMap::new())
    }

    /// Record a state under its UTC day. A later state of the same day replaces the earlier one.
    ///
    /// # Errors
    ///
    /// Returns an error when a stored date or the state's own timestamp is invalid.
    pub fn record<'a>(
        &self,
        states: impl IntoIterator<Item = &'a ProfileState>,
    ) -> Result<Self, ValidationError> {
        let mut days = self.expand()?;

        for state in states {
            let date = utc_date(&state.generated_at).ok_or_else(|| invalid("state timestamp"))?;
            days.insert(date, Day::observe(state));
        }

        Ok(Self::build(days))
    }

    /// Days on which a project or package appeared or disappeared, including the first day.
    pub fn inventory_days(&self) -> BTreeSet<Date> {
        self.changes
            .iter()
            .filter(|change| {
                !matches!(
                    change.kind,
                    TimelineChangeKind::Baseline | TimelineChangeKind::Version
                )
            })
            .filter_map(|change| parse_date(&change.date))
            .collect()
    }

    /// Whether a day has a record.
    pub fn contains(&self, date: Date) -> bool {
        self.dates.binary_search(&date.to_string()).is_ok()
    }

    /// Check the document by replaying it. The browser and artifact validator use the same rules.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown version or any unsorted, incomplete or contradictory record.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.schema_version != TIMELINE_SCHEMA_VERSION {
            return Err(invalid("unsupported schema"));
        }

        crate::xml_text::validate(self)?;

        if !self.dates.is_sorted_by(|left, right| left < right) {
            return Err(invalid("dates are not ascending"));
        }

        let known = |date: &String| self.dates.binary_search(date).is_ok();
        let periods = self.since.values().flatten();

        if self.since.values().any(BTreeMap::is_empty)
            || periods
                .into_iter()
                .any(|(end, start)| start >= end || !known(start) || !known(end))
        {
            return Err(invalid("period"));
        }

        if self.series.iter().any(|series| {
            [&series.id, &series.kind, &series.period]
                .iter()
                .any(|text| text.is_empty())
        }) {
            return Err(invalid("series name"));
        }

        let key = |series: &TimelineSeries| {
            (
                series.provider.as_str(),
                series.id.clone(),
                series.kind.clone(),
                series.period.clone(),
            )
        };

        if self.series.iter().map(key).collect::<BTreeSet<_>>().len() != self.series.len() {
            return Err(invalid("duplicate series"));
        }

        self.expand().map(|_| ())
    }

    fn expand(&self) -> Result<BTreeMap<Date, Day>, ValidationError> {
        let mut days = BTreeMap::new();
        let mut known = Day::default();
        let mut changes = self.changes.iter().peekable();

        if self
            .series
            .iter()
            .any(|series| series.values.len() != self.dates.len())
        {
            return Err(invalid("series length"));
        }

        for (index, name) in self.dates.iter().enumerate() {
            let date = parse_date(name).ok_or_else(|| invalid("date"))?;

            while let Some(change) = changes.next_if(|change| &change.date == name) {
                known.apply(change)?;
            }

            let mut day = known.clone();

            for series in &self.series {
                if let Some(Some(value)) = series.values.get(index) {
                    day.counters.insert(
                        (
                            series.provider,
                            series.id.clone(),
                            series.kind.clone(),
                            series.period.clone(),
                        ),
                        *value,
                    );
                }
            }

            days.insert(date, day);
        }

        if changes.next().is_some() {
            return Err(invalid("change without a recorded day"));
        }

        Ok(days)
    }

    fn build(days: BTreeMap<Date, Day>) -> Self {
        let mut result = Self {
            schema_version: TIMELINE_SCHEMA_VERSION,
            dates: days.keys().map(Date::to_string).collect(),
            since: BTreeMap::new(),
            series: Vec::new(),
            changes: Vec::new(),
        };
        let mut known = Day::default();
        let mut series: BTreeMap<CounterKey, Vec<Option<u64>>> = BTreeMap::new();
        let mut lifetime: BTreeMap<&CounterKey, u64> = BTreeMap::new();
        let mut updated: BTreeMap<Provider, Date> = BTreeMap::new();

        for (index, (date, day)) in days.iter().enumerate() {
            known.advance(day, &date.to_string(), &mut result.changes);

            for (key, value) in &day.counters {
                series
                    .entry(key.clone())
                    .or_insert_with(|| vec![None; days.len()])[index] = Some(*value);
            }

            // A source that stands still and then jumps reports one increase for the whole period.
            let mut fresh = BTreeSet::new();

            for (key, value) in day.counters.iter().filter(|(key, _)| key.3 == LIFETIME) {
                if lifetime
                    .insert(key, *value)
                    .is_some_and(|old| old != *value)
                {
                    fresh.insert(key.0);
                }

                updated.entry(key.0).or_insert(*date);
            }

            for provider in fresh {
                if let Some(last) = updated.insert(provider, *date)
                    && (*date - last).whole_days() > 1
                {
                    result
                        .since
                        .entry(provider)
                        .or_default()
                        .insert(date.to_string(), last.to_string());
                }
            }
        }

        result.series = series
            .into_iter()
            .map(|((provider, id, kind, period), values)| TimelineSeries {
                provider,
                id,
                kind,
                period,
                values,
            })
            .collect();

        result
    }
}

impl Default for Timeline {
    fn default() -> Self {
        Self::new()
    }
}

impl Day {
    /// Replay one stored change on top of the known inventory. Every change must take effect.
    fn apply(&mut self, change: &TimelineChange) -> Result<(), ValidationError> {
        use TimelineChangeKind::{Baseline, PackageAdded, ProjectAdded, ProjectRemoved, Version};

        let versioned = matches!(change.kind, Baseline | Version);
        let project = matches!(change.kind, ProjectAdded | ProjectRemoved);

        let texts = [&change.label, &change.channel, &change.from, &change.to];

        if change.id.is_empty()
            || texts.into_iter().flatten().any(String::is_empty)
            || change.provider.is_none() != project
            || change.label.is_some() != (change.kind == ProjectAdded)
            || change.channel.is_some() != versioned
            || !versioned && (change.from.is_some() || change.to.is_some())
            || versioned && change.from == change.to
            || change.kind == Baseline && change.from.is_some()
        {
            return Err(invalid("change fields"));
        }

        let Some(provider) = change.provider else {
            let applied = match &change.label {
                Some(label) => self
                    .projects
                    .insert(change.id.clone(), label.clone())
                    .is_none(),
                None => self.projects.remove(&change.id).is_some(),
            };

            return applied
                .then_some(())
                .ok_or_else(|| invalid("project change"));
        };

        let key = (provider, change.id.clone());
        let applied = match (&change.channel, change.kind) {
            (None, PackageAdded) => self.packages.insert(key, BTreeMap::new()).is_none(),
            (None, _) => self.packages.remove(&key).is_some(),
            (Some(channel), _) => {
                let versions = self
                    .packages
                    .get_mut(&key)
                    .ok_or_else(|| invalid("version of an unknown package"))?;
                let old = match &change.to {
                    Some(version) => versions.insert(channel.clone(), version.clone()),
                    None => versions.remove(channel),
                };

                old == change.from
            }
        };

        applied
            .then_some(())
            .ok_or_else(|| invalid("package change"))
    }

    /// Emit the differences to the next day and adopt it as the known inventory.
    fn advance(&mut self, next: &Self, date: &str, changes: &mut Vec<TimelineChange>) {
        use TimelineChangeKind::{
            Baseline, PackageAdded, PackageRemoved, ProjectAdded, ProjectRemoved, Version,
        };

        for id in self.projects.keys() {
            if !next.projects.contains_key(id) {
                changes.push(project_change(date, ProjectRemoved, id));
            }
        }

        self.projects.retain(|id, _| next.projects.contains_key(id));

        for (id, label) in &next.projects {
            // A renamed project keeps its first label. Only its identity marks a change.
            if !self.projects.contains_key(id) {
                self.projects.insert(id.clone(), label.clone());
                changes.push(TimelineChange {
                    label: Some(label.clone()),
                    ..project_change(date, ProjectAdded, id)
                });
            }
        }

        for key in self.packages.keys() {
            if !next.packages.contains_key(key) {
                changes.push(package_change(date, PackageRemoved, key));
            }
        }

        self.packages
            .retain(|key, _| next.packages.contains_key(key));

        for (key, versions) in &next.packages {
            let uncertain = next.uncertain.contains(key);
            let added = !self.packages.contains_key(key);

            if added {
                // NuGet members are authored in the graph. Other members need a first release.
                if uncertain && versions.is_empty() && key.0 != Provider::NuGet {
                    continue;
                }

                changes.push(package_change(date, PackageAdded, key));
            }

            // Release lines come from a separate source. Without any line, its answer is unknown.
            let lines = key.0 != Provider::NuGet || versions.keys().any(|name| name != LATEST);
            let known = self.packages.entry(key.clone()).or_default();
            let first_lines = key.0 == Provider::NuGet && known.keys().all(|name| name == LATEST);
            let channels = known
                .keys()
                .chain(versions.keys())
                .cloned()
                .collect::<BTreeSet<_>>();

            for channel in channels {
                let (from, to) = (
                    known.get(&channel).cloned(),
                    versions.get(&channel).cloned(),
                );

                let unknown = uncertain || channel != LATEST && !lines;

                if from == to || to.is_none() && unknown {
                    continue;
                }

                match &to {
                    Some(version) => known.insert(channel.clone(), version.clone()),
                    None => known.remove(&channel),
                };

                // An added package brings its versions along. Release lines are collected
                // separately, so their first appearance describes older releases too.
                let baseline = added || first_lines && channel != LATEST;
                let kind = if baseline { Baseline } else { Version };

                changes.push(TimelineChange {
                    channel: Some(channel),
                    from,
                    to,
                    ..package_change(date, kind, key)
                });
            }
        }
    }
}

#[cfg(test)]
mod tests;
