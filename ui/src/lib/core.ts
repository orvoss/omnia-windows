// The core's commands (app/src/commands.rs) and events (core/src/events.rs). Nothing Matrix-related runs here.

import { invoke } from "@tauri-apps/api/core";
import type { Appearance, Theme } from "./appearance";
import type { LibraryTheme, VsCodeTheme } from "./vscode-theme";
import type { GeminiKeyCheck, TranslateAnswer, TranslationChange, TranslationInfo } from "./translation";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { SearchPage } from "./search";
import type { ListDiff } from "./diff";
import type { PressAnswer, TgComments, TgExtras, TgLinkedChat, TgTop } from "./telegram";
import type { ScheduledMessage } from "./sendLater";
import type { LoginContent, LoginEvent } from "./networkLogin";
import type { GifPage, GifStatus } from "./gifs";



export type Preview = { sender: string; own: boolean; text: string };

/** A network as its bridge name, the string account data uses. */
export type Network = "whatsapp" | "signal" | "telegram" | "gmessages" | "instagram" | "meta" | "discord" | "linkedin";

/** One row of the chat list as omnia arranges it (core/src/omnia/arrange.rs): a chat or a folder. */
export type ChatRow = {
  /** The row's key: the (main) room id, or `omnia_folder_<folder id>`. */
  id: string;
  /** The room it opens: a merged chat's main room, a folder's latest chat. */
  roomId: string;
  mergedRoomIds: string[];
  name: string;
  /** An mxc:// URL. */
  avatar: string | null;
  network: Network | null;
  mergedNetworks: Network[];
  isDm: boolean;
  invited: boolean;
  pinned: boolean;
  lowPriority: boolean;
  muted: boolean;
  unread: number;
  mentions: number;
  notifications: number;
  markedUnread: boolean;
  preview: Preview | null;
  /** Latest message's time, ms since the epoch. */
  latestMessage: number | null;
  archived: boolean;
  reminderAt: number | null;
  /** Snoozed and not back yet: the chat is hidden everywhere but Reminders until `reminderAt` (or a new message). */
  snoozed: boolean;
  /** A folder row: its chats (in list order), to show it opened in place. The core sends them apart from the row
   * (`folderChats` of the `chatList` event, see lib/chatListWire.ts); the session puts them back. */
  folder: { id: string; chatCount: number; chats: ChatRow[] } | null;
  /** The verification code the latest message is, if it is one: the row offers to copy it. */
  code: string | null;
  /** In the People view: the person this row stands for, with their chats on every network. */
  person?: Contact | null;
};

/** A chat list row as the `chatList` event carries it: a folder row's chats are left out (they come in the event's
 * `folderChats`, only when they changed). Rows with their chats (the mock's) are taken as they are. */
export type WireChatRow = Omit<ChatRow, "folder"> & { folder: { id: string; chatCount: number; chats?: ChatRow[] } | null };

/** One of a person's chats (core/src/omnia/people.rs `PersonChat`); a merged chat counts once, with all its rooms. */
export type ContactChat = {
  roomId: string;
  networks: Network[];
  name: string;
  roomIds: string[];
  /** Their number as written: the chat's name when that is one, else a WhatsApp ghost's. */
  phone: string | null;
  latestMessage: number | null;
};

/** A person in People, a unified contact (core/src/omnia/people.rs `Person`): their chats, newest first. */
export type Contact = { chats: ContactChat[]; contactName: string | null };

/** The filter chips above the list; a chat has to match every one that is on. */
export type ListFilter = "unread" | "people" | "groups" | "favourites";

/** How a network's connection is doing (core/src/omnia/status.rs `LinkState`). */
export type LinkState = "connected" | "reconnecting" | "needsLogin" | "error" | "notLoggedIn" | "bridgeDown" | "quiet" | "phoneNeeded" | "unknown";

export type NetworkHealth = {
  state: LinkState;
  message: string | null;
  account: string | null;
  since: number | null;
  lastMessageAt: number | null;
  usualGapMs: number | null;
};

/** The synced `status` as the core parsed it: each network's health and when the server last checked. */
export type ServerStatus = { networks: Partial<Record<Network, NetworkHealth>>; checkedAt: number | null };

/** One logged-in account on a bridged network (`core/src/omnia/bridge_login.rs` `BridgeAccount`). */
export type BridgeAccount = {
  id: string;
  name: string;
  detail: string | null;
  state: LinkState;
  message: string | null;
};

export type View = "inbox" | "archive" | "reminders" | "sendLater" | "requests" | "lowPriority" | "hidden" | "codes" | "people";

/** A change to omnia's synced settings (core/src/matrix/omnia_data.rs `SettingsChange`). */
export type SettingsChange =
  | { type: "archive"; room: string; archived: boolean }
  | { type: "hide"; rooms: string[]; hidden: boolean }
  /** Merges all these rooms into the first one's chat, in one write (Find chats to merge). */
  | { type: "mergeAll"; rooms: string[] }
  | { type: "hideFolder"; folder: string; hidden: boolean }
  | { type: "createFolder"; name: string; rooms: string[] }
  | { type: "addToFolder"; folder: string; rooms: string[] }
  | { type: "removeFromFolder"; rooms: string[] }
  | { type: "renameFolder"; folder: string; name: string }
  | { type: "pinFolder"; folder: string; pinned: boolean }
  | { type: "muteFolder"; folder: string; muted: boolean }
  | { type: "deleteFolder"; folder: string }
  | { type: "merge"; room: string; other: string }
  | { type: "unmerge"; room: string }
  | { type: "takeOut"; room: string }
  | { type: "setChatName"; room: string; name: string | null }
  /** People: names the person whose chats are `rooms` (null or blank goes back to their newest chat's name). */
  | { type: "setContactName"; rooms: string[]; name: string | null }
  /** People, "Add a chat": `otherRooms` are the same person as `rooms`. */
  | { type: "linkContact"; rooms: string[]; otherRooms: string[] }
  /** People, "Not this person": the chat `rooms` is a different person from `otherRooms`. */
  | { type: "separateContact"; rooms: string[]; otherRooms: string[] }
  | { type: "setChatPhoto"; room: string; mxcUrl: string | null }
  | { type: "resetChat"; room: string }
  | { type: "setChatTheme"; room: string; color: string | null; wallpaper: string | null; dim?: number | null }
  /** A reminder, or with `snooze` a snooze (the chat is hidden until `at`); `at: null` clears it. */
  | { type: "setReminder"; room: string; name: string | null; at: number | null; snooze?: boolean }
  /** The same for several chats (a selection's), in one write. */
  | { type: "setReminders"; chats: { room: string; name: string | null }[]; at: number | null; snooze?: boolean }
  /** Archives or brings back several chats (a selection's), in one write. */
  | { type: "archiveAll"; rooms: string[]; archived: boolean }
  | { type: "setNetworkNotifications"; network: Network; level: "all" | "mentionsOnly" | "off" }
  | { type: "setFavouriteReactions"; favourites: string[] }
  | { type: "reportAd"; text: string | null; links: string[]; eventId: string | null }
  | { type: "removeReportedAd"; at: number; text: string }
  | { type: "notAnAd"; eventId: string }
  | { type: "setHideMarkedAds"; hide: boolean }
  | { type: "setPlayback"; volume: number; muted: boolean }
  /** Syncs the rail / phone bottom bar views and order (`<namespace>.bottom_bar`). */
  | { type: "setBottomBar"; views: string[] }
  /** Adds imported colour themes to the synced list (ACCOUNT_DATA.md `themes`), each replacing one of its name. */
  | { type: "addThemes"; themes: VsCodeTheme[] }
  | { type: "removeTheme"; name: string };

