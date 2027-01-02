//! One file with every published state: the first one in full, each later one as its changes.
//!
//! A line holds the changed entries of a state and the daily numbers of its UTC day. Applying the
//! lines in order restores every state. Days whose state was not kept carry only their numbers.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{
    Deserialize, Deserializer, Serialize, Serializer,
    de::{MapAccess, Visitor},
    ser::SerializeMap,
};
use serde_json::{Map, Value};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{ProfileState, Provider, Timeline, TimelineChange, TimelineSeries, ValidationError};

/// Version of the line format, written into the first line.
const HISTORY_VERSION: u32 = 1;
/// Parts of a state whose members change on their own. Everything else is one entry per field.
const COLLECTIONS: [&str; 6] = [
    "nodes", "edges", "packages", "activity", "sections", "icons",
];
/// The only collection that is an object instead of a list, so its order has no meaning.
const NAMED: &str = "icons";

fn invalid(reason: impl fmt::Display) -> ValidationError {
    ValidationError::InvalidValue(format!("history: {reason}"))
}

fn moment(at: &str) -> Result<OffsetDateTime, ValidationError> {
    OffsetDateTime::parse(at, &Rfc3339).map_err(|_| invalid("invalid timestamp"))
}

fn day_of(at: &str) -> Result<String, ValidationError> {
    crate::utc_date(at)
        .map(|date| date.to_string())
        .ok_or_else(|| invalid("invalid timestamp"))
}

/// Entries in their written order. A plain JSON map would sort them and lose the display order.
#[derive(Clone, Debug, Default, PartialEq)]
struct Entries(Vec<(String, Value)>);

impl Serialize for Entries {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;

        for (key, value) in &self.0 {
            map.serialize_entry(key, value)?;
        }

        map.end()
    }
}

impl<'de> Deserialize<'de> for Entries {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Ordered;

        impl<'de> Visitor<'de> for Ordered {
            type Value = Entries;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object with changed entries")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Entries, A::Error> {
                let mut entries = Vec::new();
                let mut names = BTreeSet::new();

                while let Some(entry) = map.next_entry::<String, _>()? {
                    if !names.insert(entry.0.clone()) {
                        return Err(serde::de::Error::custom("repeated entry"));
                    }

                    entries.push(entry);
                }

                Ok(Entries(entries))
            }
        }

        deserializer.deserialize_map(Ordered)
    }
}

/// Changes from one state to the next.
#[derive(Clone, Debug, Default, PartialEq)]
struct Change {
    set: Entries,
    gone: Vec<String>,
    order: BTreeMap<String, Vec<String>>,
}

type Counters =
    BTreeMap<Provider, BTreeMap<String, BTreeMap<String, BTreeMap<String, Option<u64>>>>>;

/// What one UTC day adds to the daily numbers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DayRecord {
    /// Provider, unit, period and package with a number that differs from the day before.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    counters: Counters,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    changes: Vec<TimelineChange>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    since: BTreeMap<Provider, String>,
}

/// One line of the file. Without `set` it holds only the numbers of a day.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    version: Option<u32>,
    at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    set: Option<Entries>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    gone: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    order: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    day: Option<DayRecord>,
}

/// Members of one collection in display order.
#[derive(Clone, Default)]
struct Members {
    order: Vec<String>,
    values: BTreeMap<String, Value>,
}

/// A state as separate entries.
#[derive(Clone, Default)]
struct Parts {
    fields: BTreeMap<String, Value>,
    collections: BTreeMap<&'static str, Members>,
}

/// Drop the null fields of an entry. In a change, null stands for a removed field.
fn without_nulls(mut value: Value) -> Value {
    if let Value::Object(fields) = &mut value {
        fields.retain(|_, value| !value.is_null());
    }

    value
}

/// Name a member so that an unchanged one has the same name in every state.
fn member_name(collection: &str, value: &Value) -> String {
    let text = |field: &str| value[field].as_str().unwrap_or_default();

    match collection {
        "edges" => [text("from"), text("to"), text("kind"), text("purpose")].join(">"),
        "activity" => text("date").into(),
        _ => text("id").into(),
    }
}

/// Resolve the collection and member of an entry, or nothing for a field of the state itself.
fn split(key: &str) -> Option<(&'static str, &str)> {
    let (collection, name) = key.split_once('/')?;

    COLLECTIONS
        .into_iter()
        .find(|known| *known == collection)
        .map(|collection| (collection, name))
}

/// Change the named fields of an object and replace everything else.
fn merge(target: &mut Value, change: Value) {
    match (target, change) {
        (Value::Object(fields), Value::Object(changes)) => {
            for (name, value) in changes {
                if value.is_null() {
                    fields.remove(&name);
                } else {
                    fields.insert(name, value);
                }
            }
        }
        (target, change) => *target = change,
    }
}

