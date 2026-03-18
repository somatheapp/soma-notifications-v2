# notificationsv2

Rewrite of the original notification service. Version two removes the long running node process in favor of a simpler two cronjob system. At midnight, a job runs to schedule the notifications for the day. Every 10 minutes, a runner sends any jobs that need to be sent for that 10 minute period and adds a record in the database saying the notification has been sent

## Scheduler

The scheduler is only for random notifications. The number of random notifications for the day is determined by the `NUMBER_OF_NOTIFICATIONS` environment variable.

The start and end time ranges for the random notifications are determined by `NOTIFICATION_START_TIME` and `NOTIFICATION_END_TIME` respectively. The notification time environment variables contain a timezoneless time, notifications will be sent according to the timezone of the user.

Notifications have a duration for which they are valid. This can be configured with the `NOTIFICATION_VALID_DURATION` variable. The default is 60 minutes. Notifications may not be scheduled within the duration window. E.g.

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

The notification times are stored in `scheduledNotifications` collection in the database with a schema similar to what's below

```
{
  "user": "ObjectId()",
  "scheduledTime": "ISODate()", // UTC for the Runner
  "localDate": "2026-01-27",    // For the Scheduler to count "daily" totals
  "timezoneWhenScheduled": "Timezone",
  "status": "pending|completed|canceled"
}
```

### Timezones

Timezones are the trickiest part of this problem. The notifications must honor the users current timezone. The scheduler runs every hour, trying to schedule jobs for users. If a user's timezone does not match the `timezoneWhenScheduled` then all `pending` events are marked `canceled` and rescheduled with the correct timezone. The `scheduledTime` is in UTC. If `(completed + pending) < NUMBER_OF_NOTIFICATIONS` the scheduler adds the number of events required (this handles runner canceled events)

The `localDate` field is used so the scheduler knows what day its scheduling for

## Runner

The runner application runs every 10 minutes. It finds all the notifications that should go out now (in UTC) and checks if they're vaild. The check asserts that the user's timezone has not changed. If the users's timezone is not the same as the `timezoneWhenScheduled` the event is marked `canceled` and delivery is skipped. Otherwise the notification is delivered, and the receipt IDs are saved in the database
