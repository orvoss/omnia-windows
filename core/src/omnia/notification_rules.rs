//! Port of omnia-android's `OmniaNotificationRules` (`libraries/omnia/OmniaNotifications.kt`) and the rules its
//! `DefaultNotificationDrawerManager.omniaArranged` applies, plus what the desktop adds because it has no push
//! server deciding for it (old and own messages, the window being in front).
//!
//! Matrix's push rules have already said the message notifies (omnia-server's rules mute hidden chats, silenced
//! networks and Telegram ads for pushes; the app checks again here, since its account data can be newer).

use serde::Serialize;

use super::bridge_noise::is_bridge_noise_notification;
use super::chat_overrides::ChatOverrides;
use super::display_names;
use super::folders::Folders;
use super::hidden::Hidden;
use super::merged_chats::MergedChats;
use super::network::Network;
use super::network_notifications::NetworkNotifications;
use super::reels;

/// Messages older than this when they arrive don't notify: they come in a catch-up sync (after sleep, or a lost
/// connection), and the unread count shows them.
pub const TOO_OLD_MS: i64 = 10 * 60 * 1000;

/// What omnia changes about notifications, read from the account data the chat list uses:
///
/// - Hidden chats and chats in hidden folders don't notify.
/// - A merged chat notifies as one chat: its main room.
/// - Nothing notifies for a room of a merged chat that is open.
/// - Each network can notify for everything, only mentions and replies, or nothing.
pub struct NotificationRules<'a> {
    pub hidden: &'a Hidden,
    pub folders: &'a Folders,
    pub merged: &'a MergedChats,
    pub networks: &'a NetworkNotifications,
    pub overrides: &'a ChatOverrides,
}

impl NotificationRules<'_> {
    /// The name the owner gave `room`'s chat in omnia, if any.
    pub fn chat_name(&self, room: &str) -> Option<&str> {
        self.overrides.name_for(&self.notification_room(room))
    }

    /// The chat's photo given in omnia (an mxc URL), if any.
    pub fn chat_photo(&self, room: &str) -> Option<&str> {
        self.overrides.avatar_for(&self.notification_room(room))
    }

    /// Whether a message from `sender` stays silent because of its network's setting. Bridge bots always notify:
    /// they write when a network needs the user (logged out, an error).
    pub fn silenced_by_network(&self, sender: &str, is_mention_or_reply: bool) -> bool {
        !Network::is_bridge_bot(sender)
            && self.networks.silences(Network::of_user(sender).map(Network::bridge), is_mention_or_reply)
    }

    /// The rooms of `room`'s chat: all of a merged chat's rooms, main room first, or just `room`.
    pub fn chat_rooms(&self, room: &str) -> Vec<String> {
        let rooms = self.merged.rooms_merged_with(room);
        if rooms.is_empty() { vec![room.to_owned()] } else { rooms }
    }

    pub fn is_hidden(&self, room: &str) -> bool {
        self.hidden.is_hidden(&self.folders.folders, &self.chat_rooms(room))
    }

    /// The room a notification for `room` is shown under: its merged chat's main room.
    pub fn notification_room(&self, room: &str) -> String {
        self.chat_rooms(room).swap_remove(0)
    }

    /// Whether `room` is part of the chat open on screen, `open_room`.
    pub fn is_in_open_chat(&self, room: &str, open_room: Option<&str>) -> bool {
        open_room.is_some_and(|open| self.chat_rooms(room).iter().any(|r| r == open))
    }
}

