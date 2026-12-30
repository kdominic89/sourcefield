use super::*;
use time::Month;

fn day(year: i32, month: u8, day: u8) -> Date {
    Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap()
}

/// One snapshot at noon on every day of an inclusive range.
fn daily(first: Date, last: Date) -> Vec<OffsetDateTime> {
    (0..=(last - first).whole_days())
        .map(|offset| {
            (first + Duration::days(offset))
                .midnight()
                .assume_utc()
                .replace_hour(12)
                .unwrap()
        })
        .collect()
}

fn keep(
    moments: &[OffsetDateTime],
    protected: &BTreeSet<Date>,
    days: u32,
    limit: usize,
) -> Result<Vec<Date>, HistoryLimitReached> {
    thin_history(moments, protected, days, limit).map(|kept| {
        kept.into_iter()
            .map(|index| moments[index].date())
            .collect()
    })
}

#[test]
fn older_weeks_keep_their_first_snapshot_and_every_protected_day() {
    let first = day(2026, 9, 5);
    let last = day(2027, 12, 31);
    let protected = BTreeSet::from([day(2026, 10, 8), day(2027, 3, 3)]);

    let kept = keep(&daily(first, last), &protected, 90, 1_024).unwrap();

    assert_eq!(kept.first(), Some(&first));
    assert!(protected.iter().all(|date| kept.contains(date)));
    let recent = last - Duration::days(89);
    assert_eq!(kept.iter().filter(|date| **date >= recent).count(), 90);
    let weekly = kept.iter().filter(|date| **date < recent).count() - protected.len();
    assert_eq!(weekly, 57);
}

#[test]
fn daily_runs_end_with_the_same_selection_as_one_pass() {
    let all = daily(day(2026, 9, 5), day(2027, 12, 31));
    let protected = BTreeSet::from([day(2026, 11, 11)]);
    let mut kept: Vec<OffsetDateTime> = Vec::new();

    for moment in &all {
        kept.push(*moment);
        kept = thin_history(&kept, &protected, 90, 1_024)
            .unwrap()
            .into_iter()
            .map(|index| kept[index])
            .collect();
    }

    let once = keep(&all, &protected, 90, 1_024).unwrap();
    assert_eq!(
        kept.iter().map(|moment| moment.date()).collect::<Vec<_>>(),
        once
    );
    assert_eq!(keep(&kept, &protected, 90, 1_024).unwrap(), once);
}

#[test]
fn the_limit_reduces_the_oldest_weeks_first_and_only_as_many_as_needed() {
    let first = day(2026, 9, 5);
    let all = daily(first, day(2027, 12, 31));
    let protected = BTreeSet::from([day(2026, 9, 16)]);
    let weekly = keep(&all, &protected, 90, 1_024).unwrap();

    let kept = keep(&all, &protected, 90, weekly.len() - 5).unwrap();

    let removed = weekly
        .iter()
        .filter(|date| !kept.contains(date))
        .copied()
        .collect::<Vec<_>>();
    // Five oldest weeks go. The first snapshot of each month and the protected day stay.
    assert_eq!(
        removed,
        [
            day(2026, 9, 7),
            day(2026, 9, 14),
            day(2026, 9, 21),
            day(2026, 9, 28),
            day(2026, 10, 12),
        ]
    );
    assert!(kept.contains(&first) && kept.contains(&day(2026, 9, 16)));
    assert_eq!(kept.len(), weekly.len() - 5);
}

#[test]
fn an_impossible_limit_reports_the_required_count() {
    let all = daily(day(2026, 9, 5), day(2027, 12, 31));

    let result = keep(&all, &BTreeSet::new(), 90, 91);

    // 90 days, twelve earlier monthly snapshots and the first week of the partial month.
    let required = result.unwrap_err().required;
    assert_eq!(
        keep(&all, &BTreeSet::new(), 90, required).unwrap().len(),
        required
    );
    assert!(keep(&all, &BTreeSet::new(), 90, required - 1).is_err());
}

#[test]
fn one_day_keeps_its_last_snapshot_across_offsets() {
    let morning = day(2026, 9, 5).midnight().assume_utc();
    let evening = (morning + Duration::hours(20)).to_offset(UtcOffset::from_hms(9, 0, 0).unwrap());

    assert_eq!(
        thin_history(&[evening, morning], &BTreeSet::new(), 1, 1),
        Ok(vec![0])
    );
    assert_eq!(thin_history(&[], &BTreeSet::new(), 1, 1), Ok(Vec::new()));
}
