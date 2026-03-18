use crate::{
    models::user::User,
    scheduler::{
        clock::{Clock, SystemClock},
        selector::{DateSelector, RandomSelector},
        utils::{filter_dates_by_window, generate_dates, target_calendar_date, to_utc_moment},
    },
};
use anyhow::Result;
use chrono::{DateTime, Duration, Utc};

pub mod clock;
pub mod selector;
pub mod utils;

pub trait NotificationScheduler {
    fn schedule_for_user(
        &mut self,
        user: &User,
        daily_notifications: i64,
    ) -> Result<Vec<DateTime<Utc>>>;
}

#[derive(Default)]
pub struct RandomWindowScheduler {
    clock: SystemClock,
    selector: RandomSelector,
}

impl RandomWindowScheduler {
    fn buffered_datetime_selection(
        &mut self,
        start: &DateTime<Utc>,
        end: &DateTime<Utc>,
        step: Duration,
        window: Duration,
        total: i64,
    ) -> Result<Vec<DateTime<Utc>>> {
        let mut selected_times = Vec::new();
        let mut possible_dates = generate_dates(start, end, step);

        for _ in 1..=total {
            if let Some(selected) = self.selector.choose(&possible_dates) {
                selected_times.push(selected);
                filter_dates_by_window(&selected, &mut possible_dates, window);
            } else {
                return Err(anyhow::anyhow!("unable to fully schedule"));
            }
        }

        Ok(selected_times)
    }
}

impl NotificationScheduler for RandomWindowScheduler {
    fn schedule_for_user(
        &mut self,
        user: &User,
        daily_notifications: i64,
    ) -> Result<Vec<DateTime<Utc>>> {
        let target_date = target_calendar_date("UTC", &self.clock.now(), 1)?;

        let timezone = user.timezone();
        let start_time = user.start_time()?;
        let end_time = user.end_time()?;

        let start = to_utc_moment(timezone, &target_date, start_time)?;
        let end = to_utc_moment(timezone, &target_date, end_time)?;
        let step = user.step();
        let window = user.window();

        self.buffered_datetime_selection(&start, &end, step, window, daily_notifications)
    }
}