/** How long the chat menu's Mute lasts (core/src/omnia/muted_until.rs `MuteDuration`). */
export type MuteDuration = "oneHour" | "eightHours" | "oneWeek" | "always";

/** The synced ad blocking settings (core/src/omnia/reported_ads.rs `AdSettings`), oldest first. */
export type AdSettings = { reported: ReportedAd[]; notAds: string[]; hideMarked: boolean };
export type ReportedAd = { text: string; links: string[]; eventId: string | null; at: number };

/** Why a message was hidden as an ad (core/src/omnia/reported_ads.rs `AdReason`). */
export type AdReason =
  | { type: "marked"; marker: string }
  | { type: "reported" }
  | { type: "likeReported" }
  | { type: "reportedLink"; link: string };

/** An ad hidden from a chat since omnia started (Settings' "Recently hidden"). */
export type HiddenAd = { eventId: string; sender: string; text: string; reason: AdReason; hiddenAt: number };

/** Verifying this session with another device (core/src/matrix/verification.rs `VerifyState`). */
export type VerifyState =
  | { type: "incoming"; device: string }
  | { type: "waiting" }
  | { type: "starting" }
  | { type: "emojis"; emojis: [string, string][] }
  | { type: "confirmed" }
  | { type: "done" }
  | { type: "cancelled"; reason: string };

/** One of the account's sessions (core/src/matrix/account.rs `Session`). */
export type Session = {
  deviceId: string;
  name: string | null;
  lastSeenAt: number | null;
  lastSeenIp: string | null;
  current: boolean;
  verified: boolean | null;
};

/** A Matrix space the user is in, and what's in one (core/src/matrix/spaces.rs). */
export type Space = { roomId: string; name: string; avatar: string | null };
export type SpaceChild = { roomId: string; name: string; topic: string | null; avatar: string | null; members: number; isSpace: boolean; joined: boolean };

/** Someone to start a chat with (core/src/matrix/details.rs `Person`). */
export type FoundPerson = { userId: string; name: string | null; avatar: string | null };

/** A person on a network, as the bridge gives them (core/src/omnia/new_chat.rs `BridgeContact`). */
export type BridgeContact = {
  id: string | null;
  name: string | null;
  avatarUrl: string | null;
  identifiers: string[];
  mxid: string | null;
  dmRoomMxid: string | null;
};

/** A network a chat with someone new can be started on; `phone`: it takes a phone number. */
export type NewChatNetwork = { network: Network; phone: boolean };

/** Someone the user blocked (Matrix's ignored users). */
export type BlockedUser = { userId: string; name: string | null };

/** What "Report as ad" offers for a message (core/src/matrix/chat.rs `AdReport`). */
export type AdReport = { text: string | null; links: string[]; eventId: string | null };

/** A toast's sound (os/src/lib.rs `Sound`): Windows' own toast sounds, or none. */
export type Sound = "default" | "im" | "mail" | "reminder" | "sms" | "none";

/** This computer's settings (app/src/desktop.rs), not synced. */
export type DesktopSettings = {
  notifications: boolean;
  messagePreviews: boolean;
  closeToTray: boolean;
  /** The unread count on the taskbar button. */
  taskbarCount: boolean;
  /** macOS: the unread count beside the menu bar icon. */
  menuBarCount: boolean;
  /** Clipboard sync: copied text, images, and files go to other devices, and theirs arrive here (off by default). */
  clipboardSync: boolean;
  /** Share clipboard changes from this computer to other devices (on by default when Clipboard sync is enabled). */
  clipboardSend: boolean;
  /** Receive clipboard changes from other devices on this computer (on by default when Clipboard sync is enabled). */
  clipboardReceive: boolean;
  /** Automatically write incoming clipboard text, images, and files onto this computer's clipboard (on by default). */
  clipboardAutoCopy: boolean;
  /** Legacy combined toggle kept for compatibility. */
  clipboardMedia: boolean;
  /** Sync copied images alongside text (on by default). */
  clipboardImages: boolean;
  /** Sync copied files and zipped folders/multi-file bundles alongside text (on by default). */
  clipboardFiles: boolean;
  /** Per-device max binary clipboard item size in MB (1–20, default 20). */
  clipboardMaxMb: number;
  /** Optional custom folder for saved clipboard files/images (`null` = system Downloads). */
  clipboardDownloadDir: string | null;
  /** Calls ringing on the user's other phone show here. */
  callRelay: boolean;
  /** A preview card under messages with a link (on by default). */
  linkPreviews: boolean;
  startWithComputer: boolean;
  /** False in development runs, which mustn't start with the computer. */
  canStartWithComputer: boolean;
  /** By bridge name, `matrix` (other chats) or `reminders`; missing means the default sound. */
  sounds: Record<string, Sound>;
  /** Whether the tray icon could be made (Linux needs libayatana-appindicator). */
  hasTray: boolean;
  theme: Theme;
  /** The window has Windows 11's Mica backdrop. */
  mica: boolean;
  /** The window has macOS's sidebar vibrancy (`NSVisualEffectView`) behind the rail. */
  vibrancy?: boolean;
};

export type RecentClipboardKind = "text" | "image" | "file";

export type RecentClipboardItem = {
  id: number;
  kind: RecentClipboardKind;
  preview: string;
  deviceName: string | null;
  receivedAt: number;
  mime: string | null;
  fileName: string | null;
  size: number | null;
  sha256: string | null;
};

export type ClipboardActivity = {
  label: string;
  at: number;
  deviceName: string | null;
};

export type ClipboardErrorInfo = {
  message: string;
  at: number;
};

