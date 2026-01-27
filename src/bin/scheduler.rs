use anyhow::Result;
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use notifications_v2::db::{DatabaseContext, UserStore};
use rand::seq::IndexedRandom;

fn to_utc_moment(timezone_str: &str, date: &NaiveDate, time: NaiveTime) -> Result<DateTime<Utc>> {
    let tz: Tz = timezone_str.parse()?;
    let naive_datetime = date.and_time(time);
    let utc_datetime = tz
        .from_local_datetime(&naive_datetime)
        .earliest()
        .ok_or_else(|| anyhow::anyhow!("Time doesn't exist due to DST gap"))?
        .with_timezone(&Utc);

    Ok(utc_datetime)
}

fn target_calendar_date(timezone_str: &str, now: &DateTime<Utc>, offset: i64) -> Result<NaiveDate> {
    let tz: Tz = timezone_str.parse()?;
    let local_now = now.with_timezone(&tz);
    let local_date = (local_now + Duration::days(offset)).date_naive();

    Ok(local_date)
}

fn generate_dates(
    start: &DateTime<Utc>,
    end: &DateTime<Utc>,
    step: Duration,
) -> Vec<DateTime<Utc>> {
    let mut possible_dates = Vec::new();
    let mut current = *start;

    while &current < end {
        possible_dates.push(current);
        current += step;
    }

    possible_dates
}

fn filter_dates_by_window(
    selected: &DateTime<Utc>,
    possible_dates: &mut Vec<DateTime<Utc>>,
    window: Duration,
) {
    possible_dates.retain(|&time| {
        let start = *selected;
        let end = start + window;

        time <= start || time > end
    })
}

fn buffered_datetime_selection(
    start: &DateTime<Utc>,
    end: &DateTime<Utc>,
    step: Duration,
    window: Duration,
    total: i64,
) -> Result<Vec<DateTime<Utc>>> {
    let mut selected_times = Vec::new();
    let mut possible_dates = generate_dates(start, end, step);

    for _ in 1..=total {
        if let Some(&selected) = possible_dates.choose(&mut rand::rng()) {
            selected_times.push(selected);
            filter_dates_by_window(&selected, &mut possible_dates, window);
        } else {
            return Err(anyhow::anyhow!("unable to fully schedule"));
        }
    }

    Ok(selected_times)
}

async fn run_scheduler(ctx: &DatabaseContext) -> Result<()> {
    // SCHEDULER MAIN LOOP:
    // 1. Determine the 'target_date' for the scheduling window (usually T+1).
    // 2. Fetch all 'active' users who do not have a valid schedule for that date.
    //    - A schedule is valid if it has 'pending' jobs matching the user's current timezone.
    // 3. For each identified user:
    //    a. Parse user-specific constraints (start_time, end_time, notification_count).
    //    b. Generate a new set of UTC timestamps using the Buffered Selection Algorithm.
    //    c. Execute an atomic-ish 'Reschedule' operation:
    //       - Mark all existing 'pending' jobs for this user/date as 'cancelled'.
    //       - Insert the newly generated jobs with 'pending' status.
    // 4. Log success/failure per user to ensure one failure doesn't halt the batch.

    let daily_notifications = str::parse(&dotenvy::var("DAILY_NOTIFICATIONS").unwrap())?;
    let target_date = target_calendar_date("UTC", &Utc::now(), 1)?;
    let users_needing_schedule = ctx.find_users_needing_schedule(&target_date, 1).await?;

    for user in users_needing_schedule.iter() {
        let timezone = user.timezone();
        let start_time = user.start_time()?;
        let end_time = user.end_time()?;

        let start = to_utc_moment(timezone, &target_date, start_time)?;
        let end = to_utc_moment(timezone, &target_date, end_time)?;
        let step = user.step();
        let window = user.window();
        let notification_times =
            buffered_datetime_selection(&start, &end, step, window, daily_notifications);
    }

    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let ctx = DatabaseContext::init().await?;

    run_scheduler(&ctx).await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDateTime;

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
        let start = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 12:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let end = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 13:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let actual = generate_dates(&start, &end, Duration::minutes(10));
        assert_eq!(actual.len(), 6)
    }

    #[test]
    fn test_filter_dates_by_window() {
        let base = NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
        let at = |h, m| {
            Utc.from_local_datetime(&base.and_hms_opt(h, m, 0).unwrap())
                .unwrap()
        };
        let start = at(12, 0);
        let end = at(16, 0);
        let selected = at(14, 10);
        let actual_offsets = vec![
            0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 200, 210, 220, 230,
        ];
        let expected: Vec<_> = actual_offsets
            .into_iter()
            .map(|m| start + Duration::minutes(m))
            .collect();

        let mut actual = generate_dates(&start, &end, Duration::minutes(10));
        filter_dates_by_window(&selected, &mut actual, Duration::minutes(60));
        assert_eq!(expected, actual)
    }
}
