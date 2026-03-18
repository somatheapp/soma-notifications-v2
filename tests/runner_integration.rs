mod common_runner;

use anyhow::Result;
use chrono::{Duration, TimeZone, Utc};
use mongodb::bson::oid::ObjectId;
use common_runner::{get_notifications, seed_notifications, setup_clean_database};
use notifications_v2::runner::send_notifications;
use notifications_v2::push_service::{PushResult, PushService};
use notifications_v2::models::{notification::Notification, user::User};

struct MockPushService {
    has_errors: bool,
    receipt_ids: Vec<String>,
}

struct MockPushServiceBuilder {
    has_errors: Option<bool>,
    receipt_ids: Option<Vec<String>>,
}

impl MockPushService {
    fn builder() -> MockPushServiceBuilder {
        MockPushServiceBuilder {
            has_errors: None,
            receipt_ids: None,
        }
    }
}

impl MockPushServiceBuilder {
    fn with_errors(mut self, has_errors: bool) -> Self {
        self.has_errors = Some(has_errors);
        self
    }

    fn with_receipt_count(mut self, count: usize) -> Self {
        self.receipt_ids = Some((0..count).map(|i| format!("receipt-{}", i)).collect());
        self
    }

    fn build(self) -> MockPushService {
        MockPushService {
            has_errors: self.has_errors.expect("MockPushService: must call with_errors()"),
            receipt_ids: self
                .receipt_ids
                .expect("MockPushService: must call with_receipt_count()"),
        }
    }
}

impl PushService for MockPushService {
    async fn send(&self, _user: &User, _notification: &Notification) -> Result<PushResult> {
        Ok(PushResult {
            has_errors: self.has_errors,
            receipt_ids: self.receipt_ids.clone(),
        })
    }
}

struct NeverCalledMockPushService;

impl PushService for NeverCalledMockPushService {
    async fn send(&self, _user: &User, _notification: &Notification) -> Result<PushResult> {
        panic!("Push service should never be called in this test scenario");
    }
}

#[tokio::test]
async fn test_send_notifications_happy_path() -> Result<()> {
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    let user_id = user_ids.active;
    
    // Create notification scheduled in the past (ready to send)
    let scheduled_time = Utc.with_ymd_and_hms(2020, 1, 1, 12, 0, 0).unwrap();
    let local_date = "2026-03-25";
    seed_notifications(
        &ctx,
        user_id,
        vec![scheduled_time],
        local_date,
        "America/New_York",
        None,
    ).await?;
    
    let db = ctx.database().clone();
    
    let mock = MockPushService::builder()
        .with_errors(false)
        .with_receipt_count(1)
        .build();
    send_notifications(ctx, mock).await?;
    
    let notifications = get_notifications(&db, user_id).await?;
    
    let actual_status = notifications[0].get_str("status")?;
    let expected_status = "sent";
    assert_eq!(actual_status, expected_status);
    
    Ok(())
}

#[tokio::test]
async fn test_send_notifications_processes_multiple() -> Result<()> {
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    
    let scheduled_times = vec![
        Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 3, 25, 13, 0, 0).unwrap(),
        Utc.with_ymd_and_hms(2026, 3, 25, 14, 0, 0).unwrap(),
    ];
    
    seed_notifications(
        &ctx,
        user_ids.active,
        scheduled_times,
        "2026-03-25",
        "America/New_York",
        None,
    ).await?;
    
    let db = ctx.database().clone();
    let mock = MockPushService::builder()
        .with_errors(false)
        .with_receipt_count(1)
        .build();
    send_notifications(ctx, mock).await?;
    
    let notifications = get_notifications(&db, user_ids.active).await?;
    
    let expected_count = 3;
    let actual_count = notifications.len();
    assert_eq!(actual_count, expected_count);
    
    for notification in &notifications {
        let expected = "sent";
        let actual = notification.get_str("status")?;
        assert_eq!(actual, expected);
    }
    
    Ok(())
}


#[tokio::test]
async fn test_send_notifications_partial_failure() -> Result<()> {
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    let scheduled_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    
    seed_notifications(
        &ctx,
        user_ids.active,
        vec![scheduled_time],
        "2026-03-25",
        "America/New_York",
        None,
    ).await?;
    
    let db = ctx.database().clone();
    let mock = MockPushService::builder()
        .with_errors(true)
        .with_receipt_count(2)
        .build();
    send_notifications(ctx, mock).await?;
    
    let notifications = get_notifications(&db, user_ids.active).await?;
    
    let expected = "partial-failure";
    let actual = notifications[0].get_str("status")?;
    assert_eq!(actual, expected);
    
    Ok(())
}


