//! Port of omnia-android's `OmniaReminders` and `OmniaQuickTimes`: reminders on chats ("remind me in 1 hour").
//!
//! Stored in account data `reminders` as `{"reminders": {"<room id>": {"at": <ms>, "name": "<chat name>"}}}`, so they
//! sync to every omnia client; each device notifies at `at`. A chat has at most one reminder.
//!
//! A snooze (Beeper's) is a reminder that also hides the chat, with `snoozed_at` (when it was snoozed) and, once the chat
//! came back, `returned`: `{"at": <ms>, "name": "<chat name>", "snoozed_at": <ms>, "returned": true}`.

use std::collections::BTreeMap;

use chrono::{Datelike, Duration, NaiveDateTime, TimeZone, Weekday};
use serde::Serialize;
use serde_json::{Value, json};

use super::account_data::{AccountDataType, is_room_id, long, object, object_at, overlay, text};

/// Reminders more than this long past are dropped when the type is written (24 hours).
pub const KEEP_MS: i64 = 24 * 60 * 60 * 1000;

/// How long after a snoozed chat comes back its unread mark has to arrive before "not unread" means it was read (2 min).
pub const SNOOZE_READ_GRACE_MS: i64 = 2 * 60 * 1000;

/// A reminder to look at the chat `room_id` (called `name`) at `at` (ms since the epoch).
///
/// A snooze is a reminder that also hides the chat: `snoozed_at` is when it was snoozed. Until `at` the chat is left out
/// of the lists (a message newer than `snoozed_at` brings it back early, like the archive); at `at` it comes back marked
/// unread at the top of the inbox (`returned`) until it's read.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub room_id: String,
    pub at: i64,
    pub name: Option<String>,
    pub snoozed_at: Option<i64>,
    pub returned: bool,
}

impl Reminder {
    pub fn new(room_id: &str, at: i64, name: Option<&str>) -> Self {
        Reminder { room_id: room_id.to_owned(), at, name: name.map(str::to_owned), snoozed_at: None, returned: false }
    }

    pub fn is_snooze(&self) -> bool {
        self.snoozed_at.is_some()
    }

    /// Whether the snoozed chat is still left out of the lists, given its latest message's time.
    pub fn hides_chat(&self, latest_message_at: Option<i64>, now: i64) -> bool {
        let Some(since) = self.snoozed_at else { return false };
        !self.returned && self.at > now && latest_message_at.is_none_or(|latest| latest <= since)
    }
}

/// What to do about a snooze that came due or ended (the phone's `handleSnooze`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SnoozeAction {
    /// A newer message ended the snooze early: remove it.
    End(Reminder),
    /// Its time came: mark the chat unread and the snooze returned.
    Return(Reminder),
    /// It came back and has been read: remove it.
    Finish(Reminder),
}

/// The reminders, by room.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminders {
    pub reminders: BTreeMap<String, Reminder>,
}

impl Reminders {
    /// Sets `room`'s reminder to `at`, or clears it if `at` is `None`. Reminders more than 24 hours before `now` are
    /// dropped too, so what is written stays small.
    pub fn set(&mut self, room: &str, name: Option<&str>, at: Option<i64>, now: i64) {
        self.set_all(&[(room.to_owned(), name.map(str::to_owned))], at, false, now);
    }

    /// Sets (or, with `at` `None`, clears) the reminder of each chat in one change. With `snooze`, the chats are hidden
    /// until `at`.
    pub fn set_all(&mut self, chats: &[(String, Option<String>)], at: Option<i64>, snooze: bool, now: i64) {
        self.drop_stale(now);
        for (room, name) in chats {
            self.reminders.remove(room);
            if let Some(at) = at {
                let reminder = Reminder { snoozed_at: snooze.then_some(now), ..Reminder::new(room, at, name.as_deref()) };
                self.reminders.insert(room.clone(), reminder);
            }
        }
    }

    /// Marks `room`'s snooze as returned (its chat is back, unread, at the top).
    pub fn mark_returned(&mut self, room: &str, now: i64) {
        self.drop_stale(now);
        if let Some(reminder) = self.reminders.get_mut(room).filter(|r| r.is_snooze() && !r.returned) {
            reminder.returned = true;
        }
    }

    /// Removes `room`'s reminder if it's still `reminder` (another device may have changed it meanwhile).
    pub fn remove_if_unchanged(&mut self, room: &str, reminder: &Reminder, now: i64) {
        self.drop_stale(now);
        if self.reminders.get(room) == Some(reminder) {
            self.reminders.remove(room);
        }
    }

