mod common_scheduler;

use anyhow::Result;
use chrono::{TimeZone, Timelike, Utc};
use common_scheduler::{
    get_notifications, insert_user, local_date_at, seed_notifications, setup_clean_database,
    update_user_timezone, FixedClock, UserBuilder,
};
use futures_util::TryStreamExt;
use mongodb::bson::{doc, oid::ObjectId};
use notifications_v2::scheduler::{
    runner::run_scheduler, utils::local_today, RandomWindowScheduler,
};

#[tokio::test]
async fn test_happy_path_user_gets_scheduled() -> Result<()> {
    // Set time to 12:00 UTC (8:00 AM EDT), well before the 9am-5pm EDT window
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);

    let (ctx, user_ids) = setup_clean_database(&clock).await?;

    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    // Execute: Run scheduler with 3 daily notifications
    run_scheduler(&ctx, &mut scheduler, 3).await?;

    // Verify: Query notifications directly by user ID
    let notifications_collection = ctx
        .database()
        .collection::<mongodb::bson::Document>("notifications");
    let cursor = notifications_collection
        .find(mongodb::bson::doc! { "user": user_ids.active })
        .await?;

    let notifications: Vec<mongodb::bson::Document> = cursor.try_collect().await?;

    // Assert: Correct number of notifications
    assert_eq!(notifications.len(), 3);

    // Assert: All notifications have correct user ID
    for notif in &notifications {
        let user_id = notif.get_object_id("user")?;
        assert_eq!(user_id, user_ids.active);
    }

    // Assert: All notifications have correct status
    for notif in &notifications {
        let status = notif.get_str("status")?;
        assert_eq!(status, "pending");
    }

    // Assert: All notifications have correct timezone
    for notif in &notifications {
        let timezone = notif.get_str("timezoneWhenScheduled")?;
        assert_eq!(timezone, "America/New_York");
    }

    let expected_local_date = local_today("America/New_York", &fixed_time)?
        .format("%Y-%m-%d")
        .to_string();

    // Assert: All notifications have correct local date
    for notif in &notifications {
        let local_date = notif.get_str("localDate")?;
        assert_eq!(local_date, expected_local_date);
    }

    // Assert: All scheduled times are within the window (9am-5pm EDT = 13:00-21:00 UTC)
    let mut scheduled_times = Vec::new();
    for notif in &notifications {
        let scheduled_time_bson = notif.get_datetime("scheduledTime")?;
        let scheduled_utc = scheduled_time_bson.to_chrono();

        let hour = scheduled_utc.hour();
        assert!((13..21).contains(&hour));

        scheduled_times.push(scheduled_utc);
    }

    // Sort times for sequential checks
    scheduled_times.sort();

    // Assert: Times are in chronological order (after sorting)
    for i in 1..scheduled_times.len() {
        assert!(scheduled_times[i] > scheduled_times[i - 1]);
    }

    // Assert: Times are at least 60 minutes apart (buffered separation)
    for i in 1..scheduled_times.len() {
        let diff = scheduled_times[i] - scheduled_times[i - 1];
        assert!(
            diff.num_minutes() >= 60,
            "Times are only {} minutes apart",
            diff.num_minutes()
        );
    }

    Ok(())
}

#[tokio::test]
async fn test_already_scheduled_users_not_rescheduled() -> Result<()> {
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let (ctx, user_ids) = setup_clean_database(&clock).await?;

    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    let local_date = local_date_at(&fixed_time, "America/New_York");

    let scheduled_times = vec![
        Utc.with_ymd_and_hms(2026, 3, 25, 14, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 3, 25, 17, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 3, 25, 20, 0, 0).unwrap(),
    ];
    seed_notifications(
        &ctx,
        user_ids.active,
        scheduled_times,
        &local_date,
        "America/New_York",
        None,
    )
    .await?;

    run_scheduler(&ctx, &mut scheduler, 3).await?;

    let notifications_collection = ctx
        .database()
        .collection::<mongodb::bson::Document>("notifications");

    let cursor = notifications_collection
        .find(mongodb::bson::doc! { "user": user_ids.active })
        .await?;

    let actual: Vec<mongodb::bson::Document> = cursor.try_collect().await?;

    let expected = 3;
    assert_eq!(actual.len(), expected);

    for notif in &actual {
        let status = notif.get_str("status")?;
        assert_eq!(status, "pending");
    }

    for notif in &actual {
        let timezone = notif.get_str("timezoneWhenScheduled")?;
        assert_eq!(timezone, "America/New_York");
    }

    Ok(())
}