/// Return what `merge` needs, or nothing for equal values.
fn changed(old: &Value, new: &Value) -> Option<Value> {
    if old == new {
        return None;
    }

    let (Value::Object(old), Value::Object(new)) = (old, new) else {
        return Some(new.clone());
    };

    let updated = new
        .iter()
        .filter(|(name, value)| old.get(*name) != Some(value))
        .map(|(name, value)| (name.clone(), value.clone()));
    let removed = old
        .keys()
        .filter(|name| !new.contains_key(*name))
        .map(|name| (name.clone(), Value::Null));

    Some(updated.chain(removed).collect::<Map<_, _>>().into())
}

impl Parts {
    fn of(state: &ProfileState) -> Result<Self, ValidationError> {
        // Text keeps the short form of single precision numbers, a direct conversion does not.
        let text = serde_json::to_string(state).map_err(invalid)?;
        let document = without_nulls(serde_json::from_str(&text).map_err(invalid)?);
        let Value::Object(document) = document else {
            return Err(invalid("state is not an object"));
        };
        let mut parts = Self::default();

        for (field, value) in document {
            let collection = COLLECTIONS.into_iter().find(|known| *known == field);
            let Some(collection) = collection else {
                // The line itself carries the time.
                if field != "generated_at" {
                    parts.fields.insert(field, without_nulls(value));
                }

                continue;
            };
            let members = parts.collections.entry(collection).or_default();

            match value {
                Value::Object(named) => {
                    for (name, value) in named {
                        members.insert(name, value);
                    }
                }
                Value::Array(items) => {
                    for item in items {
                        let base = member_name(collection, &item);
                        let name = (1..)
                            .map(|number| match number {
                                1 => base.clone(),
                                _ => format!("{base}#{number}"),
                            })
                            .find(|name| !members.values.contains_key(name))
                            .unwrap_or_default();

                        members.insert(name, item);
                    }
                }
                _ => return Err(invalid(format!("{field} has no members"))),
            }
        }

        Ok(parts)
    }

    fn apply(&mut self, change: Change) -> Result<(), ValidationError> {
        for key in change.gone {
            let known = match split(&key) {
                Some((collection, name)) => self
                    .collections
                    .get_mut(collection)
                    .is_some_and(|members| members.remove(name)),
                None => self.fields.remove(&key).is_some(),
            };

            if !known {
                return Err(invalid(format!("{key} is removed but unknown")));
            }
        }

        for (key, value) in change.set.0 {
            let target = match split(&key) {
                Some((collection, name)) => self
                    .collections
                    .entry(collection)
                    .or_default()
                    .entry(name.into()),
                None => self.fields.entry(key).or_default(),
            };

            merge(target, value);
        }

        for (collection, order) in change.order {
            let members = self
                .collections
                .get_mut(collection.as_str())
                .ok_or_else(|| invalid("order of an unknown collection"))?;
            let names = order.iter().collect::<BTreeSet<_>>();

            if names.len() != order.len() || !names.into_iter().eq(members.values.keys()) {
                return Err(invalid(format!("order of {collection} is incomplete")));
            }

            members.order = order;
        }

        Ok(())
    }

    fn change_to(&self, next: &Self) -> Change {
        let mut change = Change::default();
        let none = Members::default();

        for field in self.fields.keys() {
            if !next.fields.contains_key(field) {
                change.gone.push(field.clone());
            }
        }

        for (field, value) in &next.fields {
            let value = match self.fields.get(field) {
                Some(old) => changed(old, value),
                None => Some(value.clone()),
            };

            change
                .set
                .0
                .extend(value.map(|value| (field.clone(), value)));
        }

        for collection in COLLECTIONS {
            let old = self.collections.get(collection).unwrap_or(&none);
            let new = next.collections.get(collection).unwrap_or(&none);
            let key = |name: &String| format!("{collection}/{name}");

            for name in &old.order {
                if !new.values.contains_key(name) {
                    change.gone.push(key(name));
                }
            }

            for name in &new.order {
                let value = &new.values[name];
                let value = match old.values.get(name) {
                    Some(old) => changed(old, value),
                    None => Some(value.clone()),
                };

                change.set.0.extend(value.map(|value| (key(name), value)));
            }

            // Members keep their order and new ones follow, which needs no extra record.
            let kept = old
                .order
                .iter()
                .filter(|name| new.values.contains_key(*name));
            let added = new
                .order
                .iter()
                .filter(|name| !old.values.contains_key(*name));

            if collection != NAMED && !kept.chain(added).eq(new.order.iter()) {
                change.order.insert(collection.into(), new.order.clone());
            }
        }

        change
    }