/// A message (or invite) the push rules say notifies, as the SDK glue read it.
#[derive(Clone, Debug, Default)]
pub struct Incoming {
    pub room_id: String,
    pub event_id: Option<String>,
    pub sender: String,
    /// The sender's name in the room, "(WA)" already cleaned.
    pub sender_name: String,
    pub sender_avatar: Option<String>,
    /// The room's own name and photo (without omnia's overrides).
    pub room_name: String,
    pub room_avatar: Option<String>,
    pub is_dm: bool,
    /// The room's network, if it's bridged (the server's room map, else a guess from its members).
    pub network: Option<Network>,
    /// The message's own text (its `body`), for the bridge noise and ad checks; `None` for anything without one.
    pub body: Option<String>,
    /// One line for the message's kind: its text, "Photo", "Voice message", ...
    pub text: String,
    /// Whether the message is a shared reel (link-only, leading link, HTML link, or reel preview image/video).
    pub is_reel: bool,
    /// The push rules highlight it: a mention of the user, a keyword, or (with intentional mentions) a reply.
    pub is_mention_or_reply: bool,
    /// The push rules ask for a sound.
    pub push_noisy: bool,
    /// An edit (`m.replace`): never notifies, the original did.
    pub is_edit: bool,
    /// A reaction to one of the user's messages; `text` is "Reacted ❤️ to “…”".
    pub is_reaction: bool,
    pub is_invite: bool,
    /// The server's timestamp, ms since the epoch.
    pub sent_at: i64,
}

/// What the app knows that the rules depend on.
#[derive(Clone, Copy, Debug, Default)]
pub struct Context<'a> {
    pub own_user: &'a str,
    pub now: i64,
    /// When this session started syncing. Earlier messages came while omnia wasn't running (the phone told the user).
    pub started_at: i64,
    /// The chat open in the window, if the window is in front (focused and not minimised).
    pub open_room: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ToastKind {
    Message,
    Invite,
    Reminder,
}

/// A notification to show, ready for the shell's toasts.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Toast {
    pub kind: ToastKind,
    /// The chat the toast opens and is grouped under: a merged chat's main room.
    pub room_id: String,
    /// Where a quick reply goes: the message's own room (its network), which may not be `room_id`.
    pub reply_room_id: String,
    pub event_id: Option<String>,
    /// The chat's name (omnia's own if given).
    pub title: String,
    /// "<sender>: <text>" in a group, the text in a DM.
    pub body: String,
    /// The picture for the toast (an mxc URL): a DM's person, else the chat's photo, else the sender's.
    pub avatar: Option<String>,
    /// The network's bridge name, for its name on the toast and its sound.
    pub network: Option<&'static str>,
    /// Plays a sound. People on a network always do: the bridge bot makes even a DM a three-member room, which
    /// Matrix's default push rules make "notify without sound".
    pub noisy: bool,
}

/// Why a notification isn't shown, for logs and tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    Own,
    Edit,
    Old,
    Hidden,
    BridgeNoise,
    SilencedNetwork,
    OpenChat,
    /// The chat is muted (its room's own notification mode is Mute). Messages never get here then (the push rules
    /// stay quiet); reactions, which omnia reads itself, check it.
    Muted,
}

/// What a synced reaction's room and sender say before the message it's on is known.
#[derive(Clone, Copy, Debug)]
pub struct ReactionFacts<'a> {
    pub room_id: &'a str,
    pub sender: &'a str,
    pub sent_at: i64,
    /// The room's own notification mode is Mute.
    pub muted: bool,
}

/// Why a reaction can't make a toast whatever message it's on, if so: checked before that message is read from the
/// server, so reactions in muted, hidden or open chats, from silenced networks, old ones and the user's own cost no
/// request. [`decide`] still runs on the ones that pass.
pub fn skip_reaction_early(rules: &NotificationRules<'_>, reaction: &ReactionFacts<'_>, context: &Context<'_>) -> Option<Skip> {
    if reaction.sender == context.own_user {
        return Some(Skip::Own);
    }
    if reaction.sent_at < context.started_at || context.now - reaction.sent_at > TOO_OLD_MS {
        return Some(Skip::Old);
    }
    if reaction.muted {
        return Some(Skip::Muted);
    }
    if rules.is_hidden(reaction.room_id) {
        return Some(Skip::Hidden);
    }
    // A reaction is never a mention or reply, as in `decide`.
    if rules.silenced_by_network(reaction.sender, false) {
        return Some(Skip::SilencedNetwork);
    }
    if rules.is_in_open_chat(reaction.room_id, context.open_room) {
        return Some(Skip::OpenChat);
    }
    None
}