#[tokio::test]
async fn test_send_notifications_timezone_mismatch() -> Result<()> {
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    let scheduled_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    
    // User has "America/New_York", notification has "America/Los_Angeles"
    seed_notifications(
        &ctx,
        user_ids.active,
        vec![scheduled_time],
        "2026-03-25",
        "America/Los_Angeles",
        None,
    ).await?;
    
    let db = ctx.database().clone();
    let mock = NeverCalledMockPushService;
    send_notifications(ctx, mock).await?;
    
    let notifications = get_notifications(&db, user_ids.active).await?;
    
    let expected = "canceled";
    let actual = notifications[0].get_str("status")?;
    assert_eq!(actual, expected);
    
    Ok(())
}

#[tokio::test]
async fn test_send_notifications_complete_failure() -> Result<()> {
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    let scheduled_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    
    seed_notifications(
        &ctx,
        user_ids.active,
        vec![scheduled_time],
        "2026-03-25",
        "America/New_York",
        None,
    ).await?;
    
    let db = ctx.database().clone();
    let mock = MockPushService::builder()
        .with_errors(true)
        .with_receipt_count(0)
        .build();
    send_notifications(ctx, mock).await?;
    
    let notifications = get_notifications(&db, user_ids.active).await?;
    
    let expected = "failed";
    let actual = notifications[0].get_str("status")?;
    assert_eq!(actual, expected);
    
    Ok(())
}

#[tokio::test]
async fn test_send_notifications_no_receipts_no_errors() -> Result<()> {
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    let scheduled_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    
    seed_notifications(
        &ctx,
        user_ids.active,
        vec![scheduled_time],
        "2026-03-25",
        "America/New_York",
        None,
    ).await?;
    
    let db = ctx.database().clone();
    let mock = MockPushService::builder()
        .with_errors(false)
        .with_receipt_count(0)
        .build();
    send_notifications(ctx, mock).await?;
    
    let notifications = get_notifications(&db, user_ids.active).await?;
    
    let expected = "sent-no-receipts";
    let actual = notifications[0].get_str("status")?;
    assert_eq!(actual, expected);
    
    Ok(())
}

#[tokio::test]
async fn test_send_notifications_user_not_found() -> Result<()> {
    let (ctx, _studies, _user_ids) = setup_clean_database().await?;
    let nonexistent_user = ObjectId::parse_str("999999999999999999999999")?;
    let scheduled_time = Utc.with_ymd_and_hms(2026, 3, 25, 12, 0, 0).unwrap();
    
    seed_notifications(
        &ctx,
        nonexistent_user,
        vec![scheduled_time],
        "2026-03-25",
        "America/New_York",
        None,
    ).await?;
    
    let db = ctx.database().clone();
    let mock = NeverCalledMockPushService;
    send_notifications(ctx, mock).await?;
    
    let notifications = get_notifications(&db, nonexistent_user).await?;
    
    let expected = "failed";
    let actual = notifications[0].get_str("status")?;
    assert_eq!(actual, expected);
    
    Ok(())
}

#[tokio::test]
async fn test_send_notifications_respects_run_limit() -> Result<()> {
    let (ctx, _studies, user_ids) = setup_clean_database().await?;
    let base_time = Utc.with_ymd_and_hms(2020, 1, 1, 0, 0, 0).unwrap();
    let scheduled_times: Vec<_> = (0..2100)
        .map(|offset| base_time + Duration::minutes(offset))
        .collect();

    seed_notifications(
        &ctx,
        user_ids.active,
        scheduled_times,
        "2020-01-01",
        "America/New_York",
        None,
    )
    .await?;

    let db = ctx.database().clone();
    let mock = MockPushService::builder()
        .with_errors(false)
        .with_receipt_count(1)
        .build();
    send_notifications(ctx, mock).await?;

    let notifications = get_notifications(&db, user_ids.active).await?;
    let sent_count = notifications
        .iter()
        .filter(|notification| notification.get_str("status").ok() == Some("sent"))
        .count();
    let pending_count = notifications
        .iter()
        .filter(|notification| notification.get_str("status").ok() == Some("pending"))
        .count();

    let expected_sent = 2000;
    let actual_sent = sent_count;
    assert_eq!(actual_sent, expected_sent);
    let expected_pending = 100;
    let actual_pending = pending_count;
    assert_eq!(actual_pending, expected_pending);

    Ok(())
}
