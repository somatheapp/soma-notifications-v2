# Notifications V2 - High-Level Design Document

**Author**: Reverse-engineered from codebase  
**Last Updated**: March 24, 2026  
**Target Audience**: Developers maintaining this system

---

## Table of Contents

1. [Introduction](#1-introduction)
2. [System Architecture](#2-system-architecture)
3. [Data Models](#3-data-models)
4. [Core Algorithms & Invariants](#4-core-algorithms--invariants)
5. [Timezone Handling](#5-timezone-handling)
6. [Configuration](#6-configuration)
7. [Database Design](#7-database-design)
8. [Error Handling & Edge Cases](#8-error-handling--edge-cases)
9. [Operational Considerations](#9-operational-considerations)

---

## 1. Introduction

### 1.1 Purpose

Notifications V2 is a timezone-aware push notification scheduling and delivery system designed to send randomly-timed push notifications to users throughout their day.

### 1.2 Architecture Approach

This system replaces a long-running Node.js process (v1) with a simpler, more maintainable cronjob-based architecture (v2). The new design consists of two independent binaries:

- **Scheduler**: Runs periodically (hourly) to schedule notifications for users
- **Runner**: Runs frequently (every 10 minutes) to deliver pending notifications

### 1.3 Key Challenge

The trickiest aspect of this system is **timezone handling**. Notifications must honor each user's current timezone at both scheduling time and delivery time, while users can change timezones between these events.

### 1.4 Document Scope

This document provides architectural context and implementation details for developers maintaining the system. It covers data models, algorithms, invariants, configuration, known issues, and operational considerations.

**Companion Document**: For technical implementation details, architectural patterns, code organization, and development guidance, see `TECH.md`.

---

## 2. System Architecture

### 2.1 Component Diagram

```
┌─────────────────────────────────────────────────────┐
│            Kubernetes CronJob (Hourly)              │
└────────────┬────────────────────────────────────────┘
             │
             v
┌────────────────────────┐
│   Scheduler Binary     │
│  - Find unscheduled    │ 
│  - Cancel outdated     │
│  - Generate times      │
│  - Insert notifications│
└────────┬───────────────┘
         │
         v
┌──────────────────────────────┐
│       MongoDB Database       │
│  ┌──────────────────────┐    │
│  │ users                │    │
│  ├──────────────────────┤    │
│  │ notifications        │    │
│  ├──────────────────────┤    │
│  │ studies              │    │
│  └──────────────────────┘    │
└──────────┬───────────────────┘
           │
           v
┌────────────────────────┐
│   Runner Binary        │
│  - Claim notification  │
│  - Validate timezone   │
│  - Send push           │
│  - Update status       │
└────────┬───────────────┘
         │
         v
┌────────────────────────┐
│   Expo Push Service    │
│  - Deliver to devices  │
│  - Return receipts     │
└────────────────────────┘

Kubernetes CronJob (Every 10 min)
```

### 2.2 Deployment Model

> **For detailed deployment configuration, Kubernetes manifests, and environment setup, see [DEPLOYMENT.md](DEPLOYMENT.md)**

**Summary**: The system runs as two Kubernetes CronJobs - Scheduler (hourly) and Runner (every 10 minutes) - with automatic restart on failure.

### 2.3 Technology Stack

| Component | Technology |
|-----------|-----------|
| Language | Rust |
| Async Runtime | Tokio |
| Database | MongoDB |
| Push Service | Expo Push Notification |
| Container | Docker |
| Orchestration | Kubernetes |

> **See TECH.md Section 1.3** for detailed rationale behind each technology choice and architectural trade-offs.
> 
> **For deployment configuration and Kubernetes setup, see [DEPLOYMENT.md](DEPLOYMENT.md)**

### 2.4 Why Two Binaries?

**Different Execution Frequencies**:
- Scheduler: Hourly (low frequency, can afford to be slower)
- Runner: Every 10 minutes (high frequency, must be fast)

**Different Computational Profiles**:
- Scheduler: Complex aggregation queries, randomization algorithms
- Runner: Simple atomic claims, straightforward delivery

**Independent Failure Domains**:
- Scheduler failure doesn't block notification delivery
- Runner failure doesn't prevent new scheduling

**Simplified Operational Reasoning**:
- Each component has single responsibility
- Easier to debug, monitor, and scale independently

---

## 3. Data Models

### 3.1 User Model

**Collection**: `users`

**Structure**:
```javascript
{
  _id: ObjectId,
  settings: {
    pushTokens: ["ExponentPushToken[...]", ...],
    timezone: "America/New_York",  // IANA timezone
    notifications: {
      random: {
        start: { hours: 8, minutes: 0 },
        period_hours: 8,
        active: true,
        snooze_limit: 6,
        snooze_duration: 10
      }
    }
  },
  studyEnrollments: [
    {
      study: ObjectId("..."),
      enrollDate: ISODate("2026-01-15T00:00:00Z"),
      unenrollDate: null,
      app_id: ObjectId("...")
    }
  ]
}
```

**Field Descriptions**:

| Field | Type | Purpose |
|-------|------|---------|
| `_id` | ObjectId | Unique user identifier |
| `settings.pushTokens` | String[] | Expo push notification tokens for user's devices |
| `settings.timezone` | String | User's current IANA timezone (e.g., "America/New_York") |
| `notifications.random.start` | Object | Notification window start time (local time) |
| `notifications.random.period_hours` | Number | Duration of notification window in hours |
| `notifications.random.active` | Boolean | Feature toggle (currently unused) |
| `notifications.random.snooze_limit` | Number | Maximum number of snoozes allowed |
| `notifications.random.snooze_duration` | Number | Minutes per snooze interval |
| `studyEnrollments` | Array | Studies user is enrolled in |
| `studyEnrollments[].enrollDate` | ISODate | When user enrolled in study |
| `studyEnrollments[].unenrollDate` | ISODate | When user left study (null if active) |

> **See TECH.md Section 2.4** for derived properties computed from this data model (start_time, end_time, window, step) and implementation details.

**Study Enrollment & 4-Month Aging**:
- Users are filtered to those enrolled within 120 days (4-month study duration)
- After 120 days, user is considered "aged out" and no longer scheduled
- This prevents sending notifications to users who've completed the study

---

### 3.2 Notification Model

**Collection**: `notifications`

**Structure**:
```javascript
{
  _id: ObjectId,
  user: ObjectId,
  scheduledTime: ISODate("2026-03-24T16:30:00Z"),  // UTC!
  localDate: "2026-03-24",                          // User's local date
  timezoneWhenScheduled: "America/New_York",
  status: "pending",
  receiptIds: ["receipt_id_1", "receipt_id_2"]
}
```

**Field Descriptions**:

| Field | Type | Purpose |
|-------|------|---------|
| `_id` | ObjectId | Unique notification identifier |
| `user` | ObjectId | Reference to user who will receive notification |
| `scheduledTime` | ISODate (UTC) | **When** to send in UTC (Runner queries this) |
| `localDate` | String | User's local date when scheduled (for Scheduler counting) |
| `timezoneWhenScheduled` | String | User's timezone at schedule time (for validation) |
| `status` | String | Lifecycle state (see below) |
| `receiptIds` | String[] | Expo receipt IDs for delivery verification |

**Why Three Time-Related Fields?**

1. **`scheduledTime` (UTC)**: Single source of truth for Runner
   - Enables efficient query: `WHERE scheduledTime <= NOW()`
   - No timezone conversion needed in query
   - Avoids DST ambiguity in comparisons

2. **`timezoneWhenScheduled`**: Detects timezone changes
   - User can change timezone between schedule and delivery
   - Allows validation: `notification.timezone == user.timezone`
   - Enables automatic cancellation if mismatch

3. **`localDate`**: Enables Scheduler counting logic
   - "How many notifications does this user have for today?"
   - "Today" is user-local concept, not UTC concept
   - Denormalized for query efficiency

---

### 3.3 NotificationStatus Lifecycle

**Enum Values**:

| Status | Set By | Meaning |
|--------|--------|---------|
| `Pending` | Scheduler | Scheduled, awaiting delivery time |
| `InFlight` | Runner | Claimed by Runner, currently processing |
| `Sent` | Runner | Successfully delivered to all push tokens |
| `PartialFailure` | Runner | Some tokens succeeded, some failed |
| `Failed` | Runner | All push tokens failed |
| `Canceled` | Scheduler or Runner | Invalidated due to timezone change |
| `Completed` | ??? | **Unused/legacy - see Known Issues** |

**State Diagram**:

```
          [Scheduler creates]
                 │
                 v
           ┌─────────┐
      ┌───►│ Pending │◄───────┐
      │    └────┬────┘        │ (edge case: no tokens, no errors)
      │         │             │
      │   [Runner claims]     │
      │         │             │
      │         v             │
      │   ┌──────────┐        │
      │   │ InFlight │────────┘
      │   └────┬─────┘
      │        │
      │        ├─── Timezone mismatch ───► [Canceled]
      │        │
      │        └─── [Send Push] ─────┬───► [Sent]
      │                              │
      │                              ├───► [PartialFailure]
      │                              │
      │                              └───► [Failed]
      │
      └─── [Scheduler detects timezone change] ───► [Canceled]
```

**Note on InFlight → Pending Edge**: When a user has no push tokens, the Runner sends nothing and receives no errors from Expo. The status remains "Pending" and will be retried on the next Runner execution. This edge case should be addressed by filtering users with empty push tokens in the Scheduler.

---

### 3.4 Study Model

**Collection**: `studies`

**Structure**:
```javascript
{
  _id: ObjectId,
  name: "soma_main_study"
}
```

**Purpose**: Simple lookup table to resolve study name → study ID for filtering enrolled users.

---

## 4. Core Algorithms & Invariants

### 4.1 The Buffer Window Algorithm

**Purpose**: Schedule N notifications randomly within a time window while maintaining minimum separation between notifications.

**The Buffer Invariant**:

```
For any two notifications A and B for the same user:
  |A.scheduled_time - B.scheduled_time| > window

Where:
  window = snooze_limit × snooze_duration (default: 60 minutes)
```

**Why This Matters**:

1. **Prevents notification spam**: Users shouldn't receive multiple notifications within a short period
2. **Respects validity window**: Each notification is "valid" for `window` duration (user has this long to respond)
3. **Prevents snooze collisions**: If user snoozes notification A, notification B won't appear before A's window expires
4. **Maintains user experience quality**: Reduces interruption fatigue

**Algorithm** (pseudocode):

```
function schedule_for_user(user, daily_notifications):
  1. Calculate tomorrow's date in UTC
  
  2. Convert user's local start/end times to UTC for that date:
     start_utc = to_utc(user.timezone, tomorrow, user.start_time())
     end_utc = to_utc(user.timezone, tomorrow, user.end_time())
  
  3. Generate all possible time slots:
     slots = [start_utc, start_utc + step, start_utc + 2*step, ..., end_utc)
     where step = user.step() (default: 10 minutes)
  
  4. For i = 1 to daily_notifications:
     a. Randomly select a slot from available slots
        selected = random_choice(slots)
     
     b. Remove selected slot from available slots
        slots.remove(selected)
     
     c. Remove all slots within 'window' duration of selected:
        slots.retain(|slot| slot <= selected OR slot > selected + window)
     
     d. Add selected time to results
        results.append(selected)
  
  5. Return list of UTC timestamps
```

**ASCII Visualization**:

```
User's notification window (8am - 4pm local time):

08:00              12:00              16:00
  |─────────────────|─────────────────|
  ^                 ^                 ^
Start            Selected          Selected
Time             Time #1           Time #2

After selecting notification at 12:00:
  
  Available slots ──┐      ┌── Available slots resume
                    │      │
  |─────────────────X══════X─────────|
  ^                 ^      ^         ^
08:00            12:00  13:00     16:00
              (selected) (buffer
                           ends)

Buffer window = 60 min (default)
Step = 10 min (default)
Possible slots: 8:00, 8:10, 8:20, ..., 15:50

After selecting 12:00, removed slots:
  12:00, 12:10, 12:20, 12:30, 12:40, 12:50
  
Remaining slots: 8:00-11:50, 13:00-15:50
```

**Example Scenario**:

```
User configuration:
  - Window: 8:00 AM - 4:00 PM (8 hours)
  - Step: 10 minutes → 48 possible slots
  - Buffer: 60 minutes
  - Requested: 3 notifications

Scheduling process:
  1. Random selection: 10:30 AM
     Remove: 10:30 AM ± 60 min window
     Remaining: 42 slots
  
  2. Random selection: 2:00 PM
     Remove: 2:00 PM ± 60 min window
     Remaining: 36 slots
  
  3. Random selection: 8:20 AM
     Remove: 8:20 AM ± 60 min window
     Remaining: 30 slots

Result: User receives notifications at 8:20 AM, 10:30 AM, 2:00 PM (local time)
         Stored as UTC equivalents in database
```

**Implementation**: `src/scheduler.rs::RandomWindowScheduler::buffered_datetime_selection()`

---

### 4.2 Timezone Consistency Invariant

**The Invariant**:

```
A notification is valid for delivery IF AND ONLY IF:
  notification.timezoneWhenScheduled == user.current_timezone
```

**Why This Exists**:

Users can change timezone between scheduling and delivery. Without this invariant:

```
Bad scenario without invariant:
  09:00 UTC (Scheduler runs, user in America/New_York):
    - User's local time: 4:00 AM EST
    - Schedule notification for 10:00 AM local = 15:00 UTC
  
  12:00 UTC (User travels to Europe/London, changes timezone):
    - User's local time: 12:00 PM GMT
  
  15:00 UTC (Runner attempts delivery):
    - User's local time: 3:00 PM GMT
    - User receives notification at 3:00 PM instead of intended 10:00 AM
    - WRONG! User experience is broken.
```

**With Invariant**:

```
Good scenario with invariant:
  09:00 UTC (Scheduler runs, user in America/New_York):
    - Schedule notification with timezoneWhenScheduled="America/New_York"
  
  12:00 UTC (User changes to Europe/London):
    - [Scheduler runs next hour]
  
  13:00 UTC (Scheduler runs again):
    - Detects mismatch: "Europe/London" != "America/New_York"
    - Cancels old notification
    - Creates new notification for 10:00 AM Europe/London time
  
  15:00 UTC (Runner attempts delivery of old notification):
    - Detects mismatch: timezoneWhenScheduled != user.timezone
    - Cancels notification, skips delivery
    - (Already rescheduled by Scheduler anyway)
```

**Enforcement Points**:

1. **Scheduler (hourly)**:
   - Queries for notifications where `timezoneWhenScheduled != user.timezone`
   - Marks them as `Canceled`
   - Creates replacement notifications with current timezone

2. **Runner (every 10 minutes)**:
   - Before sending, checks `notification.timezoneWhenScheduled == user.timezone`
   - If mismatch: Mark `Canceled`, skip delivery
   - If match: Proceed with sending

**Trade-off Decision**:

This design favors **correctness** (right local time) over **delivery guarantee** (might cancel notifications if user changes timezone frequently).

**Rationale**: Sending notifications at wrong local time is worse than not sending at all. User experience degrades significantly if notifications arrive at 3 AM local time when user changed timezone.

**Implementation**:
- Scheduler: `src/bin/scheduler.rs:25-29`
- Runner: `src/bin/runner.rs:23-27`

---

### 4.3 Atomic Notification Delivery

**The Guarantee**:

```
Each notification is sent AT MOST ONCE, even with multiple concurrent Runner instances.
```

**Why This Matters**:

Multiple Runner pods may run simultaneously (Kubernetes CronJob concurrency). Without atomicity, two Runners could claim the same notification, causing users to receive duplicate push notifications.

**Mechanism**: MongoDB's `findOneAndUpdate` operation provides atomic leasing. The query handles:

1. **Pending notifications** ready to send (scheduledTime <= NOW)
2. **In-flight notifications** with expired leases (crashed runners after 5-minute timeout)

> **See TECH.md Section 4.2** for the complete MongoDB query implementation and atomicity guarantees.

**Key Properties**:

1. **Atomicity**: MongoDB guarantees only ONE runner gets each notification
2. **Lease timeout**: 5 minutes - if Runner crashes, notification becomes reclaimable
3. **Self-healing**: No manual intervention needed for crashed runners
4. **Concurrent-safe**: Multiple Runner pods can coexist safely

**Crash Recovery**: If a Runner crashes while processing a notification, the 5-minute lease timeout allows another Runner to reclaim and process it, providing automatic recovery with up to a 15-minute delay (5-minute lease + 10-minute cron interval).

**Edge Case - Duplicate Send**:

A rare race condition exists where a Runner successfully sends to Expo but crashes before updating the database. After the lease expires, another Runner may claim and resend the notification. This window is approximately 1 second and is mitigated by:
- The 5-minute lease minimizing the window
- Push notifications being generally idempotent from the user's perspective
- Future improvement: Add "last_sent_at" timestamp to check before sending

**Implementation**: `src/db.rs::find_one_pending_notification()`

---

## 5. Timezone Handling

### 5.1 Why Timezone is the Trickiest Part

Notifications must honor each user's **current** timezone at both scheduling time and delivery time, while:
- Users can change timezone between these events
- DST transitions create times that don't exist or occur twice
- MongoDB queries need to be timezone-aware
- UTC storage is necessary for Runner efficiency

### 5.2 Design Decisions

The system makes three key design decisions to handle timezone complexity:

1. **Store `scheduledTime` in UTC** - Single source of truth for when to send, enables efficient Runner queries
2. **Store `timezoneWhenScheduled`** - Detects timezone changes between schedule and delivery, enables automatic invalidation
3. **Store `localDate` separately** - Enables Scheduler to count "today's notifications" per user (denormalized for query efficiency)

> **See TECH.md Section 6.1** for detailed rationale, trade-offs, and implementation patterns for each decision.

---

### 5.3 Timezone Change Handling Flow

```
Scheduler runs (hourly):
    │
    ├─ For each user in system:
    │   │
    │   ├─ Query MongoDB: Find notifications WHERE
    │   │                   user.timezone != notification.timezoneWhenScheduled
    │   │                   AND status == "pending"
    │   │
    │   ├─ Bulk update: Mark all as "Canceled"
    │   │
    │   ├─ Calculate deficit:
    │   │    needed = DAILY_NOTIFICATION_COUNT - current_valid_pending_count
    │   │
    │   └─ Generate 'needed' replacement notifications with current timezone
    
Runner runs (every 10 minutes):
    │
    ├─ Atomically claim pending notification
    │
    ├─ Load user from database
    │
    ├─ IF notification.timezoneWhenScheduled != user.timezone:
    │   ├─ Mark notification as "Canceled"
    │   └─ Skip delivery, continue to next notification
    │
    └─ ELSE:
        └─ Proceed with sending push notification
```

**Example Scenario**:

```
T=0 (09:00 UTC) - User in America/New_York (EST):
  - User's local time: 4:00 AM
  - Scheduler runs
  - Creates 3 notifications for 10:00 AM, 2:00 PM, 6:00 PM EST
  - Stored as 15:00, 19:00, 23:00 UTC with timezoneWhenScheduled="America/New_York"

T=1 (12:00 UTC) - User travels to Europe/London:
  - User changes timezone in app to "Europe/London"
  - User's local time: 12:00 PM GMT

T=2 (13:00 UTC) - Scheduler runs again:
  - Queries user's pending notifications
  - Finds: timezoneWhenScheduled="America/New_York" != user.timezone="Europe/London"
  - Marks all 3 notifications as "Canceled"
  - Creates 3 NEW notifications for 10:00 AM, 2:00 PM, 6:00 PM GMT
  - Stored as 10:00, 14:00, 18:00 UTC with timezoneWhenScheduled="Europe/London"

T=3 (15:00 UTC) - Runner attempts delivery of old notification:
  - Claims old notification (scheduledTime=15:00 UTC)
  - Loads user
  - Checks: timezoneWhenScheduled="America/New_York" != user.timezone="Europe/London"
  - Marks as "Canceled", skips delivery
  - Note: Already canceled by Scheduler, but Runner double-checks for safety

T=4 (14:00 UTC) - Runner delivers NEW notification:
  - Claims new notification (scheduledTime=14:00 UTC)
  - Loads user
  - Checks: timezoneWhenScheduled="Europe/London" == user.timezone="Europe/London" ✓
  - Sends push notification
  - User receives at 2:00 PM local time (correct!)
```

---

### 5.4 DST Edge Cases

**Spring Forward (Time Doesn't Exist)**:

When clocks spring forward (e.g., 1:59 AM → 3:00 AM), times like 2:30 AM don't exist. If the scheduling algorithm randomly selects such a time, the conversion function returns an error and the Scheduler fails to create that notification.

**Business Impact**: Users receive fewer notifications on DST transition days (typically once per year). This is an acceptable trade-off versus the complexity of automatically adjusting to the nearest valid time.

**Fall Back (Time Occurs Twice)**:

When clocks fall back (e.g., 2:00 AM → 1:00 AM), times like 1:30 AM occur twice. The system consistently picks the earlier occurrence using `.earliest()`.

**Why `.earliest()`**:
- **Predictable**: Always the same choice for ambiguous times
- **User-friendly**: Notification arrives earlier rather than later
- **Consistent**: Same logic applied everywhere

**Design Philosophy**:

> **Correctness over completeness**: Better to skip one notification than send at the wrong time.
> 
> **Predictable behavior**: Always pick the earliest time for ambiguity.

> **See TECH.md Section 5.2** for implementation details of DST handling and the `to_utc_moment()` utility function.

---

## 6. Configuration

---

### 6.1 Environment Variables

**Scheduler Configuration**:

| Variable | Required | Example | Description |
|----------|----------|---------|-------------|
| `MONGODB_URI` | Yes | `mongodb://localhost:27017` | MongoDB connection string |
| `MONGODB_DATABASE` | Yes | `soma_production` | Database name |
| `STUDY_NAME` | Yes | `soma_main_study` | Study identifier for filtering users |
| `DAILY_NOTIFICATION_COUNT` | Yes | `3` | Number of notifications per user per day |

**Runner Configuration**:

| Variable | Required | Example | Description |
|----------|----------|---------|-------------|
| `MONGODB_URI` | Yes | `mongodb://localhost:27017` | MongoDB connection string |
| `MONGODB_DATABASE` | Yes | `soma_production` | Database name |
| `EXPO_ACCESS_TOKEN` | Yes | `<token>` | Expo Push Service authentication token |
|  |  |  | ⚠️ **Currently hardcoded as "testing"** |

**Missing Variables**:
- Runner does not call `dotenvy::dotenv()` - only reads from system environment
- Expo access token is hardcoded - see Known Issues section

---

### 6.2 User-Level Configuration

Stored in `users` collection under `settings.notifications.random`:

**Configuration Fields**:

| Field | Type | Example | Description |
|-------|------|---------|-------------|
| `start` | Object | `{ hours: 8, minutes: 0 }` | Notification window start (local time) |
| `period_hours` | Number | `8` | Window duration in hours<br>⚠️ **BUG: Treated as minutes** |
| `active` | Boolean | `true` | Feature toggle (currently unused) |
| `snooze_limit` | Number | `6` | Maximum snoozes allowed |
| `snooze_duration` | Number | `10` | Minutes per snooze interval |

> **See TECH.md Section 2.3** for derived values (window, step, end time) computed from these configuration fields and their implementation in the User model.

> **Note**: There is a known bug where `period_hours` is treated as minutes instead of hours. See BUGS.md for details.

---

### 6.3 Kubernetes Configuration

> **For complete Kubernetes CronJob specifications, deployment manifests, and operational configuration, see [DEPLOYMENT.md](DEPLOYMENT.md)**

---

## 7. Database Design

### 7.1 Collections Schema

> **For complete database schema including all collections (users, notifications, studies), field definitions, and data types, see [TECH.md Section 3](TECH.md#3-data-models)**

---

## 8. Error Handling & Edge Cases

### 8.1 Timezone Changes

**Scenario**: User changes timezone between scheduling and delivery

```
Timeline:

T=0 (09:00 UTC) - Scheduler runs, user in America/New_York:
  ├─ User's local time: 4:00 AM EST
  ├─ Creates 3 notifications for 10:00 AM, 2:00 PM, 6:00 PM EST
  └─ Stored as 15:00, 19:00, 23:00 UTC
     with timezoneWhenScheduled="America/New_York"

T=1 (12:00 UTC) - User travels, changes to Europe/London:
  └─ User's local time: 12:00 PM GMT

T=2 (13:00 UTC) - Scheduler runs again (hourly):
  ├─ Detects: user.timezone != timezoneWhenScheduled
  ├─ Cancels all 3 old notifications (status="Canceled")
  ├─ Creates 3 NEW notifications for 10:00 AM, 2:00 PM, 6:00 PM GMT
  └─ Stored as 10:00, 14:00, 18:00 UTC
     with timezoneWhenScheduled="Europe/London"

T=3 (15:00 UTC) - Runner attempts delivery of old notification:
  ├─ Claims old notification (scheduledTime=15:00 UTC)
  ├─ Loads user
  ├─ Checks: timezoneWhenScheduled != user.timezone
  ├─ Marks as "Canceled"
  └─ Skips delivery (double-check safety net)

T=4 (14:00 UTC) - Runner delivers NEW notification:
  ├─ Claims new notification (scheduledTime=14:00 UTC)
  ├─ Checks: timezoneWhenScheduled == user.timezone ✓
  └─ Sends push notification at 2:00 PM GMT (correct!)
```

**Trade-off**: If user changes timezone multiple times per day, they may receive fewer notifications (some canceled before delivery).

**Design Decision**: This is acceptable. Correctness (right local time) is more important than delivery guarantee.

---

### 8.2 Duplicate Send Scenario

**Rare race condition** where a Runner successfully sends to Expo but crashes before updating the database:

```
T=0:     Runner A claims notification
T=1:     Runner A sends to Expo successfully
T=2:     Expo responds with receipts
T=3:     Runner A crashes BEFORE updating database
         └─ status still "in-flight", but notification already sent

T=5:01:  Lease expires
T=6:00:  Runner B claims same notification
T=6:01:  Runner B sends to Expo AGAIN

Result: User receives duplicate push notification
```

**Probability**: Very low (requires crash in ~1 second window after successful send)

**Mitigation**:
- 5-minute lease minimizes the window
- Push notifications are idempotent from user perspective (receiving twice is annoying but not harmful)
- Future improvement: Add `last_sent_at` timestamp to check before sending

---

## 9. Operational Considerations

### 9.1 Invalid Push Token Handling

**Design Constraint**: This service does NOT modify the user model. Only the notifications collection is modified by Scheduler and Runner.

**Approach for Invalid Tokens**:
- Runner sends to all tokens in `user.pushTokens` array
- Logs all `DeviceNotRegistered` errors with user ID and token
- Token cleanup is the responsibility of the client application or a separate admin service
- This service remains focused solely on notification scheduling and delivery

---

### 9.2 Documentation References

> **For deployment configuration, Kubernetes manifests, and environment setup, see [DEPLOYMENT.md](DEPLOYMENT.md)**

> **For known bugs and technical debt, see [BUGS.md](BUGS.md)**

> **For future enhancements and speculative improvements, see [FUTURE.md](FUTURE.md)**