export type ClipboardSyncStatus = {
  state: "off" | "paused" | "active" | "error";
  summary: string;
  lastSent: ClipboardActivity | null;
  lastReceived: ClipboardActivity | null;
  lastError: ClipboardErrorInfo | null;
  recent: RecentClipboardItem[];
};

export type DesktopChange =
  | {
      type:
        | "notifications"
        | "messagePreviews"
        | "closeToTray"
        | "taskbarCount"
        | "menuBarCount"
        | "clipboardSync"
        | "clipboardSend"
        | "clipboardReceive"
        | "clipboardAutoCopy"
        | "clipboardMedia"
        | "clipboardImages"
        | "clipboardFiles"
        | "callRelay"
        | "linkPreviews"
        | "startWithComputer";
      on: boolean;
    }
  | { type: "clipboardMaxMb"; mb: number }
  | { type: "clipboardDownloadDir"; path: string | null }
  | { type: "sound"; key: string; sound: Sound }
  | { type: "theme"; theme: Theme };

/** A message's file, served by the `omnia-media` protocol (lib/media.ts `fileUrl`). */
export type MediaRef = { key: string; encrypted: boolean; mime: string | null; size: number | null };

/** What a message shows (core/src/matrix/timeline.rs `Content`). `html` is already sanitised by the core. */
export type Content =
  | { type: "text" | "emote" | "notice"; body: string; html: string | null }
  | { type: "image"; media: MediaRef; thumbnail: MediaRef | null; width: number | null; height: number | null; caption: string | null; captionHtml: string | null; filename: string }
  | { type: "video"; media: MediaRef; thumbnail: MediaRef | null; width: number | null; height: number | null; durationMs: number | null; caption: string | null; captionHtml: string | null; filename: string }
  | { type: "audio"; media: MediaRef; durationMs: number | null; voice: boolean; waveform: number[]; caption: string | null; filename: string }
  | { type: "file"; media: MediaRef; caption: string | null; captionHtml: string | null; filename: string }
  | { type: "sticker"; media: MediaRef | null; body: string; width: number | null; height: number | null }
  | { type: "location"; body: string; geoUri: string }
  | { type: "poll"; question: string; disclosed: boolean; maxSelections: number; answers: PollAnswer[]; ended: boolean; totalVotes: number }
  | { type: "deleted" }
  | { type: "undecryptable" }
  | { type: "info"; text: string }
  | { type: "unsupported"; text: string }
  /** Photos and videos sent together, joined by the UI (lib/albums.ts); never sent by the core. */
  | { type: "album"; items: EventEntry[]; caption: string | null; captionHtml: string | null };

export type PollAnswer = { id: string; text: string; votes: number; own: boolean };
export type ReplyTo = { eventId: string; senderName: string | null; text: string | null; own: boolean };
export type Reaction = { key: string; count: number; own: boolean; senders: string[] };
export type Person = { userId: string; name: string; avatar: string | null };

export type EventEntry = {
  kind: "event";
  id: string;
  eventId: string | null;
  sender: string;
  senderName: string;
  senderAvatar: string | null;
  own: boolean;
  timestamp: number;
  content: Content;
  /** One line of text for the message. */
  summary: string;
  replyTo: ReplyTo | null;
  reactions: Reaction[];
  /** The newest reaction (who, which emoji, when in ms), for its animation. */
  newestReaction?: { key: string; sender: string; timestamp: number } | null;
  /** The bridge's link previews (`com.beeper.linkpreviews`): null when it sent none (the first link is asked of the
   * server), an empty list when it chose no preview. */
  linkPreviews?: LinkPreview[] | null;
  /** The link of a text message to preview when its bridge sent none (not a matrix.to or reel link). */
  linkPreviewUrl?: string | null;
  threadReplies: number;
  inThread: boolean;
  edited: boolean;
  sendState: "sending" | "failed" | "sent" | null;
  readBy: Person[];
  /** Own messages: "delivered" once the bridge handed it (or a later one) to its network, "failed" when the bridge
   * said it couldn't. Only with omnia-server's `omnia delivery-status-setup`. */
  delivery?: "delivered" | "failed" | null;
  /** The room the message is in; always set in a live timeline. */
  roomId: string | null;
  /** In a merged chat only: the network of the message's room. */
  network: Network | null;
  highlighted: boolean;
  onlyEmoji: boolean;
  /** Deleted, and drawn from the copy omnia kept: dimmed, "Deleted" by the time, no reactions. */
  deleted: boolean;
  /** A shared Instagram or Facebook reel (a photo or video captioned with its link). */
  reel: Reel | null;
  /** A Messenger or Instagram call (a notice from omnia-server's patched Meta bridges): drawn as a call card. */
  call: CallLog | null;
  /** The SDK's warning about who really sent it, when omnia keeps one (core/src/omnia/imported_history.rs). */
  shield: MessageShield | null;
};

/** core/src/omnia/call_logs.rs. `callBack`: where Call back opens the chat (omnia can't place Meta's calls). */
export type CallLog = {
  video: boolean;
  missed: boolean;
  group: boolean;
  ongoing: boolean;
  title: string;
  subtitle: string;
  callBack: string;
  /** The user made the call: the card says Call again, not Call back. */
  own: boolean;
};

/** `unresolved`: only the preview came; `core.resolveReel` asks the bridge for the video. */
export type Reel = { url: string; unresolved: boolean; hideCaption: boolean };
export type MessageShield = {
  red: boolean;
  code: "sentInClear" | "unknownDevice" | "unsignedDevice" | "unverifiedIdentity" | "authenticityNotGuaranteed" | "verificationViolation" | "mismatchedSender";
};

/** Where a matrix.to or matrix: link leads (core/src/matrix/links.rs). */
export type LinkTarget =
  | { kind: "room"; roomId: string; eventId: string | null; joined: boolean }
  | { kind: "user"; userId: string }
  | { kind: "other" };

/** A web page's preview, from omnia's server. `image` is an mxc:// URL. */
export type LinkPreview = {
  url: string;
  title: string | null;
  description: string | null;
  siteName: string | null;
  image: string | null;
  imageWidth: number | null;
  imageHeight: number | null;
  /** A bridge's preview image (maybe encrypted), loaded like a message's file; a server preview's is `image`. */
  imageMedia?: MediaRef | null;
};

/** Someone picked from the composer's `@` list (core/src/matrix/composer.rs `Mention`). */
export type ComposerMention = { userId: string; name: string };
/** The mentions of a message being sent or edited: the picked people, and `@room` if meant (and allowed). */
export type ComposerMentions = { users: ComposerMention[]; room: boolean };

/** A member of the open chat who can be mentioned (core/src/matrix/composer.rs `MemberRow`). */
export type ChatMember = { userId: string; name: string; avatar: string | null };
export type RoomMembers = { members: ChatMember[]; canMentionRoom: boolean };

