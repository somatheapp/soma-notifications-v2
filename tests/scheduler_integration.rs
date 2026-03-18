mod common_scheduler;

use anyhow::Result;
use chrono::{TimeZone, Timelike, Utc};
use common_scheduler::{
    current_local_date_for_timezone,
    get_notifications,
    local_date_for_timezone_with_offset,
    setup_clean_database,
    seed_notifications,
    update_user_timezone,
    FixedClock,
};
use notifications_v2::scheduler::{runner::run_scheduler, utils::target_calendar_date, RandomWindowScheduler};

#[tokio::test]
async fn test_happy_path_user_gets_scheduled() -> Result<()> {
    // Setup: Clean database with seed data
    let (ctx, _studies, user_ids) = setup_clean_database().await?;

    // Setup: Fixed clock at 2026-03-25 12:00:00 UTC
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    // Execute: Run scheduler for "Active Study" with 3 daily notifications
    run_scheduler(&ctx, &mut scheduler, "Active Study", 3).await?;

    // Verify: Query notifications directly by user ID
    let notifications_collection = ctx
        .database()
        .collection::<mongodb::bson::Document>("notifications");
    let cursor = notifications_collection
        .find(mongodb::bson::doc! { "user": user_ids.active })
        .await?;

    use futures_util::TryStreamExt;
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

    let expected_local_date = target_calendar_date("America/New_York", &fixed_time, 1)?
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
async fn test_inactive_study_users_not_scheduled() -> Result<()> {
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    run_scheduler(&ctx, &mut scheduler, "Active Study", 3).await?;

    let notifications_collection = ctx.database().collection::<mongodb::bson::Document>("notifications");
    
    let inactive_notifications = notifications_collection
        .find(mongodb::bson::doc! { "user": user_ids.inactive })
        .await?;
    
    use futures_util::TryStreamExt;
    let actual: Vec<mongodb::bson::Document> = inactive_notifications.try_collect().await?;
    
    let expected = 0;
    assert_eq!(actual.len(), expected);

    let active_notifications = notifications_collection
        .find(mongodb::bson::doc! { "user": user_ids.active })
        .await?;
    let active_actual: Vec<mongodb::bson::Document> = active_notifications.try_collect().await?;
    
    let active_expected = 3;
    assert_eq!(active_actual.len(), active_expected);

    Ok(())
}

#[tokio::test]
async fn test_aged_out_users_not_scheduled() -> Result<()> {
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    run_scheduler(&ctx, &mut scheduler, "Active Study", 3).await?;

    let notifications_collection = ctx
        .database()
        .collection::<mongodb::bson::Document>("notifications");

    let aged_out_notifications = notifications_collection
        .find(mongodb::bson::doc! { "user": user_ids.aged_out })
        .await?;
    
    use futures_util::TryStreamExt;
    let actual: Vec<mongodb::bson::Document> = aged_out_notifications.try_collect().await?;
    
    let expected = 0;
    assert_eq!(actual.len(), expected);

    let active_notifications = notifications_collection
        .find(mongodb::bson::doc! { "user": user_ids.active })
        .await?;
    let active_actual: Vec<mongodb::bson::Document> = active_notifications.try_collect().await?;
    
    let active_expected = 3;
    assert_eq!(active_actual.len(), active_expected);

    Ok(())
}

#[tokio::test]
async fn test_already_scheduled_users_not_rescheduled() -> Result<()> {
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let mut scheduler = RandomWindowScheduler::with_clock(clock);
    
    let local_date = current_local_date_for_timezone("America/New_York");
    
    let scheduled_times = vec![
        Utc.with_ymd_and_hms(2026, 3, 25, 14, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 3, 25, 17, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 3, 25, 20, 0, 0).unwrap(),
    ];
    seed_notifications(&ctx, user_ids.active, scheduled_times, &local_date, "America/New_York", None).await?;
    
    run_scheduler(&ctx, &mut scheduler, "Active Study", 3).await?;
    
    let notifications_collection = ctx
        .database()
        .collection::<mongodb::bson::Document>("notifications");
    
    let cursor = notifications_collection
        .find(mongodb::bson::doc! { "user": user_ids.active })
        .await?;
    
    use futures_util::TryStreamExt;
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
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let mut scheduler = RandomWindowScheduler::with_clock(clock);
    
    run_scheduler(&ctx, &mut scheduler, "Active Study", 3).await?;
    
    let notifications_collection = ctx
        .database()
        .collection::<mongodb::bson::Document>("notifications");
    
    let cursor = notifications_collection
        .find(mongodb::bson::doc! { "user": user_ids.active })
        .await?;
    
    use futures_util::TryStreamExt;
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
    
    run_scheduler(&ctx, &mut scheduler, "Active Study", 3).await?;
    
    let cursor = notifications_collection
        .find(mongodb::bson::doc! { "user": user_ids.active })
        .await?;
    
    let actual: Vec<mongodb::bson::Document> = cursor.try_collect().await?;
    
    let expected = 6;
    assert_eq!(actual.len(), expected);
    
    let edt_notifs: Vec<&mongodb::bson::Document> = actual.iter()
        .filter(|n| n.get_str("timezoneWhenScheduled").unwrap() == "America/New_York")
        .collect();
    let pdt_notifs: Vec<&mongodb::bson::Document> = actual.iter()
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
async fn test_pending_only_counts_notifications() -> Result<()> {
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    let local_date = current_local_date_for_timezone("America/New_York");
    let scheduled_times = vec![
        Utc.with_ymd_and_hms(2026, 3, 25, 14, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 3, 25, 17, 0, 0).unwrap(),
    ];
    seed_notifications(
        &ctx,
        user_ids.active,
        scheduled_times,
        &local_date,
        "America/New_York",
        Some("sent"),
    )
    .await?;

    run_scheduler(&ctx, &mut scheduler, "Active Study", 3).await?;

    let notifications = get_notifications(ctx.database(), user_ids.active).await?;
    let pending_count = notifications
        .iter()
        .filter(|n| n.get_str("status").ok() == Some("pending"))
        .count();

    let expected_pending = 3;
    let actual_pending = pending_count;
    assert_eq!(actual_pending, expected_pending);

    Ok(())
}

#[tokio::test]
async fn test_local_date_filters_notifications() -> Result<()> {
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    let local_date_today = current_local_date_for_timezone("America/New_York");
    let local_date_yesterday = local_date_for_timezone_with_offset("America/New_York", -1);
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

    run_scheduler(&ctx, &mut scheduler, "Active Study", 3).await?;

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
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    let fixed_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    let clock = FixedClock::new(fixed_time);
    let mut scheduler = RandomWindowScheduler::with_clock(clock);

    let local_date = current_local_date_for_timezone("America/New_York");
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

    run_scheduler(&ctx, &mut scheduler, "Active Study", 3).await?;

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