/// The toast for `incoming`, or why there is none.
pub fn decide(rules: &NotificationRules<'_>, incoming: &Incoming, context: &Context<'_>) -> Result<Toast, Skip> {
    let room = incoming.room_id.as_str();
    if incoming.sender == context.own_user {
        return Err(Skip::Own);
    }
    if incoming.is_edit {
        return Err(Skip::Edit);
    }
    if incoming.sent_at < context.started_at || context.now - incoming.sent_at > TOO_OLD_MS {
        return Err(Skip::Old);
    }
    if rules.is_hidden(room) {
        return Err(Skip::Hidden);
    }
    if !incoming.is_invite {
        if is_bridge_noise_notification(&incoming.sender, incoming.body.as_deref(), incoming.event_id.as_deref()) {
            return Err(Skip::BridgeNoise);
        }
        if rules.silenced_by_network(&incoming.sender, incoming.is_mention_or_reply) {
            return Err(Skip::SilencedNetwork);
        }
    }
    if rules.is_in_open_chat(room, context.open_room) {
        return Err(Skip::OpenChat);
    }

    let notification_room = rules.notification_room(room);
    let chat_name = rules.chat_name(room);
    let chat_photo = rules.chat_photo(room);
    let bridged_person = Network::of_user(&incoming.sender).is_some() && !Network::is_bridge_bot(&incoming.sender);
    // A bridged DM has the bridge bot in it, so it can look like a group: it counts as a DM when it's marked direct
    // or has at most 3 members (`incoming.is_dm`, set by `notifications::complete`), or is named after its sender
    // (omnia-android's `omniaDm`), so the name isn't repeated.
    let is_dm = incoming.is_dm
        || Network::of_user(&incoming.sender).is_some()
            && display_names::is_named_after(&incoming.room_name, &incoming.sender_name);
    // In a DM, the chat's name and photo given in omnia are the person's too.
    let sender_name = chat_name.filter(|_| is_dm).unwrap_or(&incoming.sender_name);
    let title = chat_name.map(str::to_owned).unwrap_or_else(|| {
        if incoming.room_name.is_empty() { incoming.sender_name.clone() } else { incoming.room_name.clone() }
    });
    let avatar = chat_photo.map(str::to_owned).or_else(|| {
        if is_dm {
            incoming.sender_avatar.clone().or_else(|| incoming.room_avatar.clone())
        } else {
            incoming.room_avatar.clone().or_else(|| incoming.sender_avatar.clone())
        }
    });
    let (kind, body) = if incoming.is_invite {
        (ToastKind::Invite, format!("{sender_name} invited you"))
    } else if incoming.is_reaction {
        let text = incoming.text.clone();
        (ToastKind::Message, if is_dm { text } else { format!("{sender_name}: {text}") })
    } else {
        // A shared reel becomes "<sender> sent you a reel" in a DM or "<sender> sent a reel" in a group; it says who,
        // so a group doesn't add the name again. Text preceding a reel link ("see <link>") keeps its text.
        let is_reel = incoming.is_reel
            || incoming
                .body
                .as_deref()
                .filter(|b| *b == incoming.text || incoming.text == "Reel")
                .is_some_and(|b| reels::is_only_reel_link(Some(b)) || reels::starts_with_reel_link(b));
        if is_reel {
            (ToastKind::Message, reels::reel_notification_text(sender_name, is_dm))
        } else if is_dm {
            (ToastKind::Message, incoming.text.clone())
        } else {
            (ToastKind::Message, format!("{sender_name}: {}", incoming.text))
        }
    };
    let network = Network::of_user(&incoming.sender).or(incoming.network).map(Network::bridge);
    Ok(Toast {
        kind,
        room_id: notification_room,
        reply_room_id: incoming.room_id.clone(),
        // A reaction isn't in the timeline: its toast opens the chat without jumping to it.
        event_id: incoming.event_id.clone().filter(|_| !incoming.is_reaction),
        title,
        body,
        avatar,
        network,
        noisy: incoming.push_noisy || bridged_person,
    })
}