/** What the composer needs about the open chat: its network and the network's features (room_features.rs
 * `ChatFeatures`, of which the composer reads the text length limit). */
export type ComposerInfo = {
  /** `textingProtocol`: a Google Messages chat's RCS or SMS, for the composer's hint. */
  features: ({ maxTextLength: number | null; textingProtocol?: "rcs" | "sms" | null } & Record<string, unknown>) | null;
  network: Network | null;
  networkName: string | null;
};

/** A recorded voice message. `waveform` has about 100 values between 0 and 1. */
export type VoiceRecording = { bytes: Uint8Array; mime: string; durationMs: number; waveform: number[] };

/** What can be done to a message now (core/src/matrix/chat.rs `MessageActions`). */
export type MessageActions = {
  reply: boolean;
  thread: boolean;
  edit: boolean;
  remove: boolean;
  react: boolean;
  allowedReactions: string[] | null;
  copy: boolean;
  copyLink: boolean;
  endPoll: boolean;
  retry: boolean;
  cancel: boolean;
  viewSource: boolean;
  /** The user may pin it (it isn't pinned), or unpin it (it is). */
  pin: boolean;
  unpin: boolean;
  forward: boolean;
  report: boolean;
  /** "Report as ad": a bridged person's message, not a bridge bot's or the user's own. */
  reportAd: boolean;
};

export type TimelineEntry =
  | EventEntry
  /** A new day (its first message's time), or with `timeGap` just a time: a message an hour or more after the last. */
  | { kind: "dayDivider"; id: string; timestamp: number; timeGap?: boolean }
  | { kind: "readMarker"; id: string }
  | { kind: "timelineStart"; id: string };

/** A room a merged chat can send to (core `sendVia` event): its network, else the room's name. */
export type SendViaOption = { roomId: string; network: Network | null; name: string };

/** The rooms of a merged chat for the merge picker: the chat's own, likely matches, and every other chat. */
export type MergeCandidates = { rooms: ChatRow[]; suggestions: ChatRow[]; others: ChatRow[] };

/** Chats that look like one person, each on its own network (core/src/omnia/merge_review.rs). `key` is what "Not the same" keeps. */
export type MergeGroup = { key: string; chats: ReviewChat[] };
/** A chat in a group: one room, or a merged chat (`roomIds`, main room first, shown as `room`). */
export type ReviewChat = { room: ChatRow; roomIds: string[]; networks: Network[]; latestMessage: number | null };

export type SyncState = "idle" | "running" | "offline" | "error" | "terminated";
export type Verification = "unknown" | "verified" | "unverified";

export type CoreEvent =
  | { type: "sync"; state: SyncState }
  | { type: "verification"; state: Verification }
  | { type: "deviceVerification"; state: VerifyState }
  | {
      type: "chatList";
      /** One more each event: a gap means one was missed. */
      seq: number;
      diffs: ListDiff<WireChatRow>[];
      /** How many rows the list has after `diffs`. */
      length: number;
      /** The pinned chats, whole; left out when they haven't changed (keep the ones you have). */
      pinned?: WireChatRow[];
      /** The chats of each folder whose chats changed, by folder id (every folder's with a reset); left out when none did. */
      folderChats?: Record<string, ChatRow[]>;
      unreadTotal: number;
      networks: Network[];
    }
  | { type: "accountData"; name: string; value: unknown }
  | { type: "appearance"; appearance: Appearance }
  | { type: "roomListLoading"; loaded: boolean; total: number | null }
  | { type: "timeline"; roomId: string; generation: number; diffs: ListDiff<TimelineEntry>[] }
  | { type: "paginating"; roomId: string; generation: number; running: boolean; atStart: boolean }
  | { type: "typing"; roomId: string; generation: number; names: string[] }
  /** Who is typing in the chats the list shows (`watchTyping`), by room. */
  | { type: "listTyping"; typing: Record<string, string[]> }
  | { type: "sendVia"; roomId: string; generation: number; options: SendViaOption[]; selected: string; latestIncoming: string | null }
  | { type: "thread"; roomId: string; rootEventId: string; generation: number; diffs: ListDiff<TimelineEntry>[] }
  | { type: "nsfw"; on: boolean }
  | { type: "sendLater"; scheduled: ScheduledMessage[] }
  | { type: "telegramExtras"; roomId: string; generation: number; messages: Record<string, TgExtras> }
  /** The open post's comments changed (they're `live`: read from the bridged discussion group's Matrix room). */
  | { type: "telegramComments"; roomId: string; eventId: string; comments: TgComments }
  | { type: "networkLogin"; network: Network; content: LoginContent }
  | { type: "networkLoginClosed"; network: Network }
  | { type: "signedOut" };

/** The details pane's facts about a room (core/src/matrix/details.rs `RoomDetails`). */
export type RoomDetails = {
  roomId: string;
  /** The room's own name, not omnia's override. */
  roomName: string | null;
  topic: string | null;
  avatar: string | null;
  /** The people in the room: the bridge bot isn't one. */
  memberCount: number;
  encrypted: boolean;
  /** Who a bridged DM is with on its network where that means something (a WhatsApp phone number). */
  identifier: string | null;
  /** Where the room's chat opens in its network's app (its page in the browser). */
  openIn: OpenInApp | null;
  notifications: NotificationMode;
  canSetName: boolean;
  canSetTopic: boolean;
  canSetAvatar: boolean;
  canPin: boolean;
};
/** core/src/omnia/chat_info.rs `OpenInApp`. */
export type OpenInApp = { network: Network; link: string };
export type NotificationMode = "default" | "all" | "mentions" | "mute";
export type MemberInfo = {
  userId: string;
  name: string;
  avatar: string | null;
  role: "admin" | "moderator" | "member";
  powerLevel: number;
  bridgeBot: boolean;
  invited: boolean;
};
/** `roomId` is the message's room: in a merged chat, one of its rooms. */
export type PinnedMessage = { roomId: string; eventId: string; sender: string; senderName: string; text: string; timestamp: number };
export type ThreadSummary = {
  /** The thread's room: in a merged chat, one of its rooms. */
  roomId: string;
  rootEventId: string;
  sender: string;
  senderName: string;
  text: string;
  timestamp: number;
  replies: number;
  latest: { senderName: string; text: string; timestamp: number } | null;
};

export type { ScheduledMessage };

import type { StoryPerson } from "./stories";

/** core/src/matrix/notification_defaults.rs. */
export type DefaultMode = "all" | "mentions" | "mute";
export type NotificationDefaults = { oneToOne: DefaultMode; group: DefaultMode; muted: { roomId: string; name: string }[] };