    /// Drops the reminders more than 24 hours before `now`, but not a snoozed chat that came back and hasn't been read.
    pub fn drop_stale(&mut self, now: i64) {
        self.reminders.retain(|_, r| r.at > now - KEEP_MS || r.returned);
    }
}

/// What a snooze needs done now for a chat (the phone's `handleSnooze`): `rooms` are the chat's rooms (a merged chat
/// has several; the earliest snooze among them counts), `latest_message` its latest message's time and `has_new_content`
/// whether it has anything unread.
pub fn snooze_action(
    reminders: &Reminders,
    rooms: &[String],
    latest_message: Option<i64>,
    has_new_content: bool,
    now: i64,
) -> Option<SnoozeAction> {
    let reminder = snooze_of(reminders, rooms)?;
    let since = reminder.snoozed_at?;
    if !reminder.returned && latest_message.unwrap_or(0) > since && reminder.at > now {
        Some(SnoozeAction::End(reminder.clone()))
    } else if !reminder.returned && reminder.at <= now {
        Some(SnoozeAction::Return(reminder.clone()))
    } else if reminder.returned && !has_new_content && now - reminder.at > SNOOZE_READ_GRACE_MS {
        // The unread mark takes a moment to come back from the server.
        Some(SnoozeAction::Finish(reminder.clone()))
    } else {
        None
    }
}

/// The earliest snooze among a chat's rooms. (A merged chat's snooze may be on any of its rooms.)
pub fn snooze_of<'a>(reminders: &'a Reminders, rooms: &[String]) -> Option<&'a Reminder> {
    rooms.iter().filter_map(|id| reminders.reminders.get(id)).filter(|r| r.is_snooze()).min_by_key(|r| r.at)
}

impl AccountDataType for Reminders {
    const EVENT_SUFFIX: &'static str = "reminders";

    fn parse(content: &Value) -> Self {
        let reminders = object_at(content, "reminders")
            .into_iter()
            .filter_map(|(room, entry)| {
                let fields = entry.as_object()?;
                let at = long(fields.get("at"))?;
                let snoozed_at = long(fields.get("snoozed_at"));
                let returned = fields.get("returned").and_then(Value::as_bool) == Some(true) && snoozed_at.is_some();
                let reminder = Reminder { room_id: room.clone(), at, name: text(fields.get("name")), snoozed_at, returned };
                is_room_id(&room).then_some((room, reminder))
            })
            .collect();
        Reminders { reminders }
    }

    fn write(&self, previous: &Value) -> Value {
        // Unknown keys of an entry are kept from the previous entry of the same room.
        let before = object_at(previous, "reminders");
        let entries = self
            .reminders
            .iter()
            .map(|(room, reminder)| {
                let base = before.get(room).map(object).unwrap_or_default();
                let entry = overlay(
                    base,
                    [
                        ("at", Some(json!(reminder.at))),
                        ("name", reminder.name.as_ref().map(|n| json!(n))),
                        ("snoozed_at", reminder.snoozed_at.map(|t| json!(t))),
                        ("returned", reminder.returned.then_some(json!(true))),
                    ],
                );
                (room.clone(), entry)
            })
            .collect();
        overlay(object(previous), [("reminders", Some(Value::Object(entries)))])
    }
}

/// Quick times offered for reminders and send later, like Beeper's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum QuickTime {
    InOneHour,
    InThreeHours,
    TomorrowMorning,
    NextMonday,
}

impl QuickTime {
    pub const ALL: [QuickTime; 4] = [QuickTime::InOneHour, QuickTime::InThreeHours, QuickTime::TomorrowMorning, QuickTime::NextMonday];

    /// What the menu says.
    pub fn label(self) -> &'static str {
        match self {
            QuickTime::InOneHour => "In 1 hour",
            QuickTime::InThreeHours => "In 3 hours",
            QuickTime::TomorrowMorning => "Tomorrow at 9:00",
            QuickTime::NextMonday => "Next Monday at 9:00",
        }
    }

    /// When this reminder is due (ms), from `now` (ms), in the time zone `tz` (`chrono::Local` on the desktop).
    pub fn at<Tz: TimeZone>(self, now: i64, tz: &Tz) -> i64 {
        let hour = Duration::hours(1);
        match self {
            QuickTime::InOneHour => now + hour.num_milliseconds(),
            QuickTime::InThreeHours => now + 3 * hour.num_milliseconds(),
            QuickTime::TomorrowMorning | QuickTime::NextMonday => {
                let Some(start) = tz.timestamp_millis_opt(now).single() else { return now };
                let mut day = start.date_naive();
                loop {
                    day += Duration::days(1);
                    if self == QuickTime::TomorrowMorning || day.weekday() == Weekday::Mon {
                        break;
                    }
                }
                at_nine_in_the_morning(tz, day.and_hms_opt(9, 0, 0).expect("9:00 exists"))
            }
        }
    }
}