#[tokio::test]
async fn test_timezone_change_cancels_old_notifications_and_reschedules() -> Result<()> {
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let (ctx, user_ids) = setup_clean_database(&clock).await?;
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    run_scheduler(&ctx, &mut scheduler, 3).await?;

    let notifications_collection = ctx
        .database()
        .collection::<mongodb::bson::Document>("notifications");

    let cursor = notifications_collection
        .find(mongodb::bson::doc! { "user": user_ids.active })
        .await?;

    let initial: Vec<mongodb::bson::Document> = cursor.try_collect().await?;

    let expected = 3;
    assert_eq!(initial.len(), expected);

    for notif in &initial {
        let status = notif.get_str("status")?;
        assert_eq!(status, "pending");
    }

    for notif in &initial {
        let timezone = notif.get_str("timezoneWhenScheduled")?;
        assert_eq!(timezone, "America/New_York");
    }

    update_user_timezone(&ctx, user_ids.active, "America/Los_Angeles").await?;

    run_scheduler(&ctx, &mut scheduler, 3).await?;

    let cursor = notifications_collection
        .find(mongodb::bson::doc! { "user": user_ids.active })
        .await?;

    let actual: Vec<mongodb::bson::Document> = cursor.try_collect().await?;

    let expected = 6;
    assert_eq!(actual.len(), expected);

    let edt_notifs: Vec<&mongodb::bson::Document> = actual
        .iter()
        .filter(|n| n.get_str("timezoneWhenScheduled").unwrap() == "America/New_York")
        .collect();
    let pdt_notifs: Vec<&mongodb::bson::Document> = actual
        .iter()
        .filter(|n| n.get_str("timezoneWhenScheduled").unwrap() == "America/Los_Angeles")
        .collect();

    let expected_edt = 3;
    assert_eq!(edt_notifs.len(), expected_edt);

    let expected_pdt = 3;
    assert_eq!(pdt_notifs.len(), expected_pdt);

    for notif in &edt_notifs {
        let status = notif.get_str("status")?;
        assert_eq!(status, "canceled");
    }

    for notif in &pdt_notifs {
        let status = notif.get_str("status")?;
        assert_eq!(status, "pending");
    }

    Ok(())
}

#[tokio::test]
async fn test_sent_notifications_count_toward_daily_quota() -> Result<()> {
    // Verifies that leaf-status notifications (e.g. "sent") count against the daily quota,
    // so the scheduler only fills the remaining slots rather than scheduling a full new batch.
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let (ctx, user_ids) = setup_clean_database(&clock).await?;
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    let local_date = local_date_at(&fixed_time, "America/New_York");
    // Seed 1 already-sent notification for today
    seed_notifications(
        &ctx,
        user_ids.active,
        vec![Utc.with_ymd_and_hms(2026, 3, 25, 14, 0, 0).unwrap()],
        &local_date,
        "America/New_York",
        Some("sent"),
    )
    .await?;

    // Run scheduler with notification_count=3; 1 is already sent, so only 2 should be added
    run_scheduler(&ctx, &mut scheduler, 3).await?;

    let notifications = get_notifications(ctx.database(), user_ids.active).await?;
    let total_count = notifications.len();
    let sent_count = notifications
        .iter()
        .filter(|n| n.get_str("status").ok() == Some("sent"))
        .count();
    let pending_count = notifications
        .iter()
        .filter(|n| n.get_str("status").ok() == Some("pending"))
        .count();

    // Total should be exactly 3: 1 sent + 2 new pending
    assert_eq!(
        total_count, 3,
        "expected 3 total notifications, got {}",
        total_count
    );
    assert_eq!(
        sent_count, 1,
        "expected 1 sent notification, got {}",
        sent_count
    );
    assert_eq!(
        pending_count, 2,
        "expected 2 pending notifications, got {}",
        pending_count
    );

    Ok(())
}

#[tokio::test]
async fn test_local_date_filters_notifications() -> Result<()> {
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let (ctx, user_ids) = setup_clean_database(&clock).await?;
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    let local_date_today = local_today("America/New_York", &fixed_time)?
        .format("%Y-%m-%d")
        .to_string();
    let local_date_yesterday = local_today("America/New_York", &fixed_time)?
        .pred_opt()
        .unwrap()
        .format("%Y-%m-%d")
        .to_string();

    let scheduled_times = vec![
        Utc.with_ymd_and_hms(2026, 3, 24, 14, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 3, 24, 17, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 3, 24, 20, 0, 0).unwrap(),
    ];
    seed_notifications(
        &ctx,
        user_ids.active,
        scheduled_times,
        &local_date_yesterday,
        "America/New_York",
        None,
    )
    .await?;

    run_scheduler(&ctx, &mut scheduler, 3).await?;

    let notifications = get_notifications(ctx.database(), user_ids.active).await?;
    let today_pending_count = notifications
        .iter()
        .filter(|n| {
            n.get_str("status").ok() == Some("pending")
                && n.get_str("localDate").ok() == Some(local_date_today.as_str())
        })
        .count();

    let expected = 3;
    let actual = today_pending_count;
    assert_eq!(actual, expected);

    Ok(())
}