/** core/src/matrix/profile.rs `MyProfile`. */
export type MyProfile = { displayName: string | null; avatar: string | null };

export type AppInfo = { version: string; source: string; homeserver: string };
export type UpdateInfo = { version: string; notes: string | null };

/** core/src/theme_marketplace.rs. */
export type MarketplaceTheme = {
  id: string;
  namespace: string;
  name: string;
  displayName: string;
  description: string;
  version: string;
  downloads: number;
  verified: boolean;
  iconUrl: string | null;
  downloadUrl: string;
  pageUrl: string;
};

export type MarketplacePage = {
  themes: MarketplaceTheme[];
  total: number;
  nextOffset: number;
  hasMore: boolean;
};

const realCore = {
  appInfo: () => invoke<AppInfo>("app_info"),
  /** The last day's WhatsApp statuses, by person. */
  whatsappStories: () => invoke<StoryPerson[]>("whatsapp_stories"),
  /** What one-to-one and group chats notify for by default, and the chats muted by hand. */
  notificationDefaults: () => invoke<NotificationDefaults>("notification_defaults"),
  /** Sets the default for one-to-one (or group) chats. */
  setDefaultNotificationMode: (oneToOne: boolean, mode: DefaultMode) => invoke<void>("set_default_notification_mode", { oneToOne, mode }),
  /** The signed-in user's name and picture. */
  myProfile: () => invoke<MyProfile>("my_profile"),
  /** Makes the picture the user's own; resolves with its mxc:// URL. */
  setMyAvatar: (bytes: Uint8Array) => invoke<string>("set_my_avatar", bytes),
  restoreSession: () => invoke<string | null>("restore_session"),
  login: (user: string, password: string, homeserver?: string) => invoke<string>("login", { homeserver, user, password }),
  logout: () => invoke<void>("logout"),
  recover: (key: string) => invoke<void>("recover", { key }),
  resendState: () => invoke<void>("resend_state"),
  resendChatList: (reason: string) => invoke<void>("resend_chat_list", { reason }),
  setChatListView: (view: View, network: Network | null, filters: ListFilter[], folder: string | null) =>
    invoke<void>("set_chat_list_view", { view, network, filters, folder }),
  changeSettings: (change: SettingsChange) => invoke<void>("change_settings", { change }),
  setPinned: (rooms: string[], pinned: boolean) => invoke<void>("set_pinned", { rooms, pinned }),
  setLowPriority: (rooms: string[], lowPriority: boolean) => invoke<void>("set_low_priority", { rooms, lowPriority }),
  setRead: (rooms: string[], read: boolean) => invoke<void>("set_read", { rooms, read }),
  /** Mutes (for `duration`, else for good) or unmutes a chat; a timed mute's end is kept in `muted_until`. */
  setMuted: (rooms: string[], muted: boolean, duration?: MuteDuration) => invoke<void>("set_muted", { rooms, muted, duration: duration ?? null }),
  /** Reports a plain Matrix chat to the server's admins. */
  reportChat: (room: string, reason: string | null) => invoke<void>("report_chat", { room, reason }),
  leave: (rooms: string[]) => invoke<void>("leave", { rooms }),
  join: (roomId: string) => invoke<void>("join", { roomId }),
  /** Uploads a picture to omnia's server (no chat sees it) and returns its mxc:// URL. */
  uploadPicture: (bytes: Uint8Array) => invoke<string>("upload_picture", bytes),
  /** Schedules a message for a chat at `at` (ms), as a reply to an event if given. The list comes as a `sendLater` event. */
  scheduleMessage: (roomId: string, body: string, at: number, replyTo: string | null = null) =>
    invoke<void>("schedule_message", { roomId, body, at, replyTo }),
  cancelScheduled: (id: string) => invoke<void>("cancel_scheduled", { id }),
  sendScheduledNow: (id: string) => invoke<void>("send_scheduled_now", { id }),
  /** Reads the server's scheduled messages again (they may have changed from the phone). */
  refreshScheduled: () => invoke<void>("refresh_scheduled"),
  /** Every chat that isn't hidden or an invite, newest first, for pickers. */
  everyChat: () => invoke<ChatRow[]>("every_chat"),
  /** The person whose chats include `room` (the chat header's network tabs), or null if it isn't a person's chat. */
  personOf: (room: string) => invoke<Contact | null>("person_of", { room }),
  /** The chats whose name (omnia's too) has `query` in it, newest first; hidden chats aren't found. */
  searchChats: (query: string) => invoke<ChatRow[]>("search_chats", { query }),
  /** Starts a message search in `rooms` (every chat if null) and gives its first page. */
  searchMessages: (query: string, rooms: string[] | null) => invoke<SearchPage>("search_messages", { query, rooms }),
  searchMore: (search: number) => invoke<SearchPage>("search_more", { search }),
  loginNetworks: () => invoke<string[]>("login_networks"),
  refreshLoginNetworks: () => invoke<string[]>("refresh_login_networks"),
  /** Live logged-in accounts on a bridged network (`v3/whoami`, or `v1/ping` for Discord). */
  networkAccounts: (network: Network) => invoke<BridgeAccount[]>("network_accounts", { network }),
  /** Logs out of a network through its bridge's provisioning API (every account on it). */
  logOutOfNetwork: (network: Network) => invoke<void>("log_out_of_network", { network }),
  /** Logs out of one specific account on a network through its bridge's provisioning API. */
  logOutOfAccount: (network: Network, loginId: string) => invoke<void>("log_out_of_account", { network, loginId }),
  openNetworkLogin: (network: Network) => invoke<void>("open_network_login", { network }),
  networkLoginEvent: (event: LoginEvent) => invoke<void>("network_login_event", { event }),
  closeNetworkLogin: () => invoke<void>("close_network_login"),
  openBridgeChat: (network: Network, login: boolean) => invoke<string>("open_bridge_chat", { network, login }),
  qrSvg: (data: string) => invoke<string>("qr_svg", { data }),
  /** Opens the website sign-in window: a cookies step of the login window, Discord's website, or Google Messages' Google sign-in. */
  openLoginWeb: (kind: WebLoginKind) => invoke<void>("open_login_web", { kind }),
  /** Sends what the cookies step's window collected (Done). */
  loginWebDone: () => invoke<void>("login_web_done"),
  closeLoginWeb: () => invoke<void>("close_login_web"),
  openRoom: (roomId: string) => invoke<number>("open_room", { roomId }),
  /** Opens a chat at one of its messages (a focused timeline that gets no new messages). */
  openRoomAt: (roomId: string, eventId: string) => invoke<number>("open_room_at", { roomId, eventId }),
  /** Loads newer messages of a chat opened at a message; true when the newest was reached. */
  paginateForward: (generation: number) => invoke<boolean>("paginate_forward", { generation }),
  resolveReel: (generation: number, id: string) => invoke<void>("resolve_reel", { generation, id }),
  resolveLink: (url: string) => invoke<LinkTarget>("resolve_link", { url }),
  linkPreview: (url: string) => invoke<LinkPreview | null>("link_preview", { url }),
  forwardMessage: (generation: number, id: string, rooms: string[]) => invoke<void>("forward_message", { generation, id, rooms }),
  reportMessage: (generation: number, id: string, reason: string | null) => invoke<void>("report_message", { generation, id, reason }),
  closeRoom: (generation: number) => invoke<void>("close_room", { generation }),
  paginateBack: (generation: number) => invoke<void>("paginate_back", { generation }),
  /** Sends a message; with `translateTo` (the chat's outgoing translation) it's translated into that language first. */
  sendText: (generation: number, body: string, replyTo: string | null = null, mentions: ComposerMentions | null = null, translateTo: string | null = null) =>
    invoke<void>("send_text", { generation, body, replyTo, mentions, translateTo }),
  translationInfo: () => invoke<TranslationInfo>("translation_info"),
  changeTranslation: (change: TranslationChange) => invoke<TranslationInfo>("change_translation", { change }),
  /** Tries a Gemini key (the saved one when `key` is blank) with one short translation. */
  checkGeminiKey: (key: string) => invoke<GeminiKeyCheck>("check_gemini_key", { key }),
  /** Translates texts into `target` (the reader's language when null). Never fails for a text it can't translate. */
  translate: (texts: string[], target: string | null) => invoke<TranslateAnswer>("translate", { texts, target }),
  /** The language most of the texts are in, or null. */
  detectLanguage: (texts: string[]) => invoke<string | null>("detect_language", { texts }),
  /** The open chat's members for the composer's `@` list (no bridge bots, not the user). */
  roomMembers: (generation: number) => invoke<RoomMembers>("room_members", { generation }),
  /** Picks the room of the open merged chat that new messages go to; the core answers with a `sendVia` event. */
  selectSendRoom: (generation: number, roomId: string) => invoke<void>("select_send_room", { generation, roomId }),
  /** The merge picker's lists for the chat of `room`, filtered by `query` (name contains, any case). */
  mergeCandidates: (room: string, query: string) => invoke<MergeCandidates>("merge_candidates", { room, query }),
  /** "Find chats to merge": the groups of chats that look like one person, without the `skipped` ones. */
  mergeReview: (skipped: string[]) => invoke<MergeGroup[]>("merge_review", { skipped }),
  /** The room messages go to (the picked one in a merged chat): its network and features, for the text length warning. */
  composerInfo: (generation: number) => invoke<ComposerInfo>("composer_info", { generation }),
  /** Sends a recorded voice message, as a reply (an event id) if given. */
  sendVoice: (generation: number, voice: VoiceRecording, replyTo: string | null = null) =>
    invoke<void>("send_voice", voice.bytes, {
      headers: {
        "x-omnia-generation": String(generation),
        "x-omnia-mime": encodeURIComponent(voice.mime),
        "x-omnia-duration": String(Math.round(voice.durationMs)),
        "x-omnia-waveform": voice.waveform.join(","),
        ...(replyTo ? { "x-omnia-reply-to": encodeURIComponent(replyTo) } : {}),
      },
    }),
  /** Sends a file's bytes, with a caption and as a reply (an event id) if given. */
  sendFile: (generation: number, bytes: Uint8Array, filename: string, caption: string | null, replyTo: string | null, translateTo: string | null = null) =>
    invoke<void>("send_file", bytes, {
      headers: {
        "x-omnia-generation": String(generation),
        "x-omnia-filename": encodeURIComponent(filename),
        ...(caption ? { "x-omnia-caption": encodeURIComponent(caption) } : {}),
        ...(replyTo ? { "x-omnia-reply-to": encodeURIComponent(replyTo) } : {}),
        ...(translateTo ? { "x-omnia-translate-to": encodeURIComponent(translateTo) } : {}),
      },
    }),
  /** Whether a KLIPY API key is configured (built-in / env, or saved locally). */
  gifStatus: () => invoke<GifStatus>("gif_status"),
  /** Saves or clears a local KLIPY API key for builds without a built-in one. */
  setGifKey: (key: string | null) => invoke<GifStatus>("set_gif_key", { key }),
  /** Trending GIFs (`query` empty) or a search, from KLIPY. */
  gifSearch: (query: string, page: number, customerId: string, locale: string | null) =>
    invoke<GifPage>("gif_search", { query, page, customerId, locale }),
  /** Sends a GIF from the GIF picker (its `send` URL), as a reply (an event id) if given. */
  sendGif: (generation: number, url: string, title: string, replyTo: string | null) =>
    invoke<void>("send_gif", { generation, url, title, replyTo }),
  /** The clipboard's `text/plain`, which WebKitGTK can't paste by itself (Linux only; null elsewhere). */
  clipboardText: () => invoke<string | null>("clipboard_text"),
  editMessage: (generation: number, id: string, body: string, mentions: ComposerMentions | null = null) =>
    invoke<void>("edit_message", { generation, id, body, mentions }),
  removeMessage: (generation: number, id: string) => invoke<void>("remove_message", { generation, id }),
  toggleReaction: (generation: number, id: string, key: string) => invoke<void>("toggle_reaction", { generation, id, key }),
  vote: (generation: number, id: string, answers: string[]) => invoke<void>("vote", { generation, id, answers }),
  endPoll: (generation: number, id: string) => invoke<void>("end_poll", { generation, id }),
  retrySend: (generation: number, id: string) => invoke<void>("retry_send", { generation, id }),
  cancelSend: (generation: number, id: string) => invoke<void>("cancel_send", { generation, id }),
  messageActions: (generation: number, id: string) => invoke<MessageActions>("message_actions", { generation, id }),
  messageText: (generation: number, id: string) => invoke<string>("message_text", { generation, id }),
  /** "Make task": opens To-Do's quick add with the message, who sent it (null: the user) and a link back. */
  /** A matrix: link another app opened omnia with, once (`app/src/links.rs`). */
  takePendingLink: () => invoke<string | null>("take_pending_link"),
  makeTask: (generation: number, id: string, sender: string | null, senderName: string | null, roomId: string | null, eventId: string | null) =>
    invoke<void>("make_task", { generation, id, sender, senderName, roomId, eventId }),
  spaces: () => invoke<Space[]>("spaces"),
  spaceChildren: (spaceId: string) => invoke<SpaceChild[]>("space_children", { spaceId }),
  createSpace: (name: string, topic: string) => invoke<string>("create_space", { name, topic }),
  startDeviceVerification: () => invoke<void>("start_device_verification"),
  acceptDeviceVerification: () => invoke<void>("accept_device_verification"),
  confirmEmojis: (matching: boolean) => invoke<void>("confirm_emojis", { matching }),
  cancelDeviceVerification: () => invoke<void>("cancel_device_verification"),
  sendBugReport: (text: string, logs: boolean, crash: string | null) => invoke<void>("send_bug_report", { text, logs, crash }),
  takeCrash: () => invoke<{ details: string } | null>("take_crash"),
  /** The networks a chat with someone new can be started on; empty when the server has no provision service. */
  newChatNetworks: () => invoke<NewChatNetwork[]>("new_chat_networks"),
  /** A network's contacts (kept by the core for `newChatPeople`). */
  newChatContacts: (network: Network) => invoke<BridgeContact[]>("new_chat_contacts", { network }),
  /** The contacts that match `query`, then the network's own search results. */
  newChatPeople: (network: Network, query: string) => invoke<BridgeContact[]>("new_chat_people", { network, query }),
  /** The chat with a contact, or with the typed number or username: found, else started by the bridge. Gives its room id. */
  startNetworkChat: (network: Network, typed: string | null, contact: BridgeContact | null) =>
    invoke<string>("start_network_chat", { network, typed, contact }),
  searchPeople: (query: string) => invoke<FoundPerson[]>("search_people", { query }),
  createRoom: (name: string, topic: string, invite: string[]) => invoke<string>("create_room", { name, topic, invite }),
  sessions: () => invoke<Session[]>("sessions"),
  signOutSession: (deviceId: string, password: string) => invoke<void>("sign_out_session", { deviceId, password }),
  renameSession: (deviceId: string, name: string) => invoke<void>("rename_session", { deviceId, name }),
  blockedUsers: () => invoke<BlockedUser[]>("blocked_users"),
  setBlocked: (userId: string, blocked: boolean) => invoke<void>("set_blocked", { userId, blocked }),
  /** A post's comments from omnia's server (asked again every 15 s while shown, unless they're live). */
  telegramComments: (room: string, eventId: string) => invoke<TgComments>("telegram_comments", { room, eventId }),
  /**
   * Opens a post's comments: from the bridged discussion group's Matrix room when it has one (`live`: they then
   * arrive as `telegramComments` events and posting, files and reactions go there), else the server's.
   */
  openTelegramComments: (room: string, eventId: string) => invoke<TgComments>("open_telegram_comments", { room, eventId }),
  /** Stops the live comments `openTelegramComments` started. */
  closeTelegramComments: () => invoke<void>("close_telegram_comments"),
  /** Posts a comment under a Telegram channel post (`replyTo`: the comment it answers). */
  sendTelegramComment: (generation: number, room: string, eventId: string, text: string, replyTo: number | null) =>
    invoke<void>("send_telegram_comment", { generation, room, eventId, text, replyTo }),
  /** Sets (or with null takes back) the user's reaction to a comment. */
  reactToTelegramComment: (room: string, eventId: string, comment: number, emoji: string | null) =>
    invoke<void>("react_to_telegram_comment", { room, eventId, comment, emoji }),
  /** Posts a photo, video or file (at most COMMENT_UPLOAD_MAX) as a comment. */
  sendTelegramCommentFile: (
    generation: number,
    room: string,
    eventId: string,
    bytes: Uint8Array,
    filename: string,
    mime: string | null,
    caption: string | null,
    replyTo: number | null,
  ) =>
    invoke<void>("send_telegram_comment_file", bytes, {
      headers: {
        "x-omnia-generation": String(generation),
        "x-omnia-room": encodeURIComponent(room),
        "x-omnia-event": encodeURIComponent(eventId),
        "x-omnia-filename": encodeURIComponent(filename),
        ...(mime ? { "x-omnia-mime": encodeURIComponent(mime) } : {}),
        ...(caption ? { "x-omnia-caption": encodeURIComponent(caption) } : {}),
        ...(replyTo !== null ? { "x-omnia-reply-to": String(replyTo) } : {}),
      },
    }),
  /** Downloads a comment's file and opens it with the system's app. */
  openTelegramCommentFile: (room: string, eventId: string, comment: number, filename: string) =>
    invoke<void>("open_telegram_comment_file", { room, eventId, comment, filename }),
  /** The discussion group of a Telegram channel (or the channel of a group), if it has one. */
  telegramLinkedChat: (room: string) => invoke<TgLinkedChat | null>("telegram_linked_chat", { room }),
  adReport: (generation: number, id: string) => invoke<AdReport>("ad_report", { generation, id }),
  recentlyHiddenAds: () => invoke<HiddenAd[]>("recently_hidden_ads"),
  messageSource: (generation: number, id: string) => invoke<string>("message_source", { generation, id }),
  /** Presses a Telegram bot's callback button; the bot's answer. */
  pressTelegramButton: (generation: number, eventId: string, data: string) =>
    invoke<PressAnswer>("press_telegram_button", { generation, eventId, data }),
  /** The `tg://` link that opens a bridged Telegram message in Telegram, if the server knows it. */
  telegramLink: (room: string, eventId: string) => invoke<string | null>("telegram_link", { room, eventId }),
  /** Where a Telegram link (t.me, tg://) leads in omnia, from the server's `/resolve`: both null when not bridged. */
  resolveTelegramLink: (url: string) => invoke<{ room: string | null; eventId: string | null }>("resolve_telegram_link", { url }),
  /** Telegram's own top messages of the rooms (those that are Telegram chats) since `since` (ms; null for all time). */
  topMessages: (rooms: string[], since: number | null) => invoke<TgTop>("top_messages", { rooms, since }),
  /** The `wa.me` link of the person a WhatsApp DM is with, if it has one. */
  whatsappLink: (room: string) => invoke<string | null>("whatsapp_link", { room }),
  /** Loads older messages towards `since` (ms) for Top messages; call again until `done`. */
  paginateUntil: (generation: number, since: number) => invoke<{ done: boolean; atStart: boolean }>("paginate_until", { generation, since }),
  setTyping: (generation: number, typing: boolean) => invoke<void>("set_typing", { generation, typing }),
  /** Says which rooms the chat list shows, to watch who is typing in them (and in no others). */
  watchTyping: (rooms: string[]) => invoke<void>("watch_typing", { rooms }),
  /** Writes a message's file to a temporary file and opens it with the system's default app. */
  openMediaWith: (key: string, filename: string) => invoke<void>("open_media_with", { key, filename }),
  /** Puts a message's picture on the system clipboard natively (for when the web clipboard can't). */
  copyMediaImage: (key: string) => invoke<void>("copy_media_image", { key }),
  /** macOS: the Share sheet for a message's file, shown from the point (x, y) in the window. */
  shareMedia: (key: string, filename: string, x: number, y: number) => invoke<void>("share_media", { key, filename, x, y }),
  /** macOS: shows a message's file in Quick Look. */
  quickLookMedia: (key: string, filename: string) => invoke<void>("quick_look_media", { key, filename }),
  markRead: (generation: number) => invoke<void>("mark_read", { generation }),
  roomDetails: (roomId: string) => invoke<RoomDetails>("room_details", { roomId }),
  setNotificationMode: (roomId: string, mode: NotificationMode) => invoke<void>("set_notification_mode", { roomId, mode }),
  chatMembers: (roomId: string) => invoke<MemberInfo[]>("chat_members", { roomId }),
  /** Opens (or creates, unencrypted) the direct chat with a user; returns its room id. */
  startDm: (userId: string) => invoke<string>("start_dm", { userId }),
  setRoomName: (roomId: string, name: string) => invoke<void>("set_room_name", { roomId, name }),
  setRoomTopic: (roomId: string, topic: string) => invoke<void>("set_room_topic", { roomId, topic }),
  /** Sets the room's photo to an uploaded picture's mxc:// URL, or removes it. */
  setRoomAvatar: (roomId: string, mxcUrl: string | null) => invoke<void>("set_room_avatar", { roomId, mxcUrl }),
  pinEvent: (roomId: string, eventId: string, pinned: boolean) => invoke<void>("pin_event", { roomId, eventId, pinned }),
  pinnedMessages: (roomId: string) => invoke<PinnedMessage[]>("pinned_messages", { roomId }),
  roomThreads: (roomId: string) => invoke<ThreadSummary[]>("room_threads", { roomId }),
  /** Opens a thread; its timeline arrives as `thread` events with the returned generation. */
  openThread: (roomId: string, rootEventId: string) => invoke<number>("open_thread", { roomId, rootEventId }),
  closeThread: (generation: number) => invoke<void>("close_thread", { generation }),
  /** Loads older messages of the open thread; true when its start was reached. */
  paginateThread: (generation: number) => invoke<boolean>("paginate_thread", { generation }),
  /** Tells the core this computer's "Show deleted and hidden messages" choice (it arranges the chat's timeline). */
  setShowHiddenMessages: (show: boolean) => invoke<void>("set_show_hidden_messages", { show }),
  nsfwMode: () => invoke<boolean>("nsfw_mode"),
  setNsfwMode: (on: boolean) => invoke<void>("set_nsfw_mode", { on }),
  /** This computer's colours and chat style (also before signing in). */
  appearance: () => invoke<Appearance>("appearance"),
  /** Changes them here and on the account; the `appearance` event follows. */
  setAppearance: (appearance: Appearance) => invoke<void>("set_appearance", { appearance }),
  /** The VS Code colour themes imported on this computer. */
  themes: () => invoke<LibraryTheme[]>("themes"),
  /** Keeps imported themes (each replacing one with the same name). */
  addThemes: (themes: LibraryTheme[]) => invoke<void>("add_themes", { themes }),
  removeTheme: (name: string) => invoke<void>("remove_theme", { name }),
  /** Searches Open VSX for VS Code colour theme extensions (or lists popular ones when `query` is empty). */
  searchMarketplaceThemes: (query: string, offset = 0) => invoke<MarketplacePage>("search_marketplace_themes", { query, offset }),
  /** Downloads an Open VSX `.vsix` package as raw bytes for local theme parsing. */
  downloadMarketplaceTheme: (url: string) => invoke<ArrayBuffer>("download_marketplace_theme", { url }),
  desktopSettings: () => invoke<DesktopSettings>("desktop_settings"),
  /** Live Clipboard Sync health, recent activity, and bounded ring buffer of received items. */
  clipboardSyncStatus: () => invoke<ClipboardSyncStatus>("clipboard_sync_status"),
  copyRecentClipboard: (id: number) => invoke<void>("copy_recent_clipboard", { id }),
  saveRecentClipboard: (id: number) => invoke<string>("save_recent_clipboard", { id }),
  clearRecentClipboard: () => invoke<void>("clear_recent_clipboard"),
  /** The chat a toast asked to open before the window was listening (a toast that started omnia). */
  takePendingChat: () => invoke<string | null>("take_pending_chat"),
  setDesktopSetting: (change: DesktopChange) => invoke<void>("set_desktop_setting", { change }),
  /** Shows a toast as a message from `network` would (its sound), or from a chat on no network. */
  testNotification: (network: Network | null) => invoke<void>("test_notification", { network }),
  checkForUpdate: () => invoke<UpdateInfo | null>("check_for_update"),
  installUpdate: () => invoke<void>("install_update"),
};

