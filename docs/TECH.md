# Notifications V2 - Technical Architecture Guide

**Author**: Inferred from codebase analysis  
**Last Updated**: March 24, 2026  
**Target Audience**: Developers contributing to this system

---

## Table of Contents

1. [Introduction](#1-introduction)
2. [Core Architectural Patterns](#2-core-architectural-patterns)
3. [Testability Patterns](#3-testability-patterns)
4. [Database Integration Patterns](#4-database-integration-patterns)
5. [Timezone Handling](#5-timezone-handling)
6. [Quick Reference](#6-quick-reference)

---

## 1. Introduction

### 1.1 Purpose

This document describes the **technical architecture patterns** and **implementation details** used in Notifications V2. It serves as a guide for:

- Understanding _how_ the code is organized and _why_
- Maintaining consistency when adding new features
- Writing testable, maintainable Rust code
- Avoiding common implementation pitfalls

### 1.2 Relationship to DESIGN.md

**DESIGN.md** covers system behavior, business logic, algorithms, and operations:
- What does the system do?
- What are the invariants and edge cases?
- How do components interact?
- What configuration is needed?

**TECH.md** (this document) covers code architecture and implementation:
- How is the code organized?
- What patterns are used and why?
- How do I write testable code?
- What are technical trade-offs?

**Read both documents together** for complete understanding.

### 1.3 Technology Stack

| Component | Technology | Rationale |
|-----------|-----------|-----------|
| **Language** | Rust | Type safety, performance, strong async ecosystem |
| **Async Runtime** | Tokio | Industry-standard async executor for Rust |
| **Database** | MongoDB | Flexible schema, powerful aggregation pipeline, atomic operations, server-side timezone conversion |
| **Push Service** | Expo | Unified API for iOS + Android, batch sending support |
| **Container** | Docker | Standard containerization for reproducible deployments |
| **Orchestration** | Kubernetes | CronJob primitive, self-healing restarts, horizontal scaling |

**Key Decision**: Two separate binaries (Scheduler + Runner) instead of single long-running process:
- Independent failure domains: Scheduler crash doesn't block delivery
- Different execution profiles: Hourly vs every 10 minutes
- Simpler reasoning: Single responsibility per binary
- Easier scaling: Can scale Scheduler and Runner independently

> For Kubernetes deployment configuration, CronJob manifests, and operational setup, see **DEPLOYMENT.md**

---

## 2. Core Architectural Patterns

### 2.1 Repository Pattern (Data Mapper)

**Purpose**: Abstract database operations behind trait interfaces, enabling testability and flexibility.

**Implementation**: Traits define data access contracts:

```rust
#[allow(async_fn_in_trait)]
pub trait UserStore {
    async fn find_many_unscheduled_users(&self, study_name: &str, expected_count: i64) 
        -> Result<Vec<User>>;
    async fn find_user(&self, oid: &ObjectId) -> Result<Option<User>>;
}

#[allow(async_fn_in_trait)]
pub trait NotificationStore {
    async fn find_one_pending_notification(&self) -> Result<Option<Notification>>;
    async fn update_many_notifications(&self, notifications: Vec<Notification>) -> Result<()>;
}
```

Concrete implementations handle MongoDB queries. See `src/db.rs` for details.

**Benefits**:
- **Testability**: Swap `DatabaseContext` with mock implementations in tests
- **Separation of concerns**: Business logic never touches MongoDB directly
- **Flexibility**: Add caching, retry logic, or different databases without changing callers
- **Clear API surface**: Trait declares exactly what operations exist

**Why traits instead of repository structs?** Traits are more idiomatic in Rust and enable zero-cost abstractions through monomorphization (compile-time polymorphism).

**Location**: `src/db.rs`

---

### 2.2 Dependency Injection via Trait Bounds

**Purpose**: Use generic parameters with trait bounds instead of concrete types, enabling testability and flexibility.

**Pattern**: Business logic is generic over any type satisfying trait bounds

```rust
pub async fn run_scheduler<S, T>(
    ctx: &S,
    scheduler: &mut T,
    study_name: &str,
    notification_count: i64,
) -> Result<()>
where
    S: UserStore + NotificationStore,
    T: NotificationScheduler,
{
    // Implementation uses only trait methods
}
```

**Benefits**:
- **Compile-time polymorphism**: Zero runtime overhead (monomorphization)
- **Clear contracts**: Trait bounds document requirements
- **Testing**: Pass mocks without changing function signatures
- **Flexibility**: Swap implementations at call site

**Location**: `src/bin/scheduler.rs::run_scheduler()`, `src/bin/runner.rs::send_notifications()`

---

### 2.3 Domain Models with Behavior

**Purpose**: Domain models encapsulate business logic and derived calculations, not just data.

**Pattern**: Models provide methods for derived properties and business rules rather than exposing raw fields.

**Why this matters**:
- **Single source of truth**: Calculation logic lives with the data
- **DRY**: No repeated calculation code across codebase
- **Type safety**: Returns strongly-typed `Duration`, `NaiveTime` instead of raw integers
- **Testability**: Can unit test calculations independently
- **Encapsulation**: Internal fields remain private

**Location**: `src/models/user.rs`, `src/models/notification.rs`

---

## 3. Testability Patterns

### 3.1 Trait-Based Abstraction for Mocking

All external dependencies (database, time, randomness, push service) are hidden behind traits, enabling test doubles without mocking frameworks.

**Example: Clock Abstraction**

```rust
pub trait Clock {
    fn now(&self) -> DateTime<Utc>;
}

// Production: real system time
impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> { Utc::now() }
}

// Tests: fixed or controllable time
impl Clock for MockClock {
    fn now(&self) -> DateTime<Utc> { self.fixed_time }
}
```

**Abstractions in the codebase**:
- **`Clock`**: Time operations (`src/scheduler/clock.rs`)
- **`DateSelector`**: Random selection (`src/scheduler/selector.rs`)
- **`NotificationScheduler`**: Scheduling algorithms (`src/scheduler.rs`)
- **`UserStore`, `NotificationStore`**: Database operations (`src/db.rs`)
- **`PushService`**: Push notifications (`src/push_service.rs`)

**Benefit**: No external dependencies in tests (no MongoDB, no network calls). Tests run fast and deterministically.

---

## 4. Database Integration Patterns

### 4.1 When to Use Aggregation Pipelines

**Use aggregation pipelines when:**
- Complex joins across collections (e.g., users with their notifications)
- Server-side date/time calculations are required (critical for timezone correctness)
- Filtering large datasets before returning to application
- Need to leverage MongoDB's timezone-aware `$dateToString` operator

**Use simple queries (`find_one`, `find`, `update_one`) when:**
- Single document lookup by ID
- Simple CRUD operations without joins
- Logic requires branching or iteration (better in Rust)
- No need for server-side computation

**Example use case**: The Scheduler uses an aggregation pipeline to:
1. Find users enrolled in a study
2. Compute each user's current local date using server-side timezone conversion
3. Join with notifications collection to count existing notifications for that local date
4. Filter to users with notification deficit

**Why aggregation here?**
- **Performance**: Single database query instead of N+1 queries (fetch users → fetch notifications per user)
- **Server-side timezone conversion**: MongoDB's `$dateToString` with `timezone` parameter handles IANA timezones correctly
- **Correctness**: Timezone calculations must match MongoDB's behavior (critical for "local date" concept)

**Trade-offs**:
- Debugging complexity: Pipeline errors are harder to debug than Rust code
- Portability: Tightly coupled to MongoDB features
- Testing: Requires real MongoDB for integration tests

**Location**: `src/db.rs::UserStore::find_many_unscheduled_users()` (see code comments for pipeline details)

---

### 4.2 Atomic Operations

**Purpose**: Prevent race conditions when multiple Runner pods execute concurrently.

**Solution**: MongoDB's `findOneAndUpdate` operation is atomic. The Runner uses this to claim notifications:
- Query finds pending notifications ready to send (or in-flight with expired lease)
- Update sets status to `in-flight` and records lease time
- Operation is atomic: only ONE runner gets each notification

**Key properties**:
1. **Atomicity**: MongoDB guarantees only ONE runner gets each notification
2. **Lease timeout**: 5 minutes. If Runner crashes, notification becomes reclaimable
3. **Self-healing**: No manual intervention for crashed runners
4. **Concurrent-safe**: Multiple Runner pods coexist safely

**Location**: `src/db.rs::find_one_pending_notification()`

**See also**: DESIGN.md Section 4.3 for detailed atomic delivery scenarios and flow diagrams.

---

## 5. Timezone Handling

### 5.1 Why Timezones Are Hard

**The challenge**: Users think in local time, databases work in UTC, and daylight saving time creates edge cases.

**Our approach**:
- **Store in UTC**: `scheduledTime` field in UTC for efficient queries (`WHERE scheduledTime <= NOW()`)
- **Schedule in local time**: User specifies "8 AM - 4 PM" in their timezone
- **Convert carefully**: Must handle DST transitions correctly

**Three time fields in Notification model** (see DESIGN.md Section 3.2 for details):
1. `scheduledTime` (UTC) - When to send, enables efficient queries
2. `timezoneWhenScheduled` (string) - Detect timezone changes between schedule and delivery
3. `localDate` (string) - User's local date, enables "notifications per day" queries

---

### 5.2 DST Edge Cases

**The problem**: DST transitions create times that don't exist (spring forward) or occur twice (fall back).

**Implementation** (in `src/scheduler/utils.rs::to_utc_moment`):

```rust
pub fn to_utc_moment(
    timezone_str: &str,
    date: &NaiveDate,
    time: NaiveTime,
) -> Result<DateTime<Utc>> {
    let tz: Tz = timezone_str.parse()?;
    let naive_datetime = date.and_time(time);
    
    let utc_datetime = tz
        .from_local_datetime(&naive_datetime)
        .earliest()  // Handles fall-back ambiguity
        .ok_or_else(|| anyhow::anyhow!("Time doesn't exist due to DST gap"))?  // Handles spring-forward
        .with_timezone(&Utc);
    
    Ok(utc_datetime)
}
```

**DST handling**:

1. **Spring forward (time doesn't exist)**:
   - Example: March 8, 2026, 2:30 AM doesn't exist (clocks jump 2:00 → 3:00)
   - `.ok_or_else(...)` returns error
   - Scheduler fails to schedule this slot
   - User gets fewer notifications that day (acceptable trade-off)

2. **Fall back (time occurs twice)**:
   - Example: November 1, 2026, 1:30 AM occurs twice (clocks fall back 2:00 → 1:00)
   - `.earliest()` picks first occurrence (1:30 AM EDT, not EST)
   - Consistent, predictable behavior

**Why `.earliest()`?**
- **Predictable**: Always same choice for ambiguous times
- **User-friendly**: Notification arrives earlier rather than later
- **Consistent**: Same logic applied to all ambiguous times

**Philosophy**: Correctness over completeness. Better to skip one notification than send at wrong time.

**See also**: DESIGN.md Section 5.4 for detailed DST scenarios and business impact.

---

### 5.3 Key Utility Functions

**`to_utc_moment(timezone, date, time)`**: Convert user's local time to UTC, handling DST
- Used by Scheduler to convert scheduled times
- Returns error for non-existent times (spring forward)
- Uses `.earliest()` for ambiguous times (fall back)

**`target_calendar_date(timezone, now, offset)`**: Calculate target date in user's local timezone
- Scheduler schedules for "tomorrow" (offset=1) in user's local time
- Ensures consistent notification count regardless of when Scheduler runs

**Location**: `src/scheduler/utils.rs`

---

## 6. Quick Reference

### Adding a Domain Model

1. Create `src/models/new_model.rs`
2. Define struct with `#[derive(Serialize, Deserialize, Debug)]`
3. Add `#[serde(rename_all = "camelCase")]` for MongoDB compatibility
4. Implement domain logic as methods on struct
5. Export from `src/models.rs`

### Adding a Database Query

1. Add method to appropriate trait in `src/db.rs` (or create new trait)
2. Implement method in `impl Trait for DatabaseContext`
3. Use aggregation pipeline for complex queries, simple queries for CRUD
4. Add integration test in `tests/db_integration.rs`

### Adding a Binary

1. Create `src/bin/new_binary.rs`
2. Add `[[bin]]` section to `Cargo.toml`
3. Implement `#[tokio::main] async fn main() -> Result<()>`
4. Load configuration from environment variables with `dotenvy::dotenv()`
5. Wire up dependencies (`DatabaseContext`, services)
6. Delegate to library function with generic trait bounds

### Debugging MongoDB Queries

1. Enable query logging: `db.setProfilingLevel(2)`
2. Check slow queries: `db.system.profile.find({ millis: { $gt: 100 } })`
3. Explain query plan: `db.collection.find(...).explain("executionStats")`
4. Verify indexes: `db.collection.getIndexes()`
5. Check field names: Compare query strings with model `#[serde(rename)]` attributes