    fn state(&self, at: &str) -> Result<ProfileState, ValidationError> {
        let mut document: Map<_, _> = self.fields.clone().into_iter().collect();

        document.insert("generated_at".into(), at.into());

        for collection in COLLECTIONS {
            let members = self.collections.get(collection);
            let value = if collection == NAMED {
                members
                    .map(|members| members.values.clone().into_iter().collect::<Map<_, _>>())
                    .unwrap_or_default()
                    .into()
            } else {
                members
                    .into_iter()
                    .flat_map(|members| {
                        members
                            .order
                            .iter()
                            .map(|name| members.values[name].clone())
                    })
                    .collect()
            };

            document.insert(collection.into(), value);
        }

        serde_json::from_value(document.into()).map_err(invalid)
    }
}

impl Members {
    fn insert(&mut self, name: String, value: Value) {
        *self.entry(name) = without_nulls(value);
    }

    fn entry(&mut self, name: String) -> &mut Value {
        if !self.values.contains_key(&name) {
            self.order.push(name.clone());
        }

        self.values.entry(name).or_default()
    }

    fn remove(&mut self, name: &str) -> bool {
        self.order.retain(|known| known != name);

        self.values.remove(name).is_some()
    }
}

/// Every published state with the daily numbers.
#[derive(Default)]
pub struct History {
    states: Vec<(String, Change)>,
    latest: Parts,
    timeline: Timeline,
}

impl History {
    /// Read a file and hand every restored state to `visit`, oldest first.
    ///
    /// # Errors
    ///
    /// Returns an error for an unsupported, unordered or contradictory file and for every error of
    /// `visit`. A partly written file is never accepted.
    pub fn read<E: From<ValidationError>>(
        text: &str,
        mut visit: impl FnMut(ProfileState) -> Result<(), E>,
    ) -> Result<Self, E> {
        let mut history = Self::default();
        let mut days = Vec::new();

        if !text.is_empty() && !text.ends_with('\n') {
            return Err(invalid("the last line is incomplete").into());
        }

        for (index, text) in text.lines().enumerate() {
            let at = |reason: &dyn fmt::Display| invalid(format!("line {}: {reason}", index + 1));
            let line: Line = serde_json::from_str(text).map_err(|error| at(&error))?;

            if line.version != (index == 0).then_some(HISTORY_VERSION) {
                return Err(at(&"unsupported version").into());
            }

            let date = if let Some(set) = line.set {
                history.advance(
                    line.at.clone(),
                    Change {
                        set,
                        gone: line.gone,
                        order: line.order,
                    },
                )?;
                visit(history.latest.state(&line.at)?)?;

                day_of(&line.at)?
            } else {
                if line.day.is_none() || !line.gone.is_empty() || !line.order.is_empty() {
                    return Err(at(&"neither a state nor a day").into());
                }

                line.at
            };

            days.extend(line.day.map(|day| (date, day)));
        }

        history.timeline = timeline_of(days)?;
        history.check_days()?;

        Ok(history)
    }