/** The fake core (lib/mock.ts) with `VITE_OMNIA_MOCK=1`, for UI work without an account. Never in release builds:
 * the condition is written out each time so the bundler folds it and drops the mock. */
export const core: typeof realCore =
  import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1" ? mocked() : realCore;

function mocked(): typeof realCore {
  const calls = Object.keys(realCore).map((name) => [
    name,
    async (...args: unknown[]) => {
      const { mockCore } = await import("./mock");
      return (mockCore as unknown as Record<string, (...a: unknown[]) => unknown>)[name](...args);
    },
  ]);
  return Object.fromEntries(calls) as typeof realCore;
}

export function onCoreEvent(handler: (event: CoreEvent) => void): Promise<UnlistenFn> {
  if (import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1") {
    return import("./mock").then(({ onMockEvent }) => onMockEvent(handler) as unknown as UnlistenFn);
  }
  return listen<CoreEvent>("core", (e) => handler(e.payload));
}

/** `browser`: omnia's login browser on the server, shown in the window; the core takes its sign-in itself. */
export type WebLoginKind = "cookies" | "browser" | "discord" | "google";
/** The website sign-in window's news (`app/src/login_web.rs`). */
export type WebLoginEvent =
  | { state: "open"; kind: WebLoginKind; ready: boolean }
  | { state: "closed"; kind: WebLoginKind }
  | { state: "googleSent"; roomId: string }
  | { state: "failed"; kind: WebLoginKind; message: string };

export function onLoginWebEvent(handler: (event: WebLoginEvent) => void): Promise<UnlistenFn> {
  if (import.meta.env.DEV && import.meta.env.VITE_OMNIA_MOCK === "1") {
    return import("./mock").then(({ onMockLoginWeb }) => onMockLoginWeb(handler) as unknown as UnlistenFn);
  }
  return listen<WebLoginEvent>("loginWeb", (e) => handler(e.payload));
}

/** Command errors arrive as plain sentences; anything else is shown as text. */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}