/// The toast for a reminder that came due; a snooze's says its chat is back.
pub fn reminder_toast(rules: &NotificationRules<'_>, room: &str, name: Option<&str>, snooze: bool) -> Toast {
    let title = rules.chat_name(room).or(name).unwrap_or("A chat").to_owned();
    Toast {
        kind: ToastKind::Reminder,
        room_id: rules.notification_room(room),
        reply_room_id: room.to_owned(),
        event_id: None,
        title: if snooze { "Snoozed chat is back" } else { "Reminder" }.to_owned(),
        body: title,
        avatar: rules.chat_photo(room).map(str::to_owned),
        network: None,
        noisy: true,
    }
}

/// Which reminders to show now: those due by `now` but less than a day late, not shown on this device yet.
/// `shown` holds `<room>@<at>` keys.
pub fn due_reminders<'r>(
    reminders: &'r super::reminders::Reminders,
    shown: &std::collections::HashSet<String>,
    now: i64,
) -> Vec<&'r super::reminders::Reminder> {
    reminders
        .reminders
        .values()
        .filter(|r| r.at <= now && now - r.at < super::reminders::KEEP_MS && !shown.contains(&reminder_key(r)))
        .collect()
}

/// The key a shown reminder is remembered by: a reminder set again for another time shows again.
pub fn reminder_key(reminder: &super::reminders::Reminder) -> String {
    format!("{}@{}", reminder.room_id, reminder.at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omnia::folders::Folder;
    use crate::omnia::network_notifications::NotifyLevel;
    use crate::omnia::reminders::{Reminder, Reminders};

    const A: &str = "!a:example.com";
    const B: &str = "!b:example.com";
    const C: &str = "!c:example.com";
    const D: &str = "!d:example.com";
    const ME: &str = "@alice:example.com";
    const NOW: i64 = 1_800_000_000_000;

    struct Fixture {
        hidden: Hidden,
        folders: Folders,
        merged: MergedChats,
        networks: NetworkNotifications,
        overrides: ChatOverrides,
    }

    impl Fixture {
        fn new() -> Self {
            let mut hidden = Hidden::default();
            hidden.rooms.insert(C.into());
            hidden.folders.insert("secret".into());
            let folder = Folder { id: "secret".into(), name: "Secret".into(), rooms: vec![D.into()], ..Folder::default() };
            Fixture {
                hidden,
                folders: Folders { folders: vec![folder] },
                merged: MergedChats { chats: vec![vec![A.into(), B.into()]] },
                networks: NetworkNotifications::default(),
                overrides: ChatOverrides::default(),
            }
        }

        fn rules(&self) -> NotificationRules<'_> {
            NotificationRules {
                hidden: &self.hidden,
                folders: &self.folders,
                merged: &self.merged,
                networks: &self.networks,
                overrides: &self.overrides,
            }
        }
    }

    fn message(room: &str, sender: &str, text: &str) -> Incoming {
        Incoming {
            room_id: room.into(),
            event_id: Some("$e".into()),
            sender: sender.into(),
            sender_name: "Alice".into(),
            room_name: "Family".into(),
            body: Some(text.into()),
            text: text.into(),
            sent_at: NOW - 1000,
            ..Incoming::default()
        }
    }

    fn context() -> Context<'static> {
        Context { own_user: ME, now: NOW, started_at: NOW - 60_000, open_room: None }
    }

    // omnia-android's OmniaNotificationRulesTest.

    #[test]
    fn hidden_chats_and_chats_in_hidden_folders_are_hidden() {
        let f = Fixture::new();
        assert!(f.rules().is_hidden(C));
        assert!(f.rules().is_hidden(D));
        assert!(!f.rules().is_hidden(A));
    }

    #[test]
    fn a_merged_chat_notifies_under_its_main_room_and_is_open_if_any_of_its_rooms_is() {
        let f = Fixture::new();
        let rules = f.rules();
        assert_eq!(rules.notification_room(B), A);
        assert_eq!(rules.notification_room(C), C);
        assert!(rules.is_in_open_chat(B, Some(A)));
        assert!(!rules.is_in_open_chat(C, Some(A)));
        assert!(!rules.is_in_open_chat(C, None));
    }

    #[test]
    fn bridge_connection_notices_are_noise_other_messages_are_not() {
        let bot = "@whatsappbot:example.com";
        assert!(is_bridge_noise_notification(bot, Some("State update for +61400000000: CONNECTED"), None));
        assert!(!is_bridge_noise_notification(bot, Some("State update for +61400000000: LOGGED_OUT"), None));
        assert!(!is_bridge_noise_notification("@whatsapp_61400000000:example.com", Some("State update for x: CONNECTED"), None));
        assert!(!is_bridge_noise_notification(bot, None, None));
    }

    #[test]
    fn a_network_set_to_mentions_only_notifies_for_mentions_and_bots_always_notify() {
        let mut f = Fixture::new();
        f.networks.set("whatsapp", NotifyLevel::MentionsOnly);
        f.networks.set("signal", NotifyLevel::Off);
        let rules = f.rules();
        assert!(rules.silenced_by_network("@whatsapp_61400000000:example.com", false));
        assert!(!rules.silenced_by_network("@whatsapp_61400000000:example.com", true));
        assert!(rules.silenced_by_network("@signal_abc:example.com", true));
        assert!(!rules.silenced_by_network("@signalbot:example.com", false));
        assert!(!rules.silenced_by_network("@telegram_1:example.com", false));
        assert!(!rules.silenced_by_network("@alice:example.com", false));
    }

    #[test]
    fn chat_names_and_photos_come_from_the_main_room() {
        let mut f = Fixture::new();
        f.overrides.set_name(A, Some("Mum"));
        f.overrides.set_avatar(A, Some("mxc://x/mum"));
        assert_eq!(f.rules().chat_name(B), Some("Mum"));
        assert_eq!(f.rules().chat_photo(B), Some("mxc://x/mum"));
        assert_eq!(f.rules().chat_name(C), None);
    }

    // What `omniaArranged` does with them, and the desktop's own checks.

    #[test]
    fn a_group_message_says_who_sent_it_under_the_chat_name() {
        let f = Fixture::new();
        let toast = decide(&f.rules(), &message("!g:x", "@alice:x", "Hi all"), &context()).unwrap();
        assert_eq!(toast.title, "Family");
        assert_eq!(toast.body, "Alice: Hi all");
        assert_eq!(toast.room_id, "!g:x");
        assert_eq!(toast.kind, ToastKind::Message);
        assert!(!toast.noisy);
    }

    #[test]
    fn a_dm_shows_just_the_text_with_the_persons_photo() {
        let f = Fixture::new();
        let mut incoming = message("!dm:x", "@alice:x", "Hi");
        incoming.is_dm = true;
        incoming.sender_avatar = Some("mxc://x/alice".into());
        incoming.room_avatar = Some("mxc://x/room".into());
        let toast = decide(&f.rules(), &incoming, &context()).unwrap();
        assert_eq!(toast.body, "Hi");
        assert_eq!(toast.avatar.as_deref(), Some("mxc://x/alice"));
    }

    #[test]
    fn a_group_with_no_photo_shows_the_latest_senders_picture() {
        // The phone's `createRoomMessage without a room avatar uses the latest sender's picture`.
        let f = Fixture::new();
        let mut incoming = message("!group:x", "@alice:x", "Hi");
        incoming.room_name = "Friends".into();
        incoming.room_avatar = None;
        incoming.sender_avatar = Some("mxc://x/alice".into());
        assert_eq!(decide(&f.rules(), &incoming, &context()).unwrap().avatar.as_deref(), Some("mxc://x/alice"));
        // With its own photo the group keeps it; with neither there's none (the shell draws the network's badge).
        incoming.room_avatar = Some("mxc://x/group".into());
        assert_eq!(decide(&f.rules(), &incoming, &context()).unwrap().avatar.as_deref(), Some("mxc://x/group"));
        incoming.room_avatar = None;
        incoming.sender_avatar = None;
        assert_eq!(decide(&f.rules(), &incoming, &context()).unwrap().avatar, None);
    }

    #[test]
    fn a_bridged_chat_named_after_its_sender_is_a_dm_without_repeating_the_name() {
        let f = Fixture::new();
        // The bridge bot makes the room look like a group; it's named after the person (case/suffix insensitive).
        let mut incoming = message("!dm:x", "@instagram_1:example.com", "Hi");
        incoming.room_name = "alice (WA)".into();
        incoming.room_avatar = None;
        incoming.sender_avatar = Some("mxc://x/alice".into());
        let toast = decide(&f.rules(), &incoming, &context()).unwrap();
        assert_eq!((toast.title.as_str(), toast.body.as_str()), ("alice (WA)", "Hi"));
        assert_eq!(toast.avatar.as_deref(), Some("mxc://x/alice"));
        // Not bridged, or not named after the sender: still a group.
        let mut plain = message("!dm:x", "@alice:x", "Hi");
        plain.room_name = "Alice".into();
        assert_eq!(decide(&f.rules(), &plain, &context()).unwrap().body, "Alice: Hi");
        let mut other = message("!g:x", "@instagram_1:example.com", "Hi");
        other.room_name = "Family".into();
        assert_eq!(decide(&f.rules(), &other, &context()).unwrap().body, "Alice: Hi");
    }

    #[test]
    fn a_reaction_says_what_was_reacted_to_and_opens_the_chat_without_a_message() {
        let f = Fixture::new();
        let mut reaction = message("!g:x", "@alice:x", "");
        reaction.is_reaction = true;
        reaction.text = "Reacted ❤️ to “see you at 5”".into();
        let toast = decide(&f.rules(), &reaction, &context()).unwrap();
        assert_eq!(toast.body, "Alice: Reacted ❤️ to “see you at 5”");
        assert_eq!(toast.event_id, None);
        reaction.is_dm = true;
        assert_eq!(decide(&f.rules(), &reaction, &context()).unwrap().body, "Reacted ❤️ to “see you at 5”");
    }

    #[test]
    fn a_merged_chat_toast_opens_the_main_room_and_replies_in_the_messages_own_room() {
        let mut f = Fixture::new();
        f.overrides.set_name(A, Some("Mum"));
        let mut incoming = message(B, "@whatsapp_614:example.com", "Dinner?");
        incoming.is_dm = true;
        let toast = decide(&f.rules(), &incoming, &context()).unwrap();
        assert_eq!(toast.room_id, A);
        assert_eq!(toast.reply_room_id, B);
        assert_eq!(toast.title, "Mum");
        assert_eq!(toast.network, Some("whatsapp"));
        // A person on a network always plays a sound.
        assert!(toast.noisy);
    }

    #[test]
    fn hidden_chats_bridge_noise_and_silenced_networks_dont_notify() {
        let mut f = Fixture::new();
        f.networks.set("signal", NotifyLevel::Off);
        let ctx = context();
        assert_eq!(decide(&f.rules(), &message(C, "@alice:x", "hi"), &ctx), Err(Skip::Hidden));
        assert_eq!(decide(&f.rules(), &message(D, "@alice:x", "hi"), &ctx), Err(Skip::Hidden));
        let noise = message("!r:x", "@whatsappbot:example.com", "State update for +614: CONNECTED");
        assert_eq!(decide(&f.rules(), &noise, &ctx), Err(Skip::BridgeNoise));
        let signal = message("!r:x", "@signal_abc:example.com", "hi");
        assert_eq!(decide(&f.rules(), &signal, &ctx), Err(Skip::SilencedNetwork));
    }

    #[test]
    fn nothing_notifies_for_the_chat_in_front() {
        let f = Fixture::new();
        let ctx = Context { open_room: Some(A), ..context() };
        assert_eq!(decide(&f.rules(), &message(B, "@alice:x", "hi"), &ctx), Err(Skip::OpenChat));
        assert_eq!(decide(&f.rules(), &message(A, "@alice:x", "hi"), &ctx), Err(Skip::OpenChat));
        assert!(decide(&f.rules(), &message("!other:x", "@alice:x", "hi"), &ctx).is_ok());
    }

    #[test]
    fn own_edited_and_old_messages_dont_notify() {
        let f = Fixture::new();
        let ctx = context();
        assert_eq!(decide(&f.rules(), &message("!r:x", ME, "hi"), &ctx), Err(Skip::Own));
        let edit = Incoming { is_edit: true, ..message("!r:x", "@alice:x", "hi") };
        assert_eq!(decide(&f.rules(), &edit, &ctx), Err(Skip::Edit));
        let before_start = Incoming { sent_at: ctx.started_at - 1, ..message("!r:x", "@alice:x", "hi") };
        assert_eq!(decide(&f.rules(), &before_start, &ctx), Err(Skip::Old));
        let late = Incoming { sent_at: NOW - TOO_OLD_MS - 1, ..message("!r:x", "@alice:x", "hi") };
        assert_eq!(decide(&f.rules(), &late, &Context { started_at: 0, ..ctx }), Err(Skip::Old));
    }

    #[test]
    fn a_reel_says_who_sent_it() {
        let f = Fixture::new();
        // In a group chat: "<sender> sent a reel".
        let reel = message("!g:x", "@instagram_1:example.com", "https://www.instagram.com/reel/abc/");
        assert_eq!(decide(&f.rules(), &reel, &context()).unwrap().body, "Alice sent a reel");
        // In a DM: "<sender> sent you a reel".
        let mut dm_reel = reel.clone();
        dm_reel.is_dm = true;
        assert_eq!(decide(&f.rules(), &dm_reel, &context()).unwrap().body, "Alice sent you a reel");
        // When describe_message already reduced the reel link (e.g. Markdown link) to "Reel".
        let mut described = message("!g:x", "@instagram_1:example.com", "[https://www.instagram.com/reel/abc/](https://www.instagram.com/reel/abc/?igsh=1)");
        described.text = "Reel".into();
        assert_eq!(decide(&f.rules(), &described, &context()).unwrap().body, "Alice sent a reel");
        // A link with more text after it (which describe_message keeps) still says who sent a reel.
        let commented = message("!g:x", "@instagram_1:example.com", "https://www.instagram.com/share/reel/abc check out the ending");
        assert_eq!(decide(&f.rules(), &commented, &context()).unwrap().body, "Alice sent a reel");
        // An HTML-only reel link (or bridged reel preview image/video) flagged by notifications.rs.
        let mut html_reel = message("!g:x", "@instagram_1:example.com", "shared a reel");
        html_reel.text = "Reel".into();
        html_reel.is_reel = true;
        html_reel.is_dm = true;
        assert_eq!(decide(&f.rules(), &html_reel, &context()).unwrap().body, "Alice sent you a reel");
        // Text before a reel link keeps its text (matching chat list previews).
        let before = message("!g:x", "@instagram_1:example.com", "see https://www.instagram.com/reel/abc/");
        assert_eq!(decide(&f.rules(), &before, &context()).unwrap().body, "Alice: see https://www.instagram.com/reel/abc/");
        // Plain text saying "Reel" isn't a reel link.
        let literal = message("!g:x", "@instagram_1:example.com", "Reel");
        assert_eq!(decide(&f.rules(), &literal, &context()).unwrap().body, "Alice: Reel");
        // A regular photo isn't a reel.
        let mut photo = message("!g:x", "@instagram_1:example.com", "cat.jpg");
        photo.text = "Photo".into();
        assert_eq!(decide(&f.rules(), &photo, &context()).unwrap().body, "Alice: Photo");
    }

    #[test]
    fn an_invite_says_who_invited() {
        let f = Fixture::new();
        let invite = Incoming { is_invite: true, body: None, text: String::new(), ..message("!new:x", "@alice:x", "") };
        let toast = decide(&f.rules(), &invite, &context()).unwrap();
        assert_eq!((toast.kind, toast.body.as_str()), (ToastKind::Invite, "Alice invited you"));
    }

    #[test]
    fn reminders_show_once_when_due_and_not_a_day_late() {
        let mut reminders = Reminders::default();
        let at = |room: &str, at: i64| Reminder::new(room, at, Some("Chat"));
        reminders.reminders.insert(A.into(), at(A, NOW - 1000));
        reminders.reminders.insert(B.into(), at(B, NOW + 1000));
        reminders.reminders.insert(C.into(), at(C, NOW - crate::omnia::reminders::KEEP_MS));
        reminders.reminders.insert(D.into(), at(D, NOW - 5));
        let shown = [reminder_key(&at(D, NOW - 5))].into_iter().collect();
        let due: Vec<&str> = due_reminders(&reminders, &shown, NOW).iter().map(|r| r.room_id.as_str()).collect();
        assert_eq!(due, vec![A]);
    }

    #[test]
    fn a_reminder_toast_names_the_chat_as_omnia_does() {
        let mut f = Fixture::new();
        f.overrides.set_name(A, Some("Mum"));
        let toast = reminder_toast(&f.rules(), B, Some("Mum (WhatsApp)"), false);
        assert_eq!((toast.title.as_str(), toast.body.as_str(), toast.room_id.as_str()), ("Reminder", "Mum", A));
        assert_eq!(reminder_toast(&f.rules(), "!z:x", None, false).body, "A chat");
        // A snooze's toast, like the phone's alarm notification.
        assert_eq!(reminder_toast(&f.rules(), B, None, true).title, "Snoozed chat is back");
    }

    #[test]
    fn reactions_that_cant_notify_are_skipped_before_reading_their_message() {
        let mut f = Fixture::new();
        f.networks.networks.insert("telegram".into(), NotifyLevel::MentionsOnly);
        let context = Context { own_user: ME, now: NOW, started_at: NOW - 60_000, open_room: Some(B) };
        let alice = "@whatsapp_61400000000:example.com";
        let facts = |room: &'static str, sender: &'static str| ReactionFacts { room_id: room, sender, sent_at: NOW - 1000, muted: false };
        let skip = |facts: ReactionFacts<'_>| skip_reaction_early(&f.rules(), &facts, &context);

        // A chat that can notify: the message is read next.
        assert_eq!(skip(facts("!e:example.com", alice)), None);
        assert_eq!(skip(facts(A, ME)), Some(Skip::Own));
        assert_eq!(skip(ReactionFacts { sent_at: NOW - TOO_OLD_MS - 1, ..facts(A, alice) }), Some(Skip::Old));
        assert_eq!(skip(ReactionFacts { sent_at: NOW - 120_000, ..facts(A, alice) }), Some(Skip::Old), "before the session");
        assert_eq!(skip(ReactionFacts { muted: true, ..facts("!e:example.com", alice) }), Some(Skip::Muted));
        // Hidden chat, and a chat in a hidden folder.
        assert_eq!(skip(facts(C, alice)), Some(Skip::Hidden));
        assert_eq!(skip(facts(D, alice)), Some(Skip::Hidden));
        // A reaction is never a mention: a mentions-only network stays quiet.
        assert_eq!(skip(facts("!e:example.com", "@telegram_123:example.com")), Some(Skip::SilencedNetwork));
        // A's merged chat is open (B is its other room).
        assert_eq!(skip(facts(A, alice)), Some(Skip::OpenChat));
    }

}
