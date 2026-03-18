# Known Issues and Bugs

**Last Updated**: March 25, 2026

This document tracks known bugs, potential issues, and technical debt in the Notifications V2 system, organized by priority.

---

## Table of Contents

1. [High Priority (P1) - Should Fix Soon](#high-priority-p1---should-fix-soon)
2. [Medium Priority (P2) - Nice to Have](#medium-priority-p2---nice-to-have)
3. [Low Priority (P3) - Future Enhancements](#low-priority-p3---future-enhancements)

---

## High Priority (P1) - Should Fix Soon

**Total Estimated Effort**: 6 hours

### Issue #5: No Logging Infrastructure

**Status**: Missing Feature  
**Severity**: High  
**Location**: Multiple TODOs in codebase

**Description**:

No structured logging framework is implemented. The codebase has several TODOs indicating where logging should be added:

```rust
// src/bin/runner.rs:19
// todo!("add logging here for notifications with no user");

// src/bin/runner.rs:40
// TODO(@broarr): The weird case -- successfully sent nothing? Log it

// src/push_service.rs:36
// TODO(@broarr): Should this be a utility function?
```

**Impact**:
- No observability in production
- Difficult debugging
- Cannot track:
  - How many notifications scheduled/sent
  - Timezone cancellations
  - Partial failures
  - Error rates

**Recommendation**:
1. Add `tracing` crate (structured logging for Rust)
2. Add `tracing-subscriber` for output formatting
3. Emit logs at key points:
   - Scheduler: Users processed, notifications created, errors
   - Runner: Notifications sent/failed, timezone mismatches, lease recoveries

**Estimated Impact**: 4-6 hours to add comprehensive logging

---

## Medium Priority (P2) - Nice to Have

**Total Estimated Effort**: 11 hours

### Issue #7: Incomplete Test Infrastructure

**Status**: Technical Debt  
**Severity**: Medium  
**Location**: `tests/common/mod.rs`

**Problems**:
1. Macros `user!`, `study!`, `notification!` are referenced but not fully implemented
2. Test code accesses `DatabaseContext` private fields (line 26)
3. Seed functions won't compile

**Impact**:
- Integration tests cannot run
- No CI/CD pipeline
- Difficult to validate changes

**Fix Required**:
1. Make `DatabaseContext` fields public or add getters
2. Complete macro implementations with valid test data
3. Fix compilation errors in seed functions

**Estimated Impact**: 2-3 hours to fix all test infrastructure

---

### Issue #8: No Retry Logic

**Status**: Missing Feature  
**Severity**: Medium  
**Location**: `src/bin/runner.rs`

**Description**:
- Failed notifications are marked `Failed` permanently
- No distinction between transient (network timeout) and permanent (invalid token) failures
- No retry mechanism

**Impact**:
- Transient failures result in missed notifications
- User experience degradation

**Recommendation**:
1. Add `retry_count` field to Notification model
2. Change Runner logic:
   ```
   If failure is transient:
     - Increment retry_count
     - If retry_count < 3:
       - Set status back to "Pending"
       - Set scheduledTime to NOW + backoff
     - Else:
       - Set status to "Failed"
   ```

**Open Questions**:
1. Should transient failures be retried?
2. How many retries? With what backoff?
3. Should there be a separate `Retrying` status?

**Estimated Impact**: 6-8 hours (model change, migration, logic update)

---

## Low Priority (P3) - Future Enhancements

**Total Estimated Effort**: 20 hours

### Issue #9: Ambiguous NotificationStatus Values

**Status**: Documentation/Clarity Issue  
**Severity**: Low  
**Location**: `src/models/notification.rs:10-18`

**Description**:
```rust
pub enum NotificationStatus {
    Pending,
    InFlight,
    Completed,      // ← Defined but never set in code
    Canceled,
    Sent,           // ← Actually used for successful delivery
    PartialFailure,
    Failed,
}
```

**Questions**:
1. Is `Completed` legacy from v1?
2. Should `Sent` be renamed to `Completed`?
3. Should `Completed` be removed?

**Impact**:
- Confusing for developers
- Potential analytics issues (querying wrong status)
- Database may have old `Completed` records from v1

**Recommendation**:
1. Check database for any `Completed` status records
2. If found: Determine if they're v1 legacy, migrate if needed
3. If not found: Remove `Completed` from enum

**Estimated Impact**: 2 hours (investigation + fix)

---

### Issue #10: Hardcoded Notification Message Template

**Status**: Feature Enhancement  
**Severity**: Low  
**Location**: `src/push_service.rs:42-43`

**Description**:
```rust
let title = "SOMA";
let body = format!(
    "It's time for your random check-in! You have until {} to complete your random check-in",
    end_time_formatted
);
```

Messages are hardcoded in source code.

**Impact**:
- Cannot customize messages per study
- Cannot A/B test messaging
- Requires code change + redeploy to update copy

**Recommendation**:
1. Short-term: Move to configuration file (YAML)
2. Long-term: Store templates in database per study
3. Support template variables: `{end_time}`, `{user_name}`, etc.

**Estimated Impact**: 4-6 hours for config-based approach

---

### Issue #11: No Receipt Verification

**Status**: Feature Enhancement  
**Severity**: Low  
**Location**: `src/bin/runner.rs:46`

**Description**:
- Runner collects `receiptIds` from Expo but never verifies them
- Expo's API is two-step:
  1. Send notification → Get ticket with receipt ID
  2. Verify receipt → Get actual delivery status

**Impact**:
- Cannot confirm actual delivery to device
- `Sent` status means "accepted by Expo" not "delivered to device"
- No detection of:
  - Device offline
  - Notification settings disabled
  - Delivery failures

**Recommendation**:
1. Add third cronjob: Receipt Verifier
2. Runs hourly, queries notifications with status="Sent"
3. Calls Expo receipt verification API
4. Updates status to `Delivered` or `DeliveryFailed`

**Estimated Impact**: 8-12 hours (new binary, new cronjob)

---

### Issue #12: No Production-Ready Testing Strategy

**Status**: Missing Infrastructure  
**Severity**: Low  
**Location**: Test infrastructure

**Description**:

Currently no clear strategy for end-to-end testing without spamming real users.

**Options to Consider**:
1. Create a test study with fake users and valid push tokens
2. Set up staging environment with real Expo tokens for testing
3. Mock Expo service for automated tests (most isolated)
4. Combination approach: mocked for unit tests, real for integration tests

**Impact**:
- Difficult to verify full flow works correctly
- Risk of introducing regressions
- Manual testing is time-consuming and error-prone

**Recommendation**:
1. Set up test study in database with "test_" prefix
2. Create mock Expo service for unit/integration tests
3. Use real Expo push in staging environment only
4. Document testing procedures in TECH.md

**Estimated Effort**: 8 hours

---

## Summary

**Should Fix Soon** (P1): 1 issue, 6 hours total
- Issue #5: Add logging

**Nice to Have** (P2): 2 issues, 11 hours total
- Issue #7: Complete test infrastructure
- Issue #8: Retry logic

**Future Enhancements** (P3): 4 issues, 20 hours total
- Issue #9: Clean up status enum
- Issue #10: Template messages
- Issue #11: Receipt verification
- Issue #12: Production testing strategy

**Grand Total Estimated Effort**: 37 hours (0 P0 bugs remaining)

---

## Reporting New Issues

When adding new issues to this document:

1. **Use a clear title** describing the problem
2. **Include location** (file path and line number)
3. **Assign priority** (P0-P3)
4. **Describe the impact** on system behavior
5. **Provide code examples** showing the bug and correct implementation
6. **Suggest prevention strategies** or fixes
7. **Estimate effort** required to fix
8. **When resolved**, remove the issue from this document (tests serve as the tracker)
