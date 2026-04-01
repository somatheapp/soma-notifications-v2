use anyhow::Result;
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

pub fn target_calendar_date(
    timezone_str: &str,
    now: &DateTime<Utc>,
    offset: i64,
) -> Result<NaiveDate> {
    let tz: Tz = timezone_str.parse()?;
    let local_now = now.with_timezone(&tz);
    let local_date = (local_now + Duration::days(offset)).date_naive();

    Ok(local_date)
}

pub fn to_utc_moment(
    timezone_str: &str,
    date: &NaiveDate,
    time: NaiveTime,
) -> Result<DateTime<Utc>> {
    let tz: Tz = timezone_str.parse()?;
    let naive_datetime = date.and_time(time);
    let utc_datetime = tz
        .from_local_datetime(&naive_datetime)
        .earliest()
        .ok_or_else(|| anyhow::anyhow!("Time doesn't exist due to DST gap"))?
        .with_timezone(&Utc);

    Ok(utc_datetime)
}

pub fn round_up_to_next_step(
    now: &DateTime<Utc>,
    window_start: &DateTime<Utc>,
    step: Duration,
) -> DateTime<Utc> {
    if now <= window_start {
        return *window_start;
    }

    let elapsed = *now - *window_start;

    let steps_elapsed = elapsed.num_seconds() / step.num_seconds();

    let last_boundary = *window_start + step * steps_elapsed as i32;

    if last_boundary == *now {
        *now
    } else {
        last_boundary + step
    }
}

pub fn generate_dates(
    start: &DateTime<Utc>,
    end: &DateTime<Utc>,
    step: Duration,
    now: &DateTime<Utc>,
) -> Result<Vec<DateTime<Utc>>> {
    let effective_start = if start > now {
        *start
    } else {
        round_up_to_next_step(now, start, step)
    };

    let mut possible_dates = Vec::new();
    let mut current = effective_start;

    while &current < end {
        possible_dates.push(current);
        current += step;
    }

    Ok(possible_dates)
}

