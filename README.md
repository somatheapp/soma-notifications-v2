# notificationsv2

Rewrite of the original notification service. Version two removes the long running node process in favor of a simpler two cronjob system. At midnight, a job runs to schedule the notifications for the day. Every 10 minutes, a runner sends any jobs that need to be sent for that 10 minute period and adds a record in the database saying the notification has been sent

## Scheduler

The scheduler is only for random notifications. The number of random notifications for the day is determined by the `DAILY_NOTIFICATION_COUNT` environment variable.

The start and end time ranges for the random notifications are determined by user settings. Start time is given by `settings.notifications.random.start`, and end time is determined by adding `settings.notifications.random.period_hours` to the start time. These times are zoneless, notifications will be sent according to the timezone of the user

Notifications have a duration for which they are valid. This can be configured with user settings. The duration is calculated by `settings.notifications.random.snooze_limit` (in minutes) multiplied by `settings.notifications.random.snooze_duration`. The default is 60 minutes. Notifications may not be scheduled within the duration window. E.g.

```
+----------------+
| Notification A |
+--+-------------+--+
   | Notification B |
   +----------------+

BAD!
```

This cannot happen because the notification duration for `B` starts in `A`

```
+----------------+
| Notification A |
+----------------+----------------+
                 | Notification B |
                 +----------------+
GOOD!
```

This can happen because the notification duration for `B` starts after the notification duration for `A` ends

The notification times are stored in `notifications` collection in the database with the following schema

```
{
  "_id": ObjectId(),
  "user": ObjectId(),
  "scheduledTime": ISODate(), // UTC for the Runner
  "leaseTime": ISODate(),     // When runner claimed the notification
  "localDate": "%Y-%m-%d",    // For the Scheduler to count "daily" totals
  "timezoneWhenScheduled": "America/New_York", // IANA timezone
  "status": "pending|in-flight|completed|canceled|sent|partial-failure|failed|sent-no-receipts"
  "receiptIds": [], // Pointers to Expo notification receipts
}
```

The scheduler also creates a record in the `notification_times` collection to preserve backward compatibility with the app. This allows us to release new a new notification service without having to touch the API or the app code. The schema of the legacy notification times document is below

```
{
  _id: ObjectId(),
  notifications: [], // ids of notifications in notifications collection
  user: ObjectId(),
  uuid: UUIDv4(),
  start: ISODate(),  // Beginning of random notification period
  end: ISODate(),    // End of random notification period
  times [],          // Start times of valid notification periods
}
```

### Timezones

Timezones are the trickiest part of this problem. The notifications must honor the users current timezone. The scheduler runs every hour, trying to schedule jobs for users. If a user's timezone does not match the `timezoneWhenScheduled` then all `pending` events are marked `canceled` and rescheduled with the correct timezone. The `scheduledTime` is in UTC. If `(completed + pending) < DAILY_NOTIFICATION_COUNT` the scheduler adds the number of events required (this handles runner canceled events)

The `localDate` field is used so the scheduler knows what day its scheduling for

## Runner

The runner application runs every 10 minutes. It uses the atomic update function in Mongo, `findOneAndUpdate` to find a valid `pending` notification and claim it by setting `leaseTime` to `$$NOW` (the `now()` function for Mongo) and `status` to `in-flight`. This ensures that multiple runners can run simultaneously without double notifications. It does mean that there's multiple database calls for each pending notification. Distributed systems are all about trade-offs, and `notifications_v2` prioritizes "at most once" delivery 

Once the lease is held and the notification is claimed, the runner sends a request to the Expo push service to send the notification, and saves any receipt IDs, as well as any errors from the Expo push service and sets the status to `sent`, `failed`, `partial-failure` or `sent-no-reciepts`. `sent` has no errors, and reciepts. The `failed` state is when the push service responds with an error and no reciepts, `partial-failure` returns an error and receipts of sent notifications. Finally `sent-no-reciepts` can happen if there are no errors, but no sent reciepts (this should not happen, but we log it for completion) 
