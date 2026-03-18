# Future Enhancements and Considerations

**Last Updated**: March 24, 2026

This document tracks future improvements, optimizations, and open questions that are not immediate priorities but may be valuable to consider.

---

## Table of Contents

1. [Edge Case Handling](#1-edge-case-handling)
2. [Database Considerations](#2-database-considerations)
3. [Infrastructure & Operations](#3-infrastructure--operations)
4. [Open Questions for Discussion](#4-open-questions-for-discussion)
5. [Questions to Address Post-Launch](#5-questions-to-address-post-launch)

---

## 1. Edge Case Handling

### 1.1 Insufficient Scheduling Space

**Scenario**: Buffer invariant prevents scheduling the requested number of notifications

```
User configuration:
  - Window: 8:00 AM - 10:00 AM (2 hours = 120 minutes)
  - Step: 10 minutes → 12 possible slots
  - Buffer: 60 minutes
  - Requested: 3 notifications

Scheduling attempt:
  1. Select random slot: 8:30 AM
     Remove: 8:30 AM and all within ±60 min
     Remaining slots: [9:30, 9:40, 9:50]  (only 3 slots)
  
  2. Select random slot: 9:40 AM
     Remove: 9:40 AM and all within ±60 min
     Remaining slots: []  (0 slots)
  
  3. Cannot schedule 3rd notification!
     Return error: "unable to fully schedule"

Current behavior:
  - Scheduler returns error
  - User gets 0 notifications (no partial insert)
```

**Possible Improvements**:

1. **Partial scheduling**: Insert the 2 that succeeded
2. **Dynamic buffer**: Reduce buffer size if insufficient space
3. **Validation**: Check if configuration is feasible before scheduling
4. **Warning**: Log but don't fail, deliver what we can

**Recommendation**: Implement option #1 (partial scheduling) - some notifications better than none.

---

### 1.2 No Push Tokens Handling

**Scenario**: User has no push tokens in database

```
User document:
{
  settings: {
    pushTokens: []  // Empty array
  }
}

Runner processing:
  ├─ Builds ExpoPushMessage with tokens: []
  ├─ Expo API call succeeds (nothing to send)
  └─ Returns: [] (empty array of tickets)

Status determination:
  ├─ has_errors = false (no errors)
  ├─ receipt_ids = [] (no receipts)
  └─ (false, false) → status = "Pending"

Result: Notification stays in "Pending" state forever
```

**Issue**: Notification will be retried indefinitely, wasting resources.

**Better Behavior Options**:

1. **Mark as Failed**: Treat no tokens as delivery failure
2. **Mark as Canceled**: User can't receive notifications
3. **Skip user in Scheduler**: Don't schedule if no tokens

**Recommendation**: This edge case should be addressed by filtering users with empty push tokens in the Scheduler. Add filter in Scheduler aggregation: `pushTokens: { $ne: [] }` or `pushTokens: { $exists: true, $not: { $size: 0 } }`.

**Important Note**: Users with missing push tokens is unusual and potentially indicates a data integrity issue. Rather than silently filtering them out, consider:
- Adding logging/metrics to track how many users have no push tokens
- Alerting when this occurs (possible client-side bug)
- Investigating why tokens are missing (app never connected, token revoked, etc.)
- Don't obscure the issue with a silent query filter - make it observable

---

### 1.3 Partial Delivery Failures

**Scenario**: User has multiple push tokens, some are invalid

```
User push tokens: ["token_A", "token_B", "token_C"]

Expo API response:
  - token_A: { "status": "ok", "id": "receipt_abc123" }
  - token_B: { "status": "error", "message": "DeviceNotRegistered" }
  - token_C: { "status": "ok", "id": "receipt_def456" }

Runner processing:
  ├─ Collect receipt IDs: ["receipt_abc123", "receipt_def456"]
  ├─ has_errors = true (token_B failed)
  ├─ has_receipts = true (tokens A and C succeeded)
  └─ Status: PartialFailure

Result: User likely receives notification (2 of 3 devices got it)
```

**Open Questions**:

1. Should invalid tokens be removed from `user.pushTokens`?
   - Pro: Prevents repeated failures
   - Con: What if token temporarily invalid? (network issue, app reinstalled)

2. Should `PartialFailure` be retried?
   - Pro: Might succeed on retry
   - Con: User already received on some devices (duplicate)

3. Should receipt verification job check delivery status?
   - Expo provides receipt API to verify delivery
   - Could mark final delivery status: `Delivered` vs `Failed`

**Recommendation**: Add separate cleanup job to remove persistently invalid tokens (after N failures).

---

### 1.4 DST Edge Case Handling

**Current Behavior**: When random selection picks a nonexistent time during DST spring forward (e.g., 2:30 AM during 2:00→3:00 transition), the conversion function returns an error and scheduling fails for that user.

**Alternative Considered**: Automatically adjust to the nearest valid time (e.g., 3:00 AM)

**Trade-offs**:
- Adds complexity to timezone conversion logic
- Rare occurrence (once per year per timezone)
- Only affects notifications in the 2:00-3:00 AM window (uncommon user config)

**Future Consideration**: Could add special handling if users report issues, but current behavior (skip one notification) is acceptable for this rare edge case.

---

## 2. Database Considerations

### 2.1 Data Retention Policy

**Considerations** (not currently implemented):

1. **Completed Notifications**: How long to keep `Sent`/`Failed` notifications?
   - Option A: Delete after 30 days
   - Option B: Archive to separate collection
   - Option C: Keep forever (for analytics)

2. **Canceled Notifications**: Likely safe to delete immediately or after 7 days

3. **Partitioning Strategy**: If keeping long-term data, consider:
   - Time-based partitioning (by `localDate`)
   - Status-based (active vs historical collections)

4. **Receipt Verification**: If implementing receipt verification job:
   - Keep `receiptIds` for 7 days minimum (Expo's verification window)

**Recommendation**: Start with Option C (keep forever), add retention policy after monitoring storage growth.

---

### 2.2 Database Indexes

The system currently does not define explicit indexes. As the database grows, consider adding:

**Potential Indexes**:

1. **Runner queries**:
   - `notifications`: `{ status: 1, scheduledTime: 1 }` - Finding pending notifications
   - `notifications`: `{ status: 1, lease_time: 1 }` - Finding expired leases

2. **Scheduler queries**:
   - `notifications`: `{ user: 1, localDate: 1, status: 1 }` - Counting notifications per user/date
   - `users`: `{ studyEnrollments.study: 1, studyEnrollments.enrollDate: 1 }` - Finding enrolled users

3. **Study lookups**:
   - `studies`: `{ name: 1 }` - Finding studies by name

**When to add**: Monitor query performance. The database is currently small enough that indexes may not be necessary.

---

### 2.3 Aggregation Pipeline Optimization

The Scheduler uses a complex aggregation pipeline. As scale increases, consider:

1. Add index on `studyEnrollments.enrollDate` for enrollment date filtering
2. Consider materialized view if aggregation becomes slow
3. Cache study_id lookup if running frequently

**Performance Characteristics**:
- **Single query**: Avoids N+1 problem (one query per user)
- **Server-side computation**: Timezone conversion happens in MongoDB
- **Efficient filtering**: Uses indexes at each stage
- **Scalable**: Works efficiently for thousands of users

For the complete aggregation pipeline code with detailed stage-by-stage explanations, see TECH.md Section 4.1.

---

## 3. Infrastructure & Operations

### 3.1 Error Handling & Retries

**Database Connection Failure**:
```
Current behavior: Job fails, Kubernetes restarts it (restartPolicy: OnFailure)

Consider: Add retries with exponential backoff before failing?
```

---

### 3.2 Monitoring Recommendations

**Scheduler Metrics**:
- **Success metric**: Number of users processed per run
- **Error metric**: Count of "unable to fully schedule" errors
- **Timezone metric**: Count of canceled notifications due to timezone changes
- **Duration metric**: How long each run takes (watch for performance degradation)

**Runner Metrics**:
- **Success metric**: Count of notifications sent (status="Sent")
- **Failure metric**: Count by status (Failed, PartialFailure, Canceled)
- **Lease recovery metric**: Count of reclaimed notifications (indicates crashes)
- **Timezone cancellation metric**: Count of timezone mismatches
- **Duration metric**: Processing time per notification
- **Alert**: If lease recoveries > 0 (investigate pod stability)

---

## 4. Open Questions for Discussion

### 4.1 Product/Business Questions

1. **Notification count flexibility**: Should `DAILY_NOTIFICATION_COUNT` be:
   - Global per study (current approach)
   - Configurable per user
   - Dynamic based on user engagement

2. **Timezone change frequency**: How often do users actually change timezone?
   - If rare: Current approach (cancel and reschedule) is fine
   - If common: Consider more sophisticated handling (timezone history, gradual migration)

3. **Study duration**: 120-day filter is hardcoded in aggregation
   - Should this be configurable per study?
   - Should there be a grace period after 120 days?

4. **User engagement**: Should notification scheduling adapt based on user response rate?
   - More notifications for engaged users?
   - Fewer for users who consistently ignore?

---

### 4.2 Technical Decisions

5. **Status enum cleanup**: What is the purpose of `Completed` status?
   - Is it legacy from v1?
   - Should `Sent` be renamed to `Completed`?
   - Can `Completed` be removed?

6. **Receipt verification**: Should there be a third job to verify Expo receipts?
   - Expo provides receipt API to check actual delivery status
   - Would provide `Delivered` vs `DeliveryFailed` final status
   - Is this level of certainty needed?

7. **Scheduler frequency**: README says "hourly" but what's the actual requirement?
   - Could it run less frequently (every 2-4 hours)?
   - Would reduce load and cost
   - Trade-off: Slower timezone change detection

8. **Notification content**: Message template approach:
   - Keep hardcoded (current, simplest)
   - Store in config file (easy to update without redeploy)
   - Store in database per study (most flexible, most complex)
   - External template service (future-proof, most complex)

9. **Lease timeout**: 5 minutes is hardcoded
   - Should this be configurable?
   - What's the right balance between recovery speed and duplicate prevention?

10. **Database partitioning**: As notification volume grows:
    - Should old notifications be archived?
    - What's the retention policy?
    - Time-based partitioning by `localDate`?

---

### 4.3 Testing & Validation

11. **End-to-end testing**: How to test full flow without spamming real users?
    - Test study with fake users?
    - Staging environment with real Expo tokens?
    - Mock Expo service for tests?

12. **Timezone testing**: How to validate all timezone edge cases?
    - 48+ timezones × DST transitions = hundreds of cases
    - Automated test suite?
    - Property-based testing?

13. **Load testing**: What's the target user base?
    - 1K users? (current assumption)
    - 10K users?
    - 100K users?
    - Should we load test before production launch?

14. **Monitoring validation**: How to verify metrics are correct?
    - Synthetic transactions?
    - Canary deployments?
    - Shadow mode (run alongside v1)?

---

### 4.4 Operational

15. **Rollback strategy**: If v2 has issues in production:
    - Can we quickly rollback to v1?
    - How long do we run both versions in parallel?

16. **Migration from v1**: Existing scheduled notifications in v1:
    - Migrate to v2 format?
    - Let them complete in v1 and start fresh with v2?
    - Dual-write during transition?

17. **Disaster recovery**: If MongoDB goes down:
    - How long can we tolerate downtime?
    - Do we need read replicas?
    - Backup/restore RTO/RPO requirements?

18. **Rate limiting**: Expo API has rate limits:
    - What are the actual limits?
    - Do we need client-side rate limiting?
    - How to handle rate limit errors?

19. **Notification count flexibility**: Should `DAILY_NOTIFICATION_COUNT` be configurable?
    - Global per study (current approach)
    - Configurable per user (allows personalization)
    - Dynamic based on user engagement (adaptive)
    - Decision: Start with global, make per-user if needed

20. **Timezone change frequency monitoring**: Collect metrics on timezone changes
    - Track how often users change timezone
    - If rare (<1% per day): Current approach (cancel and reschedule) is fine
    - If common (>5% per day): Consider more sophisticated handling
    - Data collection: Add `timezone_changed_at` timestamp tracking

21. **Study duration configuration**: 120-day filter is hardcoded in aggregation
    - Should this be configurable per study?
    - Should there be a grace period after 120 days?
    - Consider adding `study.duration_days` and `study.grace_period_days` fields

22. **User engagement adaptation**: Adaptive notification scheduling
    - Track user response rate (opens, dismissals, snoozes)
    - Adjust frequency for engaged vs. disengaged users
    - More notifications for engaged users, fewer for those who ignore
    - Requires significant product/research discussion

23. **DST edge case handling**: Current implementation skips nonexistent times
    - Is this acceptable (1 missing notification per year)?
    - Alternative: Adjust to nearest valid time (add complexity)
    - Decision: Current approach is fine unless user feedback indicates otherwise
    - Trade-off: Simplicity vs. perfection

24. **Lease timeout configuration**: 5 minutes is hardcoded
    - Should this be configurable via environment variable?
    - Balance between recovery speed and duplicate prevention
    - Current value seems reasonable for expected workload
    - Make configurable if deployment shows need

25. **Timezone testing strategy**: Comprehensive timezone validation
    - 48+ timezones × DST transitions = hundreds of cases
    - Automated test suite with date mocking
    - Property-based testing (e.g., QuickCheck)
    - Focus on critical timezones first (US, EU, Asia)

26. **Monitoring validation approaches**:
    - Synthetic transactions (scheduled test user)
    - Canary deployments (gradual rollout)
    - Shadow mode (run v2 alongside v1 without sending)
    - A/B testing (50% of users on v2)

---

## 5. Questions to Address Post-Launch

These questions should be answered based on production data and usage patterns after initial deployment.

---

### 5.1 Insufficient Scheduling Space

**Question**: Should we deliver partial notifications instead of failing completely when buffer invariant prevents scheduling all requested notifications?

**Current Behavior**: Scheduler fails entirely, user gets 0 notifications

**Alternative**: Accept partial success (e.g., 2 of 3 notifications), log warning

**Decision Criteria**: Monitor how often this occurs in production (if <1% of users, current approach is acceptable)

**Related**: See Section 1.1 for detailed technical analysis of this edge case

---

### 5.2 Retry Policy for Failed Notifications

**Question**: Should failed notifications be automatically retried?

**Current Behavior**: Failed notifications stay in `Failed` status permanently

**Options**:
- No retry (current, simplest)
- Automatic retry with exponential backoff
- Smart retry (only transient failures, not permanent failures like invalid tokens)

**Decision Criteria**: 
- Monitor failure rates for 2 weeks in production
- Classify failure types (transient vs. permanent)
- Decide on retry strategy based on observed failure patterns

---

### 5.3 Receipt Verification Job

**Question**: Should we implement a third job to verify Expo receipts?

**Background**: Expo provides receipt API to check actual delivery status (definitive `Delivered` vs `DeliveryFailed`)

**Trade-offs**:
- Pro: Better observability, accurate delivery metrics, can detect device issues
- Con: Additional complexity, more API calls, receipts may not be immediately available

**Decision Criteria**: Monitor `Sent` status vs. actual user engagement for 2 weeks. If significant discrepancy (>10%), implement receipt verification.

**Related**: See BUGS.md Issue #11 for implementation considerations

---

### 5.4 Scheduler Frequency Optimization

**Question**: Could Scheduler run less frequently (every 2-4 hours) to reduce load and cost?

**Current**: Hourly execution

**Trade-offs**:
- Less frequent: Lower cost, reduced MongoDB load
- More frequent: Faster timezone change detection, more responsive to user changes

**Analysis**:
- Scheduler creates notifications for "today" (localDate)
- As long as it runs at least once in each user's local morning (before their window), notifications will be scheduled
- Timezone change detection would be slower (but timezone changes are rare)

**Decision Criteria**: Monitor Scheduler execution time and MongoDB load in production. If costs are high, experiment with 2-hour frequency.

---

### 5.5 Load Testing Requirements

**Question**: What is the target user base and resource requirements?

**Scale Considerations**:
- 1K users: ~3K notifications/day (current expected scale)
- 10K users: ~30K notifications/day
- 100K users: ~300K notifications/day

**Action Items**:
- Define target user base (requires product/business input)
- Set up load testing environment with synthetic users
- Test Scheduler and Runner at 2x expected load
- Document resource requirements (CPU, memory, MongoDB load)

---

### 5.6 Disaster Recovery Planning

**Question**: What are the RTO/RPO requirements for MongoDB outage?

**Considerations**:
- Push notifications are time-sensitive but not critical
- Missing notifications for a few hours is likely acceptable
- Data loss (RPO) is more concerning than downtime (RTO)

**Action Items**:
- Get product/business input on acceptable downtime
- Document acceptable RTO (e.g., 4 hours?) and RPO (e.g., 1 hour?)
- Set up MongoDB backups (hourly snapshots, daily backups)
- Test restore procedure in staging
- Consider read replicas only if scale requires it

---

### 5.7 Expo API Rate Limiting

**Question**: Do we need client-side rate limiting to avoid hitting Expo's limits?

**Current State**: No client-side rate limiting implemented

**Action Items**:
- Research Expo API rate limits (check official documentation)
- Calculate expected API call volume at target scale
- Implement rate limiting if needed (e.g., batch sends, throttling)
- Add error handling for rate limit responses

**Decision Criteria**: Research first, implement only if needed for expected scale
