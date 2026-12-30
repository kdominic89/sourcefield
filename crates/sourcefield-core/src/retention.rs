//! Decide which full snapshots to keep, independent of files and the wall clock.

use std::collections::{BTreeMap, BTreeSet};

use crate::{CollectionConfig, MAX_HISTORY_ENTRIES, ValidationError};
use time::{Date, Duration, OffsetDateTime, UtcOffset};

/// Limits for the full snapshots of one profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistoryRetention {
    /// Maximum number of full snapshots.
    pub limit: usize,
    /// Recent days that keep one snapshot each. Without it, only the newest entries are kept.
    pub daily_days: Option<u32>,
}

impl HistoryRetention {
    /// Read the retention settings of a profile.
    ///
    /// # Errors
    ///
    /// Returns an error when the limit is out of range or leaves no room beyond the daily days.
    pub fn from_config(collection: &CollectionConfig) -> Result<Self, ValidationError> {
        let limit = collection.history_limit;

        if !(1..=MAX_HISTORY_ENTRIES).contains(&limit) {
            return Err(ValidationError::InvalidValue(
                "render or collection settings".into(),
            ));
        }

        if collection
            .history_daily_days
            .is_some_and(|days| days == 0 || days as usize >= limit)
        {
            return Err(ValidationError::InvalidValue(
                "history_daily_days must be at least 1 and below history_limit".into(),
            ));
        }

        Ok(Self {
            limit,
            daily_days: collection.history_daily_days,
        })
    }
}

/// The policy cannot fit the snapshots it must keep into the configured limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistoryLimitReached {
    /// Snapshots left after all permitted thinning.
    pub required: usize,
}

/// Select the snapshots to keep and return their positions in ascending time order.
///
/// Recent days keep their last snapshot. Older weeks keep their first one. Above the limit,
/// the oldest weeks are reduced to one snapshot per month, and only as many as necessary.
/// The first day and every protected day always stay. Applying the result again changes nothing.
///
/// # Errors
///
/// Returns the required count when even monthly snapshots exceed the limit.
pub fn thin_history(
    moments: &[OffsetDateTime],
    protected: &BTreeSet<Date>,
    daily_days: u32,
    limit: usize,
) -> Result<Vec<usize>, HistoryLimitReached> {
    let mut days: BTreeMap<Date, (OffsetDateTime, usize)> = BTreeMap::new();

    for (index, moment) in moments.iter().enumerate() {
        let entry = (*moment, index);
        days.entry(moment.to_offset(UtcOffset::UTC).date())
            .and_modify(|last| *last = entry.max(*last))
            .or_insert(entry);
    }

    let Some(newest) = days.keys().next_back().copied() else {
        return Ok(Vec::new());
    };
    let start = newest
        .checked_sub(Duration::days(i64::from(daily_days) - 1))
        .unwrap_or(Date::MIN);
    let fixed = |day: &Date| *day >= start || protected.contains(day);
    let mut weeks = BTreeSet::new();

    days.retain(|day, _| {
        let week = *day - Duration::days(i64::from(day.weekday().number_days_from_monday()));

        weeks.insert(week) || fixed(day)
    });

    if days.len() > limit {
        let mut months = BTreeSet::new();
        let mut excess = days.len() - limit;

        days.retain(|day, _| {
            if months.insert((day.year(), u8::from(day.month()))) || fixed(day) || excess == 0 {
                return true;
            }

            excess -= 1;
            false
        });
    }

    if days.len() > limit {
        return Err(HistoryLimitReached {
            required: days.len(),
        });
    }

    Ok(days.into_values().map(|(_, index)| index).collect())
}

#[cfg(test)]
mod tests;