    /// Start from complete states, oldest first, and numbers that also cover days without a state.
    ///
    /// # Errors
    ///
    /// Returns an error when the states are not in order or a day of a state has no numbers.
    pub fn from_states<'a>(
        states: impl IntoIterator<Item = &'a ProfileState>,
        timeline: Timeline,
    ) -> Result<Self, ValidationError> {
        let mut history = Self {
            timeline,
            ..Self::default()
        };

        for state in states {
            history.append(state)?;
        }

        history.check_days()?;

        Ok(history)
    }

    /// Record a published state. An unchanged state of the same day only updates the numbers.
    ///
    /// # Errors
    ///
    /// Returns an error when the state is older than the last recorded one.
    pub fn record(&mut self, state: &ProfileState) -> Result<(), ValidationError> {
        let day = day_of(&state.generated_at)?;
        let known = match self.states.last() {
            Some((at, _)) => day_of(at)? == day && self.latest_hash() == Some(&state.semantic_hash),
            None => false,
        };

        if !known {
            self.append(state)?;
        }

        self.timeline = self.timeline.record([state])?;

        Ok(())
    }

    /// Daily numbers and changes of all recorded days.
    pub fn timeline(&self) -> &Timeline {
        &self.timeline
    }

    /// Semantic identity of the newest state.
    pub fn latest_hash(&self) -> Option<&str> {
        self.latest.fields.get("semantic_hash")?.as_str()
    }

    /// Restore the newest state.
    ///
    /// # Errors
    ///
    /// Returns an error when the recorded entries do not form a state.
    pub fn latest(&self) -> Result<Option<ProfileState>, ValidationError> {
        self.states
            .last()
            .map(|(at, _)| self.latest.state(at))
            .transpose()
    }

    /// Number of complete states.
    pub fn len(&self) -> usize {
        self.states.len()
    }

    /// Whether no state was recorded yet.
    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// Write the file. Lines of earlier days do not change when a later day is added.
    ///
    /// # Errors
    ///
    /// Returns an error when a recorded value cannot be written.
    pub fn to_text(&self) -> Result<String, ValidationError> {
        let mut days = days_of(&self.timeline).into_iter().peekable();
        let mut lines = Vec::new();
        let day_only = |(at, day)| Line {
            version: None,
            at,
            set: None,
            gone: Vec::new(),
            order: BTreeMap::new(),
            day: Some(day),
        };

        for (index, (at, change)) in self.states.iter().enumerate() {
            let date = day_of(at)?;
            let last_of_day = match self.states.get(index + 1) {
                Some((next, _)) => day_of(next)? != date,
                None => true,
            };

            while let Some(day) = days.next_if(|(name, _)| *name < date) {
                lines.push(day_only(day));
            }

            lines.push(Line {
                version: None,
                at: at.clone(),
                set: Some(change.set.clone()),
                gone: change.gone.clone(),
                order: change.order.clone(),
                day: if last_of_day {
                    days.next_if(|(name, _)| *name == date).map(|(_, day)| day)
                } else {
                    None
                },
            });
        }

        lines.extend(days.map(day_only));

        if let Some(first) = lines.first_mut() {
            first.version = Some(HISTORY_VERSION);
        }

        let mut text = String::new();

        for line in &lines {
            text += &serde_json::to_string(line).map_err(invalid)?;
            text.push('\n');
        }

        Ok(text)
    }

    fn append(&mut self, state: &ProfileState) -> Result<(), ValidationError> {
        let change = self.latest.change_to(&Parts::of(state)?);

        self.advance(state.generated_at.clone(), change)
    }

    fn advance(&mut self, at: String, change: Change) -> Result<(), ValidationError> {
        let time = moment(&at)?;

        if let Some((last, _)) = self.states.last()
            && moment(last)? >= time
        {
            return Err(invalid("a state is not newer than the one before it"));
        }

        self.latest.apply(change.clone())?;
        self.states.push((at, change));

        Ok(())
    }

    fn check_days(&self) -> Result<(), ValidationError> {
        for (at, _) in &self.states {
            if self.timeline.dates.binary_search(&day_of(at)?).is_err() {
                return Err(invalid("a state has no numbers for its day"));
            }
        }

        Ok(())
    }
}

/// Split the daily numbers into what each day changes.
fn days_of(timeline: &Timeline) -> Vec<(String, DayRecord)> {
    let mut changes = timeline.changes.iter().peekable();

    timeline
        .dates
        .iter()
        .enumerate()
        .map(|(index, date)| {
            let mut day = DayRecord::default();

            for series in &timeline.series {
                let value = series.values[index];
                let before = index.checked_sub(1).and_then(|last| series.values[last]);

                if value != before {
                    day.counters
                        .entry(series.provider)
                        .or_default()
                        .entry(series.kind.clone())
                        .or_default()
                        .entry(series.period.clone())
                        .or_default()
                        .insert(series.id.clone(), value);
                }
            }

            while let Some(change) = changes.next_if(|change| change.date == *date) {
                day.changes.push(TimelineChange {
                    date: String::new(),
                    ..change.clone()
                });
            }

            for (provider, periods) in &timeline.since {
                if let Some(start) = periods.get(date) {
                    day.since.insert(*provider, start.clone());
                }
            }

            (date.clone(), day)
        })
        .collect()
}

/// Join the days again. Timeline validation finds unsorted, repeated and contradictory ones.
fn timeline_of(days: Vec<(String, DayRecord)>) -> Result<Timeline, ValidationError> {
    let mut timeline = Timeline::new();
    let mut series: BTreeMap<_, Vec<Option<u64>>> = BTreeMap::new();

    for (index, (date, day)) in days.into_iter().enumerate() {
        for values in series.values_mut() {
            values.push(values.last().copied().flatten());
        }

        for (provider, kinds) in day.counters {
            for (kind, periods) in kinds {
                for (period, packages) in periods {
                    for (id, value) in packages {
                        let key = (provider, id, kind.clone(), period.clone());
                        series.entry(key).or_insert_with(|| vec![None; index + 1])[index] = value;
                    }
                }
            }
        }

        if day.changes.iter().any(|change| !change.date.is_empty()) {
            return Err(invalid("a change repeats its day"));
        }

        timeline
            .changes
            .extend(day.changes.into_iter().map(|change| TimelineChange {
                date: date.clone(),
                ..change
            }));

        for (provider, start) in day.since {
            timeline
                .since
                .entry(provider)
                .or_default()
                .insert(date.clone(), start);
        }

        timeline.dates.push(date);
    }

    timeline.series = series
        .into_iter()
        .map(|((provider, id, kind, period), values)| TimelineSeries {
            provider,
            id,
            kind,
            period,
            values,
        })
        .collect();
    timeline.validate()?;

    Ok(timeline)
}

#[cfg(test)]
mod tests;
