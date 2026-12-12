//! Everything the core tells the UI. The Tauri shell emits each one as the `core` event.

use std::sync::Arc;

use serde::Serialize;

use crate::diff::ListDiff;
use crate::omnia::arrange::ChatRow;
use crate::matrix::timeline::TimelineEntry;

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum CoreEvent {
    /// The sync's state: `idle`, `running`, `offline`, `error` or `terminated`. Anything but `running` shows the
    /// offline banner.
    Sync { state: &'static str },
    /// Whether this session is verified: `unknown`, `verified` or `unverified` (asks for the recovery key).
    Verification { state: &'static str },
    /// Verifying this session with another of the user's devices (emoji).
    DeviceVerification { state: crate::matrix::verification::VerifyState },
    /// The chat list as omnia arranges it for the current view: changes to its rows, the pinned chats (circles
    /// above the inbox, sent whole as there are few, but only when they changed: left out, the UI keeps the ones it
    /// has), the unread total (hidden chats left out) and the networks that have chats (for the filters, as bridge
    /// names). Folder rows (in `diffs` and `pinned`) come without their chats; `folder_chats` has the chats of each
    /// folder whose chats changed, by folder id (every folder's after a reset), and the UI puts them back in
    /// (see [`crate::matrix`]'s `chat_list_shown`).
    /// `seq` counts the events (one more each time) and `length` is how many rows the list has after `diffs`, so the
    /// UI can tell it missed an event or applied one to the wrong list, and ask for the list again
    /// ([`crate::Omnia::resend_chat_list`]): diffs applied to the wrong list show chats twice and keep chats that left.
    ChatList {
        seq: u64,
        diffs: Vec<ListDiff<ChatRow>>,
        length: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        pinned: Option<Vec<ChatRow>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        folder_chats: Option<std::collections::BTreeMap<String, Vec<ChatRow>>>,
        unread_total: u64,
        networks: Vec<&'static str>,
    },
    /// The networks' login window: what it shows now (`network` is the bridge name).
    NetworkLogin { network: &'static str, content: crate::omnia::bridge_login::LoginContent },
    /// The login window closed by itself (going back from the only way to log in).
    NetworkLoginClosed { network: &'static str },
    /// Whether the first chat list has arrived, and how many rooms the server has.
    RoomListLoading { loaded: bool, total: Option<u32> },
    /// Changes to the open chat's timeline. `generation` goes up each time a chat is opened, so the UI drops diffs
    /// from a chat it has left.
    Timeline { room_id: String, generation: u64, diffs: Vec<ListDiff<TimelineEntry>> },
    /// Back pagination of the open chat: running, and whether the start of the chat was reached.
    Paginating { room_id: String, generation: u64, running: bool, at_start: bool },
    /// Who is typing in the open chat (names, not the user, not bridge bots).
    Typing { room_id: String, generation: u64, names: Vec<String> },
    /// Who is typing in the chats the list shows (`watch_typing`): names by room, only rooms where someone is.
    ListTyping { typing: std::collections::BTreeMap<String, Vec<String>> },
    /// The open merged chat's rooms that new messages can go to, and the one they go to now (the Send via bar). Sent
    /// when it opens and whenever that room changes; never for a chat of one room.
    SendVia { room_id: String, generation: u64, options: Vec<crate::matrix::merged::SendViaOption>, selected: String, latest_incoming: Option<String> },
    /// What omnia's server found the Telegram bridge dropped from some of the open chat's messages (album, bot
    /// buttons, reaction counts, link), by event id. Batches add to what the UI has; `generation` as for `Timeline`.
    TelegramExtras { room_id: String, generation: u64, messages: std::collections::HashMap<String, crate::omnia::telegram_extras::MessageExtras> },
    /// The open Telegram post's comments changed, when they're read from its bridged discussion group's Matrix room
    /// (`Comments::live`; see `Omnia::open_telegram_comments`). `room_id` and `event_id` are the channel post's.
    TelegramComments { room_id: String, event_id: String, comments: crate::omnia::telegram_extras::Comments },
    /// One of omnia's synced settings changed (or is being sent after the UI asked for everything). `name` is the
    /// account data type without its prefix (`hidden`, `folders`, ...); `value` is its parsed form.
    AccountData { name: String, value: serde_json::Value },
    /// This computer's colours and chat style changed (here, or taken from another device's newer ones).
    Appearance { appearance: crate::omnia::appearance::Appearance },
    /// Changes to the open thread's timeline (the thread pane), like [`CoreEvent::Timeline`] but with the thread's own
    /// generation, which commands that take a generation accept too.
    Thread { room_id: String, root_event_id: String, generation: u64, diffs: Vec<ListDiff<TimelineEntry>> },
    /// NSFW mode (Element's "show media in timeline" set to off) is on or off, here or on another device.
    Nsfw { on: bool },
    /// Every scheduled (send later) message, soonest first, whenever the list changes: the server's (from any device)
    /// and the app's own. The ones without a `delayId` are kept by the app, so they send only while it runs.
    SendLater { scheduled: Vec<crate::omnia::send_later::Scheduled> },
    /// A desktop notification to show (a message, an invite or a reminder). The shell turns it into a toast; it
    /// isn't sent to the window.
    Notify { toast: crate::omnia::notification_rules::Toast },
    /// The chat's toasts can go: it was opened or read. `room_id` is the chat's notification room.
    ClearNotifications { room_id: String },
    /// A call on the user's other phone (through the device relay): a toast to show or take down. Not sent to the window.
    RelayCall { call: crate::omnia::relay::CallToast },
    /// Text copied on another of the user's devices, to offer with a Copy button. Not sent to the window.
    RelayClipboard { offer: crate::omnia::relay::ClipboardOffer },
    /// The session ended (signed out here or elsewhere); the UI goes back to sign-in.
    SignedOut,
}

/// Where the core sends its events.
pub type Sink = Arc<dyn Fn(CoreEvent) + Send + Sync>;
