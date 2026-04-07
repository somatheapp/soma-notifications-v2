use crate::{
    models::user::User,
    scheduler::{
        clock::{Clock, SystemClock},
        selector::{DateSelector, RandomSelector},
        utils::{filter_dates_by_window, generate_dates, local_today, to_utc_moment},
    },
};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};

pub mod clock;
pub mod runner;
pub mod selector;
pub mod utils;

pub trait NotificationScheduler {
    fn now(&self) -> DateTime<Utc>;
    fn schedule_for_user(
        &mut self,
        user: &User,
        daily_notifications: i64,
    ) -> Result<Vec<DateTime<Utc>>>;
}

pub struct RandomWindowScheduler<C: Clock = SystemClock> {
    clock: C,
    selector: RandomSelector,
}

impl Default for RandomWindowScheduler<SystemClock> {
    fn default() -> Self {
        Self {
            clock: SystemClock,
            selector: RandomSelector::default(),
        }
    }
}

impl<C: Clock> RandomWindowScheduler<C> {
    #[doc(hidden)]
    pub fn with_clock(clock: C) -> Self {
        Self {
            clock,
            selector: RandomSelector::default(),
        }
    }

    fn buffered_datetime_selection<S>(
        selector: &mut S,
        start: &DateTime<Utc>,
        end: &DateTime<Utc>,
        now: &DateTime<Utc>,
        step: Duration,
        window: Duration,
        total: i64,
    ) -> Result<Vec<DateTime<Utc>>>
    where
        S: DateSelector,
    {
        let mut selected_times = Vec::new();
        tracing::debug!(
            "start end and step for generated dates: {}, {}, {}",
            start,
            end,
            step
        );
        let mut possible_dates = generate_dates(start, end, step, now)?;
        tracing::debug!("generated dates: {:?}", possible_dates);

        for _ in 1..=total {
            tracing::debug!("Available slots: {:?}", possible_dates);
            if let Some(selected) = selector.choose(&possible_dates) {
                selected_times.push(selected);
                filter_dates_by_window(&selected, &mut possible_dates, window);
            } else {
                return Err(anyhow::anyhow!("unable to fully schedule"));
            }
        }

        Ok(selected_times)
    }
}

impl<C: Clock> NotificationScheduler for RandomWindowScheduler<C> {
    fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    fn schedule_for_user(
        &mut self,
        user: &User,
        daily_notifications: i64,
    ) -> Result<Vec<DateTime<Utc>>> {
        let target_date = local_today(user.timezone(), &self.clock.now())?;

        let timezone = user.timezone();
        let start_time = user.start_time()?;
        let end_time = user.end_time()?;

        let start = to_utc_moment(timezone, &target_date, start_time)?;
        let end = to_utc_moment(timezone, &target_date, end_time)?;
        let step = user.step();
        let window = user.window();
        let now = self.clock.now();

        Self::buffered_datetime_selection(
            &mut self.selector,
            &start,
            &end,
            &now,
            step,
            window,
            daily_notifications,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDateTime, TimeZone};

    struct SequentialSelector {
        indices: Vec<usize>,
        current: usize,
    }

    impl SequentialSelector {
        fn new(indices: Vec<usize>) -> Self {
            Self {
                indices,
                current: 0,
            }
        }
    }

    impl DateSelector for SequentialSelector {
        fn choose(&mut self, options: &[DateTime<Utc>]) -> Option<DateTime<Utc>> {
            if self.current >= self.indices.len() || options.is_empty() {
                return None;
            }
            let idx = self.indices[self.current];
            self.current += 1;
            options.get(idx).copied()
        }
    }

    #[test]
    fn test_buffered_datetime_selection_happy_path() {
        let start = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 12:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let end = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 16:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let now = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 11:30:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );

        let mut selector = SequentialSelector::new(vec![0, 0, 0]);

        let actual = RandomWindowScheduler::<SystemClock>::buffered_datetime_selection(
            &mut selector,
            &start,
            &end,
            &now,
            Duration::minutes(10),
            Duration::minutes(60),
            3,
        );

        assert!(actual.is_ok());
        let times = actual.unwrap();
        assert_eq!(times.len(), 3);
    }

    #[test]
    fn test_buffered_datetime_selection_insufficient_dates() {
        let start = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 12:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let end = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 13:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let now = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 11:30:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );

        let mut selector = SequentialSelector::new(vec![0, 1, 2, 3, 4]);

        let actual = RandomWindowScheduler::<SystemClock>::buffered_datetime_selection(
            &mut selector,
            &start,
            &end,
            &now,
            Duration::minutes(10),
            Duration::minutes(60),
            5,
        );

        assert!(actual.is_err());
    }

    #[test]
    fn test_buffered_datetime_selection_single_notification() {
        let start = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 12:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let end = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 13:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let now = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 11:30:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );

        let mut selector = SequentialSelector::new(vec![0]);

        let actual = RandomWindowScheduler::<SystemClock>::buffered_datetime_selection(
            &mut selector,
            &start,
            &end,
            &now,
            Duration::minutes(10),
            Duration::minutes(60),
            1,
        );

        assert!(actual.is_ok());
        assert_eq!(actual.unwrap().len(), 1);
    }

    #[test]
    fn test_buffered_datetime_selection_zero_window() {
        let start = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 12:00:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let end = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 12:30:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );
        let now = Utc.from_utc_datetime(
            &NaiveDateTime::parse_from_str("2026-01-02 11:30:00", "%Y-%m-%d %H:%M:%S").unwrap(),
        );

        let mut selector = SequentialSelector::new(vec![0, 0, 0]);

        let actual = RandomWindowScheduler::<SystemClock>::buffered_datetime_selection(
            &mut selector,
            &start,
            &end,
            &now,
            Duration::minutes(10),
            Duration::minutes(0),
            3,
        );

        assert!(actual.is_ok());
        assert_eq!(actual.unwrap().len(), 3);
    }
}