pub fn filter_dates_by_window(
    selected: &DateTime<Utc>,
    possible_dates: &mut Vec<DateTime<Utc>>,
    window: Duration,
) {
    let window_start = *selected - window;
    let window_end = *selected + window;
    possible_dates.retain(|&time| time < window_start || time > window_end);
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDateTime, TimeZone, Timelike};

    use super::*;

    #[test]
    fn test_to_utc_moment() {
        let date = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let time = NaiveTime::from_hms_opt(23, 56, 4).unwrap();
        let expected = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 04:56:04", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let actual = to_utc_moment("America/New_York", &date, time).unwrap();
        assert_eq!(expected, actual)
    }

    #[test]
    fn test_to_utc_moment_invalid_tz() {
        let date = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let time = NaiveTime::from_hms_opt(23, 56, 4).unwrap();
        let actual = to_utc_moment("Mars/Not_A_Timezone", &date, time);
        assert!(actual.is_err());
    }

    #[test]
    fn test_to_utc_moment_invalid_dst_gap() {
        let date = NaiveDate::from_ymd_opt(2026, 3, 8).unwrap();
        let time = NaiveTime::from_hms_opt(2, 30, 0).unwrap();
        let actual = to_utc_moment("America/New_York", &date, time);
        assert!(actual.is_err())
    }

    #[test]
    fn test_target_calendar_date() {
        let datetime = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 12:56:04", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let expected = NaiveDate::from_ymd_opt(2026, 1, 3).unwrap();
        let actual = target_calendar_date("America/New_York", &datetime, 1).unwrap();
        assert_eq!(expected, actual)
    }

    #[test]
    fn test_target_calendar_date_invalid_tz() {
        let datetime = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 04:56:04", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let actual = target_calendar_date("Mars/Not_A_Timezone", &datetime, 1);
        assert!(actual.is_err())
    }

    #[test]
    fn test_generate_dates() {
        let now = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 11:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let start = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 12:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let end = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 13:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let actual = generate_dates(&start, &end, Duration::minutes(10), &now).unwrap();
        assert_eq!(actual.len(), 6)
    }

    #[test]
    fn test_filter_dates_by_window() {
        let base = NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
        let at = |h, m| {
            Utc.from_local_datetime(&base.and_hms_opt(h, m, 0).unwrap())
                .unwrap()
        };
        let now = at(11, 0);
        let start = at(12, 0);
        let end = at(16, 0);
        let selected = at(14, 10);
        let actual_offsets: Vec<i64> = vec![
            0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 200, 210, 220, 230,
        ];
        let expected: Vec<_> = actual_offsets
            .into_iter()
            .filter(|&offset| {
                let selected_offset = 130i64;
                let diff = (offset - selected_offset).abs();
                diff > 60
            })
            .map(|m| start + Duration::minutes(m))
            .collect();

        let mut actual = generate_dates(&start, &end, Duration::minutes(10), &now).unwrap();
        filter_dates_by_window(&selected, &mut actual, Duration::minutes(60));
        assert_eq!(expected, actual)
    }

    #[test]
    fn test_round_up_to_next_step_now_before_start() {
        // If now is before window start, should return window start
        let window_start = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 14:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let now = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 13:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let actual = round_up_to_next_step(&now, &window_start, Duration::minutes(10));
        assert_eq!(actual, window_start);
    }

    #[test]
    fn test_round_up_to_next_step_between_boundaries() {
        // Example: window starts at 2:00 PM, now is 3:03 PM, step is 10 min
        // Should round up to 3:10 PM (next 10-minute boundary)
        let window_start = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 14:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let now = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 15:03:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let expected = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 15:10:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let actual = round_up_to_next_step(&now, &window_start, Duration::minutes(10));
        assert_eq!(actual, expected);
    }

    #[test]
    fn test_round_up_to_next_step_exactly_on_boundary() {
        // If now is exactly 3:10:00, should return 3:10
        let window_start = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 14:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let now = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 15:10:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let expected = now;
        let actual = round_up_to_next_step(&now, &window_start, Duration::minutes(10));
        assert_eq!(actual, expected);
    }

    #[test]
    fn test_round_up_to_next_step_just_past_boundary() {
        // If now is 3:10:03 (3 seconds past boundary), should round to 3:20
        let window_start = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 14:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let now = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 15:10:03", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let expected = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 15:20:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let actual = round_up_to_next_step(&now, &window_start, Duration::minutes(10));
        assert_eq!(actual, expected);
    }

    #[test]
    fn test_generate_dates_filters_past_times() {
        // Current time: 3:03 PM, window: 2:00 PM - 5:00 PM
        // Should start at 3:10 (next 10-min boundary after 3:03)
        let now = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 15:03:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let start = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 14:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let end = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 17:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );

        let actual = generate_dates(&start, &end, Duration::minutes(10), &now).unwrap();

        // First time should be 3:10 PM
        assert!(!actual.is_empty());
        assert_eq!(actual[0].hour(), 15);
        assert_eq!(actual[0].minute(), 10);

        // All returned times should be >= now
        for time in &actual {
            assert!(
                time >= &now,
                "Generated time {:?} is not >= now {:?}",
                time,
                now
            );
        }
    }

    #[test]
    fn test_generate_dates_window_already_passed() {
        // Current time: 11:00 PM, window: 2:00 PM - 10:00 PM (already passed)
        let now = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 23:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let start = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 14:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let end = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 22:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );

        let actual = generate_dates(&start, &end, Duration::minutes(10), &now).unwrap();

        // Should return empty vec (no valid slots)
        assert_eq!(actual.len(), 0);
    }

    #[test]
    fn test_generate_dates_limited_slots_remaining() {
        // Current time: 9:45 PM, window ends at 10:00 PM
        // Only 1 slot should be available (9:50 PM)
        let now = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 21:45:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let start = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 14:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let end = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 22:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );

        let actual = generate_dates(&start, &end, Duration::minutes(10), &now).unwrap();

        // Should have exactly 1 slot at 9:50 PM
        assert_eq!(actual.len(), 1);
        assert_eq!(actual[0].hour(), 21);
        assert_eq!(actual[0].minute(), 50);
    }
}