#[tokio::test]
async fn test_timezone_mismatch_not_counted() -> Result<()> {
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let (ctx, user_ids) = setup_clean_database(&clock).await?;
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    let local_date = local_date_at(&fixed_time, "America/New_York");
    let scheduled_times = vec![
        Utc.with_ymd_and_hms(2026, 3, 25, 14, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 3, 25, 17, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 3, 25, 20, 0, 0).unwrap(),
    ];
    seed_notifications(
        &ctx,
        user_ids.active,
        scheduled_times,
        &local_date,
        "America/Los_Angeles",
        None,
    )
    .await?;

    run_scheduler(&ctx, &mut scheduler, 3).await?;

    let notifications = get_notifications(ctx.database(), user_ids.active).await?;
    let canceled_count = notifications
        .iter()
        .filter(|n| n.get_str("status").ok() == Some("canceled"))
        .count();
    let pending_count = notifications
        .iter()
        .filter(|n| {
            n.get_str("status").ok() == Some("pending")
                && n.get_str("timezoneWhenScheduled").ok() == Some("America/New_York")
        })
        .count();

    let expected_canceled = 3;
    let actual_canceled = canceled_count;
    assert_eq!(actual_canceled, expected_canceled);

    let expected_pending = 3;
    let actual_pending = pending_count;
    assert_eq!(actual_pending, expected_pending);

    Ok(())
}

#[tokio::test]
async fn test_user_without_timezone_not_scheduled() -> Result<()> {
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let (ctx, _) = setup_clean_database(&clock).await?;
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    let user = UserBuilder::new(2).no_timezone().build();
    let user_id = insert_user(&ctx, user).await?;

    run_scheduler(&ctx, &mut scheduler, 1).await?;

    let notifications = get_notifications(ctx.database(), user_id).await?;
    assert_eq!(notifications.len(), 0);

    Ok(())
}

#[tokio::test]
async fn test_user_without_push_tokens_not_scheduled() -> Result<()> {
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let (ctx, _) = setup_clean_database(&clock).await?;
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    let user = UserBuilder::new(2)
        .timezone("America/New_York")
        .no_push_tokens()
        .build();
    let user_id = insert_user(&ctx, user).await?;

    run_scheduler(&ctx, &mut scheduler, 1).await?;

    let notifications = get_notifications(ctx.database(), user_id).await?;
    assert_eq!(notifications.len(), 0);

    Ok(())
}

#[tokio::test]
async fn test_user_with_empty_push_tokens_not_scheduled() -> Result<()> {
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let (ctx, _) = setup_clean_database(&clock).await?;
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    let user = UserBuilder::new(2)
        .timezone("America/New_York")
        .empty_push_tokens()
        .build();
    let user_id = insert_user(&ctx, user).await?;

    run_scheduler(&ctx, &mut scheduler, 1).await?;

    let notifications = get_notifications(ctx.database(), user_id).await?;
    assert_eq!(notifications.len(), 0);

    Ok(())
}

#[tokio::test]
async fn test_user_whose_window_has_passed_is_skipped() -> Result<()> {
    // Fixed clock: 12:00 UTC = 08:00 America/New_York
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let (ctx, user_ids) = setup_clean_database(&clock).await?;
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    // User with window 00:00-02:00 America/New_York = 04:00-06:00 UTC.
    // By 12:00 UTC the window has fully passed, so there are no available slots.
    let past_window_user = doc! {
        "_id": ObjectId::parse_str("000000000000000000000002").unwrap(),
        "settings": {
            "pushTokens": ["push-token-2"],
            "timezone": "America/New_York",
            "notifications": {
                "random": {
                    "start": { "hours": 0, "minutes": 0 },
                    "periodHours": 2,
                    "active": true,
                    "snoozeDuration": 600,
                    "snoozeLimit": 6
                }
            }
        }
    };
    let past_window_user_id = insert_user(&ctx, past_window_user).await?;

    // run_scheduler must not return an error despite the past-window user
    run_scheduler(&ctx, &mut scheduler, 1).await?;

    // The normal user (seeded by setup_clean_database) gets scheduled
    let normal_notifications = get_notifications(ctx.database(), user_ids.active).await?;
    assert_eq!(normal_notifications.len(), 1);

    // The past-window user is silently skipped
    let past_notifications = get_notifications(ctx.database(), past_window_user_id).await?;
    assert_eq!(past_notifications.len(), 0);

    Ok(())
}