/// `local` in `tz` as ms; the first one if the time happens twice, and an hour later if it doesn't happen (the clocks
/// skip it).
fn at_nine_in_the_morning<Tz: TimeZone>(tz: &Tz, local: NaiveDateTime) -> i64 {
    let resolve = |t: NaiveDateTime| tz.from_local_datetime(&t).earliest();
    resolve(local).or_else(|| resolve(local + Duration::hours(1))).map_or_else(|| local.and_utc().timestamp_millis(), |t| t.timestamp_millis())
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;

    use super::*;

    const A: &str = "!a:example.com";
    const B: &str = "!b:example.com";

    fn reminder(room: &str, at: i64, name: Option<&str>) -> Reminder {
        Reminder::new(room, at, name)
    }

    fn snooze(room: &str, at: i64, snoozed_at: i64, returned: bool) -> Reminder {
        Reminder { snoozed_at: Some(snoozed_at), returned, ..Reminder::new(room, at, None) }
    }

    fn reminders(list: &[Reminder]) -> Reminders {
        Reminders { reminders: list.iter().map(|r| (r.room_id.clone(), r.clone())).collect() }
    }

    #[test]
    fn reminders_survive_being_stored() {
        let all = reminders(&[reminder(A, 1_000, Some("Alice")), reminder(B, 2_000, None)]);
        assert_eq!(Reminders::parse(&all.write(&Value::Null)), all);
        assert_eq!(Reminders::parse(&json!("not json")), Reminders::default());
    }

    #[test]
    fn setting_and_clearing_a_reminder_drops_old_ones() {
        let previous = json!({"reminders": {B: {"at": 1}}});
        let mut all = Reminders::parse(&previous);
        assert_eq!(all, reminders(&[reminder(B, 1, None)]));

        let now = 100 * 24 * 60 * 60 * 1000;
        all.set(A, Some("Alice"), Some(now + 1_000), now);
        // b is long past, so it's dropped.
        assert_eq!(all, reminders(&[reminder(A, now + 1_000, Some("Alice"))]));
        assert_eq!(Reminders::parse(&all.write(&previous)).reminders.keys().collect::<Vec<_>>(), vec![A]);

        all.set(A, Some("Alice"), None, now);
        assert!(all.reminders.is_empty());
    }

    #[test]
    fn a_reminder_is_kept_until_a_day_after_it_was_due() {
        let now = 10 * KEEP_MS;
        let mut all = reminders(&[reminder(A, now - KEEP_MS, None), reminder(B, now - KEEP_MS + 1, None)]);
        all.drop_stale(now);
        assert_eq!(all.reminders.keys().collect::<Vec<_>>(), vec![B]);
    }

    #[test]
    fn a_malformed_entry_is_skipped_and_a_malformed_event_reads_as_empty() {
        for content in [json!(null), json!({"reminders": 3}), json!({"reminders": [1]})] {
            assert_eq!(Reminders::parse(&content), Reminders::default());
        }
        let content = json!({"reminders": {
            A: {"at": 5, "name": "Mum"},
            B: {"name": "no time"},
            "!c:x.y": {"at": "x"},
            "!d:x.y": 7,
            "not a room": {"at": 1},
        }});
        assert_eq!(Reminders::parse(&content), reminders(&[reminder(A, 5, Some("Mum"))]));
    }

    #[test]
    fn writing_keeps_unknown_keys_on_the_top_level_and_on_entries() {
        let previous = json!({"future": 1, "reminders": {
            A: {"at": 1, "name": "Old", "snooze": 3},
            B: {"at": 2, "extra": true},
        }});
        let mut all = Reminders::parse(&previous);
        all.set(B, None, None, 0);
        all.set(A, None, Some(9), 0);
        assert_eq!(all.write(&previous), json!({"future": 1, "reminders": {A: {"at": 9, "snooze": 3}}}));
    }

    // omnia-android's OmniaRemindersTest: a snooze survives being stored and hides the chat until its time or a newer message.
    #[test]
    fn a_snooze_survives_being_stored_and_hides_the_chat_until_its_time_or_a_newer_message() {
        let snoozed = Reminder { name: Some("Alice".into()), ..snooze(A, 5_000, 1_000, false) };
        let returned = Reminder { name: None, ..snooze(B, 2_000, 500, true) };
        let all = reminders(&[snoozed.clone(), returned.clone()]);
        assert_eq!(Reminders::parse(&all.write(&Value::Null)), all);
        assert!(snoozed.hides_chat(Some(900), 2_000));
        assert!(!snoozed.hides_chat(Some(1_500), 2_000));
        assert!(!snoozed.hides_chat(Some(900), 6_000));
        assert!(!returned.hides_chat(None, 0));
        assert!(!Reminder::new(A, 5_000, None).hides_chat(None, 0));
        // A snooze with no message time known yet hides the chat.
        assert!(snoozed.hides_chat(None, 2_000));
    }

    #[test]
    fn a_snooze_is_stored_with_snoozed_at_and_returned_and_a_plain_reminder_without() {
        let all = reminders(&[snooze(A, 5, 1, true), reminder(B, 7, Some("Bo"))]);
        assert_eq!(all.write(&Value::Null), json!({"reminders": {A: {"at": 5, "snoozed_at": 1, "returned": true}, B: {"at": 7, "name": "Bo"}}}));
        // `returned` means nothing on a reminder that isn't a snooze.
        let parsed = Reminders::parse(&json!({"reminders": {A: {"at": 5, "returned": true}, B: {"at": 5, "snoozed_at": 2, "returned": "yes"}}}));
        assert_eq!(parsed, reminders(&[reminder(A, 5, None), snooze(B, 5, 2, false)]));
    }

    #[test]
    fn setting_a_snooze_remembers_when_and_batches_every_chat() {
        let mut all = reminders(&[reminder(B, 9_000, None)]);
        let chats = [(A.to_owned(), Some("Alice".to_owned())), (B.to_owned(), None)];
        all.set_all(&chats, Some(5_000), true, 1_000);
        assert_eq!(all.reminders[A], Reminder { name: Some("Alice".into()), ..snooze(A, 5_000, 1_000, false) });
        assert_eq!(all.reminders[B], snooze(B, 5_000, 1_000, false));
        all.set_all(&chats, None, true, 1_000);
        assert!(all.reminders.is_empty());
    }

    #[test]
    fn a_returned_snooze_is_kept_past_a_day_until_it_is_read() {
        let now = 10 * KEEP_MS;
        let mut all = reminders(&[snooze(A, now - 2 * KEEP_MS, 0, true), snooze(B, now - 2 * KEEP_MS, 0, false)]);
        all.drop_stale(now);
        assert_eq!(all.reminders.keys().collect::<Vec<_>>(), vec![A]);
    }

    #[test]
    fn a_snooze_is_returned_once_and_removed_only_if_unchanged() {
        let mut all = reminders(&[snooze(A, 5, 1, false), reminder(B, 5, None)]);
        all.mark_returned(A, 6);
        all.mark_returned(B, 6);
        assert!(all.reminders[A].returned && !all.reminders[B].returned);
        // Another device changed the snooze meanwhile: it isn't removed.
        all.remove_if_unchanged(A, &snooze(A, 5, 1, false), 6);
        assert!(all.reminders.contains_key(A));
        all.remove_if_unchanged(A, &snooze(A, 5, 1, true), 6);
        assert!(!all.reminders.contains_key(A));
    }

    #[test]
    fn the_snooze_action_follows_the_phones_rules() {
        let rooms = [A.to_owned()];
        let waiting = reminders(&[snooze(A, 5_000, 1_000, false)]);
        // Not due, nothing newer: nothing to do.
        assert_eq!(snooze_action(&waiting, &rooms, Some(900), false, 2_000), None);
        // A message after the snooze ends it early.
        assert_eq!(snooze_action(&waiting, &rooms, Some(1_500), false, 2_000), Some(SnoozeAction::End(snooze(A, 5_000, 1_000, false))));
        // Its time came: the chat comes back, even with a newer message.
        assert_eq!(snooze_action(&waiting, &rooms, Some(900), false, 5_000), Some(SnoozeAction::Return(snooze(A, 5_000, 1_000, false))));
        assert_eq!(snooze_action(&waiting, &rooms, Some(2_000), false, 6_000), Some(SnoozeAction::Return(snooze(A, 5_000, 1_000, false))));
        // Back and unread: stays. Back and read, but the unread mark may not have arrived yet: stays for 2 minutes.
        let back = reminders(&[snooze(A, 5_000, 1_000, true)]);
        assert_eq!(snooze_action(&back, &rooms, Some(900), true, 5_000 + SNOOZE_READ_GRACE_MS + 1), None);
        assert_eq!(snooze_action(&back, &rooms, Some(900), false, 5_000 + SNOOZE_READ_GRACE_MS), None);
        assert_eq!(
            snooze_action(&back, &rooms, Some(900), false, 5_000 + SNOOZE_READ_GRACE_MS + 1),
            Some(SnoozeAction::Finish(snooze(A, 5_000, 1_000, true)))
        );
        // A plain reminder is no snooze.
        assert_eq!(snooze_action(&reminders(&[reminder(A, 1, None)]), &rooms, None, false, 99), None);
    }

    #[test]
    fn a_merged_chats_snooze_can_be_on_any_of_its_rooms_the_earliest_counts() {
        let all = reminders(&[snooze(A, 9_000, 1_000, false), snooze(B, 4_000, 1_000, false), reminder("!c:example.com", 1, None)]);
        let rooms = [A.to_owned(), B.to_owned(), "!c:example.com".to_owned()];
        assert_eq!(snooze_of(&all, &rooms).map(|r| r.room_id.as_str()), Some(B));
        assert_eq!(snooze_of(&all, &["!z:x.y".to_owned()]), None);
    }

    // 2026-10-31 (a Saturday) 15:30 in UTC+10, as ms since the epoch.
    fn saturday_afternoon() -> (i64, FixedOffset) {
        let tz = FixedOffset::east_opt(10 * 3600).unwrap();
        (tz.with_ymd_and_hms_ms(2026, 10, 31, 15, 30), tz)
    }

    trait AtLocal {
        fn with_ymd_and_hms_ms(&self, y: i32, m: u32, d: u32, h: u32, min: u32) -> i64;
    }

    impl AtLocal for FixedOffset {
        fn with_ymd_and_hms_ms(&self, y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
            self.with_ymd_and_hms(y, m, d, h, min, 0).unwrap().timestamp_millis()
        }
    }

    #[test]
    fn quick_times_in_hours_add_whole_hours() {
        let (now, tz) = saturday_afternoon();
        assert_eq!(QuickTime::InOneHour.at(now, &tz), now + 3_600_000);
        assert_eq!(QuickTime::InThreeHours.at(now, &tz), now + 3 * 3_600_000);
    }

    #[test]
    fn tomorrow_morning_is_nine_the_next_day_in_the_time_zone() {
        let (now, tz) = saturday_afternoon();
        assert_eq!(QuickTime::TomorrowMorning.at(now, &tz), tz.with_ymd_and_hms_ms(2026, 11, 1, 9, 0));
        // Just after midnight there is still a tomorrow, not today.
        let after_midnight = tz.with_ymd_and_hms_ms(2026, 11, 1, 0, 5);
        assert_eq!(QuickTime::TomorrowMorning.at(after_midnight, &tz), tz.with_ymd_and_hms_ms(2026, 11, 2, 9, 0));
    }

    #[test]
    fn next_monday_is_nine_on_the_following_monday_never_today() {
        let (now, tz) = saturday_afternoon();
        assert_eq!(QuickTime::NextMonday.at(now, &tz), tz.with_ymd_and_hms_ms(2026, 11, 2, 9, 0));
        let monday = tz.with_ymd_and_hms_ms(2026, 11, 2, 8, 0);
        assert_eq!(QuickTime::NextMonday.at(monday, &tz), tz.with_ymd_and_hms_ms(2026, 11, 9, 9, 0));
    }

    #[test]
    fn the_time_zone_decides_what_tomorrow_is() {
        // 2026-10-31 20:00 UTC is already the next day in UTC+10.
        let utc = FixedOffset::east_opt(0).unwrap();
        let now = utc.with_ymd_and_hms_ms(2026, 10, 31, 20, 0);
        let sydney = FixedOffset::east_opt(10 * 3600).unwrap();
        assert_eq!(QuickTime::TomorrowMorning.at(now, &utc), utc.with_ymd_and_hms_ms(2026, 11, 1, 9, 0));
        assert_eq!(QuickTime::TomorrowMorning.at(now, &sydney), sydney.with_ymd_and_hms_ms(2026, 11, 2, 9, 0));
    }

    #[test]
    fn quick_times_have_labels() {
        assert_eq!(QuickTime::ALL.map(QuickTime::label)[2], "Tomorrow at 9:00");
    }

    #[test]
    fn room_version_12_ids_without_a_server_are_accepted() {
        let parsed = Reminders::parse(&json!({"reminders": {"!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940": {"at": 5}}}));
        assert_eq!(parsed, reminders(&[reminder("!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940", 5, None)]));
    }
}
