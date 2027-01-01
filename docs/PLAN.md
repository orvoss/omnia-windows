# omnia for Windows: plan

omnia for Windows is the desktop omnia client: every chat network in one inbox, signed in to the same omnia account as
the phone, with **every feature omnia-android has**. It must be fast and light, which means no Electron, and it must look
as good as the phone app (Beeper's look, omnia's colours).

This is phase 4 of `omnia-server/docs/PLAN.md`. Read that first, then omnia-server's `docs/ACCOUNT_DATA.md` (the synced
settings formats) and omnia-android's `CLAUDE.md` ("Omnia changes to upstream", the full feature list) and
`KNOWN_GAPS.md`.

Status (2026-11-03): **phase 1 code done and committed; CI's first run is with phase 4's push** (the repo secrets are
set). **Phases 2 (omnia's chat list), 3 (the chat screen), 4 (notifications and background) and 5 (merged chats) are
done** in code and tests (fake core, unit tests, the throwaway Synapse). None of them has been tried on Windows or
against omnia's server yet, whose `media`, `telegram-reactions` and `provision` services the test server doesn't
have. Phase 4's Windows parts (toasts, the taskbar badge, the app id) type-check for Windows on Linux but have never
run. Each phase's deferred parts are listed under its "progress" section. Phases 1 to 5 were smoke-run in the
real Linux build against the test server on 2026-11-03 (see "Smoke run" below). **Phase 6 (accounts and search) is
done** in code and tests: the Accounts panel, the login window with website sign-ins, and search (see "Phase 6
progress"). **Phase 7 (translation and appearance) is done** in code and tests (see "Phase 7 progress"), except the
on-device translation fallback and the custom title bar, which wait in `docs/FEATURES_TO_ADD.md`. Phase 4's and 5's
leftovers (network logos on toasts, the COM toast activator, merged chats' threads and pins) were done on 2026-11-04
(see "Leftovers done"). Phase 8 (parity pass and release) is under way: on 2026-11-04 every row of the parity
checklist was done in code and tests except the two deferred ones (the custom title bar and the on-device translation
fallback, in `docs/FEATURES_TO_ADD.md`). Left for phase 8: manual checks on Windows, the
measurements (cold start, chat switch, scrolling, memory with the owner's account) and the first release, `v0.1.0`.

Status (2026-11-17): every phone change up to omnia-android `a58afd68d6` is ported in code and tests (see "Catching
up with the phone"); none of the new parts has been tried against omnia's server or seen running yet.

Fix (2026-11-19): rooms this computer still had as joined but the user is no longer in (dropped on the server, so
no leave came through sync) showed frozen at their last message above newer chats, looked like hidden chats (old
copies of hidden-folder rooms) and made a second pinned circle. `core/src/matrix/gone_rooms.rs` asks the server about
each room its room map doesn't list (the user's member event, once a session) and leaves out those it says the user
isn't in. A failed load of older messages now waits 5 s before the next try (it looped tens of times a second).
A reel thumbnail layout report is not reproduced yet.

Status (2026-11-22): every phone change up to omnia-android `b10ecdb88d` is ported in code and tests (the third
batch in "Catching up with the phone": snooze, People, delivered marks, typing in the list, the device relay, ...);
none of it has been tried against omnia's server or on Windows yet.

Status (2026-11-28): **macOS (Apple Silicon) support added** in code, tests, local build script (`tools/build-macos.sh`),
and CI (optional `omnia-mac` self-hosted runner + `darwin-aarch64` updater entry in `latest.json`, ad-hoc signed).
`omnia-core` uses macOS Keychain (`keyring` `apple-native`) and reports `omnia on macOS`; `omnia-os` adds native
`UNUserNotificationCenter` notifications (`os/src/macos.rs`: inline Reply, Mark as read, Copy/Save/Open actions,
per-network sounds, avatar attachments, group clearing) and `NSPasteboard` clipboard tracking/sensitive-type filtering/
file URL read & write (`os/src/clipboard.rs`), type-checked for `aarch64-apple-darwin` on Linux; `app/` enables
`stream_http` for WKWebView media streaming, installs the macOS menu bar (Edit/Window/App for Cmd+C/V/Q), handles
Dock reopen (`RunEvent::Reopen`), and uses `arboard`/`NSPasteboard` clipboard sync; `ui/` formats shortcuts as `⌘`
symbols and uses macOS labels (`ui/src/lib/platform.ts`). Not yet built or tried on a Mac.

Status (2026-11-28, later): **macOS parity and polish batch**, in code and tests, type-checked for `aarch64-apple-darwin`
where Linux can (`omnia-os` only; `app/` can't be cross-checked for macOS on Linux, see below). Still not built or tried
on a Mac.
- Notifications: omnia's own tones bundled into `Contents/Resources` (`app/sounds/omnia-*.aiff`,
  `bundle.macOS.files`); the Copy button names what it copies (`Copy code`); reminders and ringing calls are Time
  Sensitive (`ToastSpec::time_sensitive`, needs the entitlement to take effect) and bounce the
  Dock icon until omnia is active, noisy messages bounce it once (`omnia_os::request_user_attention`).
- Voice messages: Ogg Opus is remuxed losslessly to `.caf` for WKWebView, which can't play Ogg (`app/src/ogg_caf.rs`,
  used by `stream_http`).
- Clipboard Sync: Handoff's Universal Clipboard items aren't sent back; copied Finder files are only ever sent as files
  (their file name never goes as text); images are sent as the copying app's PNG/JPEG bytes (`read_image`) and
  received ones written as they are (`write_image`), without a pixel round trip; the Windows/macOS watcher sleeps on a
  condition variable while Clipboard Sync or Send is off (`relay::set_polling_active`) and forgets what was copied
  meanwhile.
- Window: overlay title bar with hidden title and the sidebar vibrancy behind the rail (`apply_vibrancy`,
  `tauri.macos.conf.json`), drag regions on screens without a header, `NSMicrophoneUsageDescription` (`app/Info.plist`)
  for voice recording; the page reloads by itself when WKWebView's content process dies (`webview_recovery::macos`,
  same limits as Linux/Windows); a Dock click brings the window back however it was hidden, and showing the window
  activates omnia over other apps.
- Native menu bar: omnia (About, Check for Updates…, Settings… `⌘,`, Services, Hide, Quit), File (New Chat `⌘N`, Close
  Window), Edit (standard items, Search Chats `⌘K`, Search All Messages `⇧⌘F`), View (Actual Size, Zoom In/Out, Full
  Screen), Window (Minimize, Zoom, Bring All to Front); omnia's items reach the page as `menu-action` events. The menu
  bar icon is a monochrome template (`app/icons/tray-template.png`) with the unread count as its title and the menu on
  click.
- Files: Share (macOS share sheet at the button, `share_media`) and Quick Look (`quick_look_media`) for a message's file;
  Copy image in the media viewer (`copy_media_image`, every platform), trackpad pinch and scroll zoom there; videos
  fall back to WebKit's own fullscreen; macOS shortcut labels and wording.

Status (2026-12-03): **macOS GIF support** — runtime/local KLIPY API key support for local macOS builds (`core/src/matrix/store.rs` `klipy-key` in macOS Keychain, `core/src/gifs.rs`, `gif_status`/`set_gif_key`, inline key setup and Change key in `ui/src/components/GifPicker.tsx`, and runtime key loading in `tools/build-macos.sh`), verbatim `com.compuserve.gif` read/write in macOS clipboard sync and media viewer Copy (`os/src/clipboard.rs`, `ui/src/components/MediaViewer.tsx`), and full-bytes inline playback for animated GIFs in chat (`ui/src/components/MessageContent.tsx`).

Status (2026-12-05): **macOS/desktop parity and polish batch** — persisted video playback speed (`ui/src/lib/video.ts`, `VideoPlayer.tsx`), persisted "Recently hidden" ads across restarts (`core/src/omnia/reported_ads.rs`), "Call again" on own calls (`core/src/omnia/call_logs.rs`, `MessageContent.tsx`), warm live timeline LRU cache (`core/src/matrix/warm.rs`, 8 rooms / 5 min TTL), playback pending-save recovery on failure (`ui/src/lib/playback.ts`), macOS **Go** menu and `⌘1…9` / `⌘[` / `⌘]` navigation (`app/src/desktop.rs`, `chatShortcuts.ts`, `Inbox.tsx`, `RoomList.tsx`), macOS close-window hiding (`CloseRequested`), layered Esc handling (`ui/src/lib/overlays.ts`), remaining macOS traffic-light spacing, and Title Case capitalisation across Settings.

Status (2026-12-05, wave 2): **bridged Telegram discussion-group comments, chat-theme hex & photo dim, and desktop parity** — live Matrix-room comments/replies/media/reactions for bridged Telegram discussion groups with server fallback (`core/src/omnia/telegram_matrix_comments.rs`, `core/src/matrix/telegram_comments.rs`, `CommentsPane.tsx`), custom `#RRGGBB` chat theme picker + synced 0–60% photo dim scrim (`core/src/omnia/chat_themes.rs`, `ChatThemeDialog.tsx`, `Timeline.css`), Link Previews toggle in Settings + 300-entry LRU cache (`app/src/desktop.rs`, `ui/src/lib/linkPreviews.ts`, `LinkPreview.tsx`), timeline multi-select partial Delete (`messageSelection.ts`, `MessageSelectionBar.tsx`), chat-list Select All & custom date/time Snooze (`chatSelection.ts`, `SelectionBar.tsx`), timed mute end times in Settings → Notifications → Muted Chats (`NotificationSettings.tsx`), and AudioPlayer decode-failure fallback + persisted 1×/1.5×/2× playback speed (`MessageContent.tsx`, `video.ts`).

Status (2026-12-29): **calmer chat list and chat header** — the banners above the chat list are one line, the most pressing first, with "+2" opening the rest (`components/Notices.tsx`; every network that needs attention, `statusAlerts`); the filter chips are behind the header's filter button and always show while one is on (`lib/filtersShown.ts`); the rail starts with Inbox, Archive and Reminders, More lists the other views (a rail already chosen or synced stays), and "Show names" widens it with names from 1000 px (`lib/railLabels.ts`); a chat narrower than 640 px keeps Pinned messages, Threads and Top messages in its ⋮ menu only; `--selected` is a 16% tint of the accent. A chat at its bottom stays there when the bars above it or the message box change its height (`Timeline.tsx`). Then: the clean layout is the only one (`lib/layoutStyle.ts` and its switch are gone); **Compact Chat List** in Appearance (56 px rows, `lib/listDensity.ts`); text and corner sizes come from `theme/tokens.css` (`--text-*`, `--radius-*`; don't write px ones); the default colours are the phone's, checked by `theme/tokens.test.ts` against `theme/omnia-tokens.json` (the same file as omnia-android's `omnia-tokens.json`: change both apps and both copies); the Favourites filter is called Pinned, as on the phone; a hovered row's name ends before its buttons; `?messy` in the mock's address shows long, right-to-left and unbreakable names and big counts (`lib/mock.ts`).

Check it at the start of each session and keep it current.

### Catching up with the phone (from 2026-11-07)

omnia-android kept going after the 2026-11-04 parity pass. Its changes since then, to port (phone commit in brackets),
ticked as each is pushed:
- [x] Chat list: no sender name in bridged DMs' previews; reels (also fetched ones) preview as "Reel" (b0397529f0).
- [x] Messenger and Instagram calls as call cards (`fi.mau.meta.call` notices; Call back opens the network) (28713d2375).
      `core/src/omnia/call_logs.rs`. Call back opens the browser: `m.me/<id>` for a Messenger person's call outside a
      group (taken from the call's sender, not the DM's members as on the phone, so your own calls open Messenger's
      home), Instagram's inbox, else Messenger. Not yet seen with a real call.
- [x] One "Show deleted and hidden messages" toggle in the chat's ⋮ menu, per device (8211c90193, f00cd78591).
      The chat's ⋮ menu checkbox (`headerMenu.ts`), kept in `localStorage` (`ui/src/lib/messageVisibility.ts`) and told to the
      core at sign-in and on change (`set_show_hidden_messages`; `core/src/omnia/message_visibility.rs`, off by default).
      On, `arranged_for_omnia` keeps bridge housekeeping and ads in (`show_hidden`), and deleted messages are drawn from their
      kept copies (`TimelineView`); off, they're "Message removed". Chat previews, search and notifications still leave
      them out. The setting is per computer, like the phone's. Not tried against a real server.
- [x] Notify for reactions to your messages ("Reacted ❤️ to “…”") (63bb3cfdce).
      `core/src/omnia/reaction_notifications.rs` (the phone's parser and texts) and `matrix/notifications.rs`
      `register_reactions`. Differs from the phone: the SDK can't evaluate omnia-server's `reaction_to_me` push rule (its
      MSC3664 related-event condition), so no notification handler call comes for a reaction; the desktop reads every
      synced reaction, fetches the reacted message (`room.event`) and toasts only reactions to the user's own messages,
      through the same omnia rules as a message (hidden, silenced network, open chat, too old). The toast opens the chat
      without a message (`event_id` None). Not tried against a real server; it doesn't depend on the push rule, so it
      also works in encrypted rooms the rule can't read.
- [x] Translated messages keep their links (ff825aab4d).
      `ui/src/lib/translatedLinks.ts` (the phone's `omniaLinksIn` / `omniaLinkedTranslation`): URLs in the translation
      are linked, an original link whose label survives is linked there, the rest are listed under it ("🔗 label").
      `Translatable` takes the original's HTML for its links; captions in the chat and the media viewer too.
      `core/src/omnia/translation.rs` needed no change (translations are plain text).
- [x] Settings → Translation: a Test key button for the Gemini key; pasted keys cleaned (a1bac214d4).
      The Gemini key dialog (`Overlays.tsx` `GeminiKeyDialog`, from Settings and the chat's bar) has a Test key button
      (`check_gemini_key`, `server/translate.rs`; a blank field tests the saved key) that says what Google said, with
      the phone's wording. `clean_gemini_key` and `gemini_key_problem` in `core/src/omnia/translation.rs`, tested with the
      phone's cases; saved keys are cleaned. Not run against Google's real API.
- [x] Accounts: Manage can log out of a network; "needs your phone" warnings (amber dot, banner) (6361ff3c64).
      Manage on a connected network the server lists opens a small menu (Open bot chat, Log out); Log out asks first,
      then `BridgeLogins::log_out` (`whoami`, then `v3/logout/<id>` per login; Discord `v1/logout`) through the
      `log_out_of_network` command, and says the bridge's message if it fails. `LinkState::PhoneNeeded`
      (`PHONE_NEEDED_ERRORS` in `core/src/omnia/status.rs`) shows an amber dot, the bridge's own words and a banner.
      Not tried against the real server.
- [x] Telegram links (t.me, tg://) open the bridged chat or post through the server's `/resolve` (6361ff3c64).
      `ui/src/lib/telegramLinks.ts` (opened from `openLink`, now in `ui/src/lib/openLink.ts`), `resolve_telegram_link`
      (POST `telegram-reactions/resolve` with `{"link"}`, answer `room`/`event_id`; `core/src/matrix/telegram.rs`).
      A resolved room opens as a matrix.to permalink through `openMatrixLink`; waits 6 s for the server. Links the
      server can't place go to Telegram's app as a `tg://` link (made from the t.me link), else the browser. Not run
      against a real server.
- [x] Pinned folders among the pinned chats; favourite reactions reordered by dragging (6361ff3c64).
      Pinned folders are circles above the inbox (`arrange.rs`; `PinnedChats.tsx` opens the folder, folder icon).
      Favourites in Settings reorder by dragging (`FavouriteReactions.tsx`, pointer events; `movedFavourite`, the
      phone's `omniaMoved` cases); a plain click still takes one out. Only these two parts of 6361ff3c64.
- [x] The Telegram bridge bot's copies of sponsored messages hidden as ads and reportable (1538150eec).
      `telegram_ads::sponsored_in` / `marker_in_message` / `marker_in_notification` and `Network::is_reportable_ad_sender`
      (the phone's test); the same Telegram-only rule applies to the chat's messages, previews, toasts and search
      results, and the message menu offers "Report as ad" for the bot's copies.
- [x] Telegram: a channel and its discussion group as one chat, "View in channel", a floating Discuss button,
      comments' reactions, photos and files, the group's header naming its channel (225c9396ef, 1538150eec,
      44d618a497, 64036e90dc; omnia-android issue #1). The comments footer is part of the post's bubble
      (`TelegramPostFooter`); the comments are a chat in the side pane (`CommentsPane`): post on top, "Discussion
      started", day dividers, grouped bubbles, quoted answers, photos, stickers, videos played in place, voice messages
      with a player, files opened in their app (Telegram past 50 MB), reactions (click or the menu's quick row),
      posting a comment, an answer or a file (20 MB), read again every 15 s. Pictures and files come through
      `omnia-media`'s `/tg-avatar/`, `/tg-comment-media/` and `/tg-comment-file/`. The pairs (`/linked_pairs`) are
      kept in `telegram_pairs.json` and refreshed with the live sync (poke `omnia.telegram_pairs`); a tucked group
      still shows when pinned, in a folder, in search and in Hidden, and its unreads count on the Discuss button, not
      the total. Not yet run against omnia's server.
      When the channel's discussion group is bridged and joined (`discussion_post.room`, else the linked chat), the
      comments are read and written in the group's Matrix room instead (`open_telegram_comments`,
      `matrix/telegram_comments.rs`, pure logic in `omnia/telegram_matrix_comments.rs`; port of
      `OmniaTelegramMatrixComments`): the post's copy is found (the server's id, `/extras`' `channel_post`, or its
      text and time) within a few pages of the group's history, the comments are `live` (`telegramComments` events,
      no 15 s poll), photos, videos, voice messages, files and `mxc:` pictures load through the same
      `/tg-comment-*` routes from Matrix, and posting, files and reactions are Matrix replies, uploads and reactions.
      Otherwise (not bridged or joined, copy not found, comments Telegram has but the bridge doesn't) it's the
      server's, as before. Not yet run against a real bridged group.
- [x] Beeper polish: the network badge on the chat header's avatar and the networks under its name, a round
      borderless composer with a plain "+", the reply's curved line, mention pills in own bubbles (ad5679af88).
      `Timeline.tsx` (badge on the header's avatar for a one-network chat; several networks' small badges and all their
      names under the title), `Composer.css/tsx` (round borderless field, a plain "+" for attaching), `Timeline.css` (the
      reply's curved line drawn with a border corner, mention pills `a[href^="https://matrix.to/#/@"]` in the bubble's text
      colour on a light tint in own bubbles). WhatsApp Stories (the other half of that commit) are a separate item.
- [x] WhatsApp statuses as Stories in the WhatsApp space, with a viewer (ad5679af88).
      `core/src/omnia/whatsapp_stories.rs` (the phone's grouping test and the status-room test; the room is left out of
      the chat list in `arrange`), `core/src/matrix/whatsapp_stories.rs` (pages the "WhatsApp Status Broadcast" room back
      up to 24 hours, 20 pages at most; the `whatsapp_stories` command), `ui/src/lib/stories.ts` (ordering: own first,
      then unseen, then seen; seen ones in localStorage for two days; steps; ring arcs; timings, with Vitest tests),
      `StoriesRow` (circles with a ring of one arc per status, above the pinned chats in the WhatsApp view of the plain
      inbox; read again every 2 minutes while shown, as the room has no list row to signal a new status) and
      `StoryViewer` (full window: a bar per status, click the right two thirds or press the right arrow for the next,
      the left third or left arrow for the previous, hold the mouse or press space to pause, Esc closes; pictures and
      text show 5 s, a video plays through the `omnia-stream` protocol and its bar follows it). Left out: the viewer's
      menu to open the status chat (the room isn't a chat here), and swipe down to close. Not tried against a real
      bridge: the content kinds are read from the same `message_content` the chat uses.
- [x] The sender's picture beside their messages in DMs too (4491852825).
      The picture was already beside a group's last message in DMs; what changed is `showsSenderName`
      (`ui/src/lib/groups.ts`): no name in a DM or in a chat named after the sender (the phone's
      `omniaIsNamedAfterSender`, a bridged DM isn't marked direct), compared by name with case and spacing ignored.
- [x] Logins: Messenger through the server's login browser when it runs one; Instagram's web login recommended
      (7e81a3bbcd, 82ff7f485c).
      Messenger's Messenger Lite password flows are hidden and Log in starts `facebook` at once, as on the phone;
      Instagram's `instagram-password` is recommended over `android` (`core/src/omnia/bridge_login.rs`). Done with the
      next item.
- Second batch (phone commits 2026-11-07 to 2026-11-17, up to a58afd68d6):
- [x] Verification codes: a Codes view, a copy pill on the row and "Copy 123456" on the toast; chats you've written in
      stay in the inbox (7eb4948293, 11df1cb904).
      `core/src/omnia/verification_codes.rs` (`code_in`, the phone's test cases; the look-around of its regexes is
      hand-written, the `regex` crate has none), `arrange.rs` (`ChatRow.code`, `View::Codes`, `Settings.sent_in`),
      `core/src/omnia/sent_in.rs` (the once-per-chat rule) and `core/src/matrix/sent_in.rs` (the `/messages` lookup,
      kept in `sent_in.json`; a failed lookup waits 2 minutes before asking again). The pill is `CodePill` in
      `RoomList.tsx`; the toast button is `ToastSpec::copy_code` (`os/`, Windows XML and freedesktop action), copying
      through `arboard` on Windows and GTK's clipboard on Linux, plain text (no sensitive flag). The button is left off
      when message previews are off. The rail's Codes entry is local like the other views. Not tried against the real
      server (the `/messages` filter) or with a real toast on Windows.
      Since 2026-12-22 (owner) a business's code (`verification_codes::is_automated`, `ChatRow.code_is_automated`) is only
      in Codes even if you've written in the chat, pinned it or put it in a folder; chats in Codes don't count as unread.
- [x] Instagram calls recognised from their text as call cards; a started call isn't taken as ongoing (ddec39d8fd).
      `call_log_from_text` and `call_log_of` in `core/src/omnia/call_logs.rs`, used by the timeline entry's `call`; the
      phone's test cases. Like the phone, read from a notice by a Meta sender or yourself, or a text by a Meta sender.
- [x] Telegram links to a message omnia doesn't have open in Telegram (a40231dda6).
      `planTelegramLink` in `ui/src/lib/telegramLinks.ts` (`telegramLinkNamesMessage`, the phone's cases): Telegram's
      app (`tg://` through the OS opener) first, the chat only when that fails. The desktop has to make the `tg://`
      link itself from a t.me link (`telegramAppLink`), which the phone's intent didn't.
- [x] Reaction animations on the message, per emoji kind (Classic, or Google's animated emoji as a setting)
      (bc500258b0, 5c1740d9eb, 4e0d36cd8a).
      `ui/src/lib/reactionBurst.ts` (kinds, once per reaction keyed by emoji and sender, released if stopped early, under
      2 minutes old, particles; the phone's cases), `ReactionBurst.tsx/css` (CSS keyframes per kind; the bubble moves too).
      The core sends `newestReaction` (key, sender, ms). The Classic / Google's animated emoji switch is in Settings →
      colours and chat style, kept on this computer like the phone's (not synced; `appearance`/`playback` have no such
      key). Differs from the phone: Google's emoji aren't bundled (5 MB of Lottie); they load as animated WebP from
      `fonts.gstatic.com/s/e/notoemoji/latest/<codepoints>/512.webp`, so the CSP's `img-src` gained
      `https://fonts.gstatic.com/s/e/notoemoji/` and the setting needs the internet (falls back to Classic when the image
      fails). Particle paths are approximated with keyframes, not the phone's per-frame maths. Not seen running in the
      real app.
- [x] Chat themes (`chat_themes`): a colour or a photo per chat, from the chat's ⋮ menu (e6083a8fce).
      Store and the phone's parse/write cases in `core/src/omnia/chat_themes.rs` (`SettingsChange::SetChatTheme`, one
      write per change, unknown keys kept); the colours are made in the UI (`ui/src/lib/chatTheme.ts`) with Google's
      `@material/material-color-utilities` 0.4.0 (Apache-2.0): `SchemeContent` tones as in ACCOUNT_DATA.md, a photo's
      colour by `QuantizerCelebi` + `Score` from a 64 px copy. `ChatThemeDialog` (⋮ → "Chat theme…": omnia, nine
      presets, Photo…) sets the tokens on the open chat's `.timeline`, so bubbles, background, links and the send button
      follow it; the photo is a 1600 px JPEG uploaded with `upload_picture` and shown behind the messages. Light or dark
      is the page's. Differs from the phone: the chat list and the pane's side panels keep their own colours. Vitest
      needs `test.server.deps.inline` for the package (its ES modules import without extensions). The numbers match
      the phone's by construction (same algorithm); not compared side by side. Not tried against the real server.
- [x] Instagram and LinkedIn cookie logins through the server's login browser (ab7f798d25).
      A cookies step of Messenger, Instagram or LinkedIn (`LOGIN_BROWSER_BRIDGES`) first asks the server's
      `login-browser` service (`BridgeLogins::login_browser_available`); if it answers, the core opens a session at the
      window's size (900x720), the login window opens a window (`WebLogin::Browser` in `app/src/login_web.rs`) that
      shows the service's own `view/<id>/` page (a noVNC view of a Chromium on Linux; a Tauri webview window, not an
      iframe, so the page's WebSocket needs no CSP changes), and the core long-polls `session/<id>/wait` and submits the
      cookies itself, closing the session with the login. Without the service the local webview login is used as
      before. The phone's native keyboard field (7b2727f417) is Android only: the page types through its own hidden
      field on a desktop. Not tried against the real service.
- [x] Discord's website through the server's login browser too (2027-01-01; the phone's 8a0ebb76f8): Discord ends a login
      made on another computer once the bridge uses it. Used when the service lists `discord`; its step is empty
      (`discord_browser_step`, the server knows the page) and its `token` goes to `discord_token`. This computer's webview
      is only for servers without it; a server that couldn't be asked shows an error. Not tried with a real account.
- [x] Tidier chat list (one-line preview, grey time when unread, no sender name in a chat named after them) and
      day dividers as small grey pills (f3a18faa89).
      The desktop's rows already had one-line previews centred beside the avatar. New: an unread chat's time stays grey
      (`RoomList.css`), `display_names::is_named_after` (with the phone's case) drops "Name:" from the preview of a
      chat named after the latest message's sender (`matrix/room_list.rs`), and a new day's divider is a small grey
      pill (`Timeline.css`; a gap's time stays plain text). The phone's fade behind the bottom bar has no desktop use.
- [x] Mentions sent with the person's name as the link text, not their Matrix ID (ecaab8f528).
      The desktop already did: `link_mentions` in `core/src/matrix/composer.rs` writes `[@Name](matrix.to link)` (name
      escaped) and the plain body has `@Name`, never the ID. Added the phone's test. A member without a display name
      shows as their localpart, not the full ID.
- [x] Clean layout option (the only layout since 2026-12-29), brighter letter avatars in dark mode, the lighter reply quote (6852b86b43, 65ee9daa8e).
      `ui/src/lib/layoutStyle.ts`: Appearance's "Clean layout" switch, this computer's only (localStorage; the phone's
      is local too, and ACCOUNT_DATA.md's `appearance` has no such key), `clean-layout` on the root element. On: no
      bubble over pinned chats, no hairlines between chats, regular-weight names for read chats, the reply's quote
      inside its bubble as one soft fill with a leading bar (not for pictures and stickers, which have no text to put
      it above). Off (Beeper's): hairlines from the text, medium-weight names, and an unread pinned chat's bubble
      replaces its count, as on the phone (the desktop showed both before). Letter avatars in dark mode: bright tint,
      dark letter (`letterColours`). The bottom bar parts are left out (the desktop has a rail).
- [x] Settings in Telegram's style: rounded cards, coloured icon tiles, a one-line summary per row, the centred
      profile; Appearance and Colours as one screen (d585131422, d60a8b8270, b53a067ecf, 1a511b9120).
      `Settings.tsx` is a main page (`ProfileHero`: 96 px photo with a camera badge that uploads a new one through
      `set_my_avatar`, name and user ID; then three rounded cards of rows: Notifications, Appearance, Translation, Ad
      blocking, Reactions and writing / This computer, Account / Updates, Report a problem, About) and a page per row
      in the same window with a back arrow (Esc goes back first). Rows, tile colours (no two the same, tested) and the
      summaries are `ui/src/lib/settingsRows.ts`. Appearance is one page: light / dark / like the computer at its top,
      the colour theme cards, colours and chat style; its row's summary is the colour theme (else the mode). Adapted: a
      desktop has no separate light/dark row, so the mode is the page's first control; Updates and Report act on a
      click (no page). The phone's rows for screen lock, media quality and location have no desktop meaning.
- [x] A bridge's edit of an old message doesn't move the chat up (7e526f125d).
      `was_not_a_message` and `MessageTimes::fill_in` in `core/src/omnia/message_times.rs` (the phone's test cases);
      `message_times.json` now carries `omnia_version` 3 and older files are dropped once.
- [x] Theme picker as cards with colour orbs (4058d29210).
      `ThemePicker.tsx` (two cards to a row): omnia's own shows a light and a dark orb (with the accent and backgrounds
      picked), each VS Code theme one orb in its mode, the selected ringed in the accent, an Import card last (a
      .vsix with several themes shows its themes as cards to choose from). The orb's colours and gradients are
      `ui/src/lib/themeOrb.ts` (`themeOrb`: background, accent and the first of link, sidebar, widget that stands out,
      as on the phone), drawn with CSS radial gradients. Right-click an imported theme's card removes it (the phone's
      long press).
- [x] Empty views explain how chats get there; no Delete account (715d8397f1).
      `ui/src/lib/emptyList.ts` with the phone's strings (long presses turned into right-clicks, Send later's hint names
      its button), drawn by `EmptyList` in `RoomList.tsx`; not shown with a network or filter chip on (then it says
      "Nothing here."). The desktop never had a Delete account row.
- [x] New chat with someone new on a bridged network (provision's resolve_identifier, create_dm, search, contacts)
      (b01511df3d).
      Pure parts and the phone's tests in `core/src/omnia/new_chat.rs`; the calls in `BridgeLogins` /
      `server/bridge_login.rs`; `core/src/matrix/new_chat.rs` keeps a network's contacts and merges them with the
      network's search; New chat's "New chat on a network" button (`NewChat.tsx`, shown when the server has the
      provision service and a network is logged in) picks a network (none to pick with one), takes a number or username
      (350 ms debounce), lists contacts and results, a "Message ..." row, and shows the phone's friendly errors. Unlike the
      phone it waits up to 15 s for the room the bridge made to reach this device before opening it. `resolve_identifier`
      is there but nothing uses it yet (the phone doesn't either). Not tried against the real bridges.
- [x] Chat details: omnia's header (name, photo, network badges, phone number), Mute / Search / Open in app, the bridge
      bot left out of members, no Invite or Report for bridged chats, Leave explains it's only in omnia (d33c19b7e9).
      `core/src/omnia/chat_info.rs` (phone number from a WhatsApp ghost, people count, open-in links, with the phone's
      tests) feeds `RoomDetails`; `ui/src/lib/chatInfo.ts` and `ChatDetails.tsx` show, for a bridged chat, the chat's
      own name and photo with every network's badge, "WhatsApp · +61..." (click copies the number), Mute / Search /
      Open in <app> (the desktop opens the chat's `wa.me` / `m.me` link, else the network's website, in the browser),
      an omnia card (Hide, Rename in omnia, Use the original name) and a Leave that says it only leaves omnia. The
      bridge bot is out of the member count and list. Search opens the message search for this chat
      (`openChatSearch`). The "Encryption" row only shows when on (no "Not encrypted"). Left out: Pin in the details
      (the desktop's details have no favourite switch; Pin is in the chat menu) and Invite / Report room (the desktop's
      details have neither).
- [x] Search inside a chat (d33c19b7e9's Search, 97b91ea7ab).
      The ⋮ menu's Search, the details' Search button and Ctrl+F open a search pane in the side pane (`ChatSearch.tsx`,
      `chatSearch.ts`): the core's `search_messages` over the chat's rooms (the SDK's index and the server's /search,
      so a merged chat's every room), results sorted newest first across the pages loaded, words marked, more on
      scroll, a click focuses the message (`openRoomAt`). Ctrl+F was already the message search scoped to the open
      chat; it is now the pane, and the overlay search of every chat's messages is on **Ctrl+Shift+F** (and the
      Messages tab of Ctrl+K). The core keeps one search at a time, so a global search made meanwhile makes the
      pane start again when it next loads more. Not run against the real server.
- [x] No "Report" for bridged people's messages or chats; profile changes are bridge noise (1a511b9120, 6d29e9e093).
      Only the 1a511b9120 parts: `MessageActions.report` is off for bridged people's and bridge bots' messages, and
      `is_bridge_housekeeping` treats every profile change as noise. The desktop's chat menu has no Report for a room, so
      there was nothing to hide there. 6d29e9e093 (the menu grouping) is another item.
- [x] Chat menu grouped, only the read/unread that applies (6d29e9e093).
      `ui/src/lib/chatMenu.ts`: Select, read/unread, Pin, Mute; Archive, Low priority, Folder, Remind me, Hide;
      Rename, Change photo, (Reset), Merge, (Unmerge), Settings (opens the details pane); Report (not for bridged
      chats; `report_chat`, Matrix's room report) and Leave, thin dividers between the groups. Tested in `chatMenu.test.ts`.
- [x] Timed mutes (`muted_until`): an hour, 8 hours, a week, always (78b16e6ae5).
      `core/src/omnia/muted_until.rs` (`MutedUntil`, `MuteDuration`, the phone's test cases), kept in a `Store`
      (`OmniaData.muted_until`, live-synced). `Omnia::mute_chat` mutes every room and records the ends in one write;
      `run_mute_expiry` (a task of the session) restores the default for due rooms on start, whenever the store changes
      (each live sync refresh) and by a timer for the next end, retrying every minute if a room can't be done. Menu:
      "Mute…" asks For 1 hour / 8 hours / 1 week / Always; "Unmute (muted until 18:30)". The details pane's Mute and the
      selection bar still mute "always". Not run against the real server; the phone's alarm (app closed) has no
      equivalent: a closed omnia ends them next time it starts.
- [x] Swipe a chat to mark it read/unread or archive it (touchpad swipe) (ac674fc53c).
      `ui/src/lib/swipe.ts` and `RoomRow` in `RoomList.tsx`: wheel events with `deltaX` (not a mouse wheel's lines,
      not Shift+wheel, only when mostly sideways) drag the row; past 90 px the background turns on with a tick; the
      action runs when the events stop (140 ms) and the touchpad's momentum is ignored for 0.5 s. Right (fingers
      moving right) marks read/unread and springs back, left archives or unarchives. Not on folders, invites, pinned
      circles or while selecting. Not tried on a real touchpad: the direction follows natural scrolling (content
      follows the fingers); with it off the two swap.
- [x] Hidden reached by holding (here: double-clicking) the list's title, not from the rail's picker (13128df0de).
      Double-clicking the title in `Inbox.tsx` opens Hidden (the desktop's title has no menu to add an item to). Hidden
      is off the rail by default and not in its right-click picker unless it's on the rail already (`railViews.ts`: a
      rail nobody has chosen yet starts without it; one that was chosen and still shows it keeps it). People who had
      only the default rail lose Hidden from it.
- [x] Settings → Notifications: a master switch, a row per network, the muted chats with Unmute (6195147d26).
      `NotificationSettings.tsx`: "Show notifications" (the master switch), a row per network with chats (level from
      `network_notifications`, sound, Try), then "Chats": the one-to-one and group defaults (set for encrypted and
      unencrypted rooms alike, `core/src/matrix/notification_defaults.rs`) and the chats muted by hand (every joined
      room whose own push rule is mute, each with Unmute; merged chats' rooms are listed separately, as on the phone).
      No end time is shown: timed mutes (`muted_until`) are another worker's, so those rooms show as plain "Muted".
      "Other chats" and "Reminders" keep their sound rows as the message sound. The Accounts list's bell is filled /
      outlined / slashed for all / mentions / off (`bellIcon`, `Icon`'s new `filled`), its label names the level. Left
      out: the phone's Android channel, troubleshooting and push provider (no desktop meaning), and the calls, @room
      and invitation switches. Not tried against the real server.
- [x] Multi-select in the chat list and in a chat (4f06f32b4a).
      List: "Select" in a chat's menu or Ctrl/Shift+click (Shift takes the range) picks chats (`chatSelection.ts`, the
      phone's `OmniaChatSelectionPresenter` rules: read when at least half are unread, the rest unless all already
      have it); a check over the avatar, `SelectionBar.tsx` in place of the title bar, Esc ends it, no swipes
      meanwhile; pinned circles can be picked too, folders and invites can't. Each action is the chat menu's call per
      chat. Chat: "Select" in a message's menu or Ctrl+click (`messageSelection.ts`, `MessageSelectionBar.tsx`): Copy
      (oldest first, "Name: " when several senders), Forward (one message at a time, oldest first), Delete (only when
      every message's own `messageActions.remove` is true, confirmed first, one `removeMessage` each); an album is
      its pictures. Differs from the phone: Delete is one call per message from the UI, not a core batch.
- [x] Link previews from the bridges' `com.beeper.linkpreviews` before asking the homeserver (a0ef40a48e).
      `core/src/omnia/link_previews.rs` (the phone's parser and URL rules, its test cases), the entry's `linkPreviews`
      (bridge's, `[]` = no card, an encrypted `beeper:image:encryption` image served through the media registry as
      `imageMedia`) and `linkPreviewUrl` (first link of a text message with no bridge key; not matrix.to, not a reel).
      `matrix/links.rs` asks the homeserver for the rest: at most 3 at a time, a failure (or previews off) asked again
      after 10 minutes, a card needs a title or description. Only plain text messages, not deleted ones. Not tried against
      the real server.
- [x] Find chats to merge: a review of likely merges, merged in one write (a58afd68d6).
      `core/src/omnia/merge_review.rs` (`merge_review_groups`, the phone's test cases and more), `MergedChats::merge_all`
      and `SettingsChange::MergeAll` (one account data write), the `merge_review` command (the chats as last arranged,
      with omnia's names and the server's networks, hidden chats out). The list's ⋮ menu has "Find chats to merge"
      (`MergeReview.tsx`): tick boxes, Merge, "Not the same" (kept in the UI's localStorage, this computer only).
      Not run against the real server.
- [x] Toasts don't repeat a bridged DM's name ("Andy: …" under "Andy") (b654c3865e).
      `decide` in `core/src/omnia/notification_rules.rs`: marked direct (already) or, for a bridged sender, a chat named
      after them is a DM; the sender's picture is used when the room has none. Android's shortcut part not ported.
- [x] Make task: a message's text (or caption) to To-Do's quick add, with who sent it and a link back (0b190fe4f8).
      "Make task" by Copy text in the message menu; `app/src/todo.rs` starts the desktop To-Do (todo-windows: the
      per-user `%LOCALAPPDATA%\To-Do`, else Program Files; todo-arch: `todo-desktop` on the PATH) with `--quick-add
      --text --from --link`, which a running To-Do takes through its single-instance plugin (added to both To-Do apps
      on 2026-11-17). The link is the phone's `matrix:roomid/<room>/e/<event>` (the message's own room in a merged
      chat); To-Do shows it in the notes as "Open in omnia", and omnia now registers itself for `matrix:` links
      (`app/src/links.rs`, tauri-plugin-deep-link: the installer and each release start, which covers the AppImage) and
      opens one at the message. "To-Do isn't installed on this computer" when it isn't found. Not tried on Windows.
- Not ported: pull to sync (the desktop has no pull gesture; the sync restarts by itself), notification shortcuts
  (Android only), the bottom bar's sync (the desktop's rail of views is its own; see ACCOUNT_DATA.md `bottom_bar`).
  Second batch: the delivery check (reads other apps' Android notifications), notification shortcuts and status bar
  logo sizes (Android only), the message menu lifted over a blurred chat (the desktop's right-click menu and hover bar
  are its own), analytics (the
  desktop never had any).

Third batch (2026-11-22, omnia-android `a58afd68d6..b10ecdb88d`):
- [x] Snooze: a reminder that hides the chat until its time or a newer message, then brings it back unread at the top
      (e2f8022377, b10ecdb88d).
      `core/src/omnia/reminders.rs` (`snoozed_at`/`returned`, `hides_chat`, `snooze_action`, the phone's cases),
      `arrange.rs` (left out of every list but Reminders; sorts at the snooze's time once due; `ChatRow.snoozed`;
      `Settings.now`; `Arranged.snooze_actions`), `core/src/matrix/snooze.rs` (marks the chat unread and `returned`, or
      removes the snooze, checked against the stored reminder so two devices change it once; retried after a failure; a
      15 s tick wakes the list), the toast says "Snoozed chat is back". Menu: `chatMenu.ts` `snoozeItems`. Differs: it
      only comes back while omnia runs. Not tried against a real server.
- [x] Typing in the chat list rows (e2f8022377).
      `core/src/matrix/list_typing.rs` (`watch_typing`, `CoreEvent::ListTyping`) for the rows on screen and the pinned
      chats, `ui/src/lib/listTyping.ts` (the phone's texts), `RoomList.tsx`. Not tried against a real server.
- [x] New chats with no messages wait at the bottom (357305a900). `message_times.rs` `fill_in`; an invite keeps its time.
- [x] One account data write per selection; the selection bar's mute lengths and snooze (b10ecdb88d).
      `SettingsChange::SetReminders` / `ArchiveAll`, `chatSelection.ts`, `SelectionBar.tsx`. Pin, read and low priority
      stay one call per chat (Matrix settings, not account data).
- [x] Chat search matches use the theme's find colours (b10ecdb88d): `.vscode-theme .chat-search-row mark`.
- [x] Crisper chat list, tailless grouped bubbles, tinted dark mode (a150f1141a).
      `tokens.css` (the phone's tinted dark values; `--radius-bubble` 20, `--radius-joined` 6), `Timeline.css` (no tail;
      joined corners on the sender's side), `RoomList.css` (name 15 px as before, the phone's 17 over 15 step kept; regular when read), `NetworkBadge.tsx` /
      `Avatar.tsx` (about 18/52 of the avatar). Not seen running.
- [x] Folder and merged-chat fixes from faef5af4f3 the desktop shared: `room_mutes` unmutes only chats that were in a
      muted folder; deleting a folder drops its hidden mark; rooms in hidden folders count as hidden in a selection; a
      merged chat's archive/reminder/snooze count on any of its rooms. New messages in a merged chat go to the room of
      the latest real message (not a bridge bot's notice); send later goes to the replied message's room or the Send
      via room (`scheduleRoom`); kept media is fetched when a message first seen without wanted media is seen again
      (`kept.rs`), and a failed kept write is retried. The rest had no desktop equivalent or was already right.
- [x] People: unified contacts, one entry per person across networks (e2f8022377, 571506119f, faef5af4f3).
      `core/src/omnia/people.rs` (the phone's `omniaPeopleGroups`, `groupedIntoPeople`), `core/src/omnia/contacts.rs`
      (account data `contacts`, live-synced), `View::People`, `ChatRow.person`, `phone_number_in` in
      `merge_suggestions.rs`, `SetContactName` / `LinkContact` / `SeparateContact`. UI: People is a rail view (on by
      default); a person's row shows a chip per network's chat; a click opens `ContactCard.tsx` (Message, Rename, Merge,
      Add a chat, Not this person). Differs: a dialog, not a bottom sheet. Not tried with real bridged accounts.
- [x] Delivered and not delivered marks on your messages (e2f8022377, faef5af4f3).
      `core/src/omnia/delivery.rs` (the phone's `OmniaDelivery`, receipts per room), `matrix/timeline.rs`
      (`EventEntry.delivery`), `Message.tsx` + `lib/messages.ts`. The newest own message shows a filled check while
      delivered and unread; a refused one "Not delivered". Needs omnia-server's `omnia delivery-status-setup`.
- [x] Ask before sending on another network than the other person last wrote on (c79ffe03e3).
      `merged_timeline::latest_incoming_room`, the `sendVia` event's `latestIncoming`, `lib/merged.ts` `sendViaWarning`,
      `Composer.tsx` (Send via theirs / Send via ours anyway / Cancel). Typed messages only, not files, replies or edits.
- [x] Merged chats: pinned, threads, media gallery and a notification's message across rooms (edd996d9a4, 4738e596a3):
      already so (the gallery reads the merged timeline; `open_room_at` looks in each room).
- [x] Forward: a dropped caption goes as its own message; the WhatsApp status room isn't offered (ab12671137).
      `links.rs` `split_caption`, `arrange::every_chat`. Share sheet and Direct Share are Android only.
- [x] Login browser sends each field's pattern and request URL regex (2f3c7b56f6). `bridge_login.rs`.
- [x] Clear a chat's toast when it's read on another device (9642910f12).
      `notifications.rs` `run_read_check` also listens to room-info updates (read receipt, unread marker); a toast stays
      at least 3 s. Linux now closes the notification (`os/src/linux.rs`, `close_async`); Windows already removed the
      group. Not tried against a real notification daemon.
- [x] Device relay: clipboard sync and calls on the other phone (db1f7dacbd, a1d7c2a55f, e7070eb702, cd83539e41).
      `core/src/omnia/relay.rs` (texts, binary media metadata, echo hashes), `core/src/matrix/relay.rs` (to-device
      listener, server relay & `/relay/blob` calls), `os/src/clipboard.rs` (Windows change counter, sensitive formats,
      `CF_HDROP` read/write), `app/src/relay.rs`, `app/src/desktop.rs` (Settings → This computer). Clipboard sync is off
      by default; auto-copy and image/file sync (up to 20 MB) are on by default when enabled; private/password-manager
      clips aren't sent (Windows' clipboard formats, KDE's password manager hint). Incoming text, images, and files are
      auto-written to the clipboard (or offered with Copy/Save to Downloads). Calls on the other phone are on by
      default, receive only: ringing, then missed. No Call back. Not tried on Windows or against the server's relay.
      A copy that can't be sent because the server can't be reached is tried again for about 9 minutes, until there's a
      newer copy or an item arrives (`CopyOrder`, `clipboard_retry_delay`, `server::is_temporary`; only in memory). One
      over a limit (100,000 characters, the size limit, 2,000 files) says so (`relay::cannot_send`).
- [x] Account data: fresh server state before writes, refused writes, rollback (702cc5b754, 3a3194b456).
      `Store::update` already fetched the server's copy; now it falls back to this computer's store, refuses the write
      if that fails too, and undoes a failed write (`Remote` trait, tested with a fake). `mute_chat` works per room.
- [x] Notifications: a chat with no photo shows the sender's picture (ce3dc9f8e5): already so; the phone's test added.
- [x] People on the desktop's three panes (a desktop redesign of the ported view, 2026-11-22).
      The contact card is the side pane's `contact` kind (`ContactCard.tsx`, `lib/panes.ts`, `SidePane.tsx`): clicking a
      person opens their newest chat and the card, which follows later clicks while People is the view and closes with
      Esc or X, on leaving People, or when the person is hidden. The chat header shows `NetworkTabs.tsx` for a person
      with 2+ chats in any view (`arrange::person_of`, command `person_of`). People is sorted A–Z in the UI
      (`lib/people.ts`: accents and case ignored, letter headers, "#" last) with a filter box (`PeopleFilter.tsx`, Esc
      clears); other views keep the core's order. Right-click on a person (`lib/personMenu.ts`, shared with the card):
      Rename, Merge chats, Add a chat, Not this person (submenu), Hide (all their rooms). Not seen running.
- Not ported from this batch: the phone's stable/nightly CI channels (928ef394a3 and after; the desktop's releases are
  its own), Direct Share and the share sheet, the delivery check, and sending calls or clipboard from Android.

### Desktop-native pass (2026-11-22)

An audit found features that copied the phone too literally (gestures, one-at-a-time menus, full-screen pickers).
First batch done (in code and Vitest, checked in headless Chromium with the fake core; not on Windows):
- [x] Chat list: hover buttons on a row (Mark read/unread, Archive, Snooze), keyboard focus through the list, the
      shortcuts above (`lib/chatShortcuts.ts`, hints in the right-click menu), Hidden chats in the list's ⋮ menu and in
      Ctrl+K (the title's double-click stays), the touchpad swipe kept as an extra.
- [x] Context menu with real submenus (`ContextMenu.tsx`, `lib/menuNav.ts`): open on hover (180 ms, a safe triangle)
      or Right/Enter, Left/Esc close the deepest, flip at the window's edge. Mute, folders, Remind me, Snooze, Not this
      person and the selection bar use them.
- [x] Messages: the hover bar's React opens a favourites popover with the composer's anchored emoji picker (also the
      message menu's "+"), and Edit, Forward and Thread buttons when allowed; keys on the hovered message
      (`lib/messageKeys.ts`); Shift+click picks a range of messages.
- [x] Chat header: Search, Pinned, Threads and Details as icon buttons (`lib/headerPanels.ts`), pressed while open,
      hidden under 700 px.
- [x] Removals: a hover ✕ on favourite reactions (a click no longer removes one) and imported themes; "Click to install".
- [x] The mouse wheel scrolls the sideways rows (pinned chats, statuses, filter chips; `lib/sideScroll.ts`), and the
      chat list is resized by dragging its right edge (arrow keys when focused, double-click resets; 260 to 600 px, the
      chat keeps 360 px; kept in localStorage; `lib/listWidth.ts`, `ListResizer.tsx`). Checked in headless Chromium.
- [x] Settings as a desktop screen (replaces the 560 px modal of "Settings in Telegram's style"): fills the window, the
      sections in a sidebar with the profile and a search at its top (focused on open), the page on the right (max
      720 px, scrolls on its own); one column with a back arrow under 700 px. X or Esc closes (Esc first closes what's
      open inside, clears the search, goes back). Search: `components/settingsIndex.ts` (section, label, keywords,
      anchor; `setting-<anchor>` ids on the pages), a result opens the section, scrolls to it and flashes it.
      `lib/settingsNav.ts`: Ctrl+, opens Settings from anywhere (or focuses its search), Ctrl+F in Settings searches it.
      Restyled for a desktop (the first version kept the phone's look at full size): a compact sidebar (34 px rows,
      small icon tiles, an accent bar on the open section); the page left-aligned under a 24 px title; settings as
      rows in grouped lists (label and description left, control right, thin lines between rows) with the group's
      heading and note outside the box; 32 px selects, buttons and a segmented light/dark control; Notifications'
      networks as a table with column headings and a ▶ Try button; Account's photo, name and ID as a row; the theme
      cards as many to a row as fit. Checked in headless Chromium, light and dark, wide and narrow.
- [x] Folders open in place; drag and drop in the chat list. `arrange.rs` sends a folder's chats with its row
      (`FolderRow.chats`, list order); `ui/src/lib/folderOpen.ts` (open folders kept in localStorage
      `omnia.openFolders`, Left/Right/Enter), `chatDrop.ts` (what a drop does), `chatDrag.ts` (mouse-based: ghost,
      auto-scroll, Esc cancels), `DragGhost.tsx`. A pinned folder circle opens its folder (its row goes first). Drops: a
      chat on a folder moves it in, on the pinned circles pins it, from a folder onto the plain list takes it out; a
      selected chat drags the whole selection. The full-list folder view is gone from the UI (the core's `open_folder`
      selection and the command's `folder` argument remain, unused). Not done: reordering pinned circles (the phone
      orders them by newest message; neither side uses the tag's `order`) and folders (the array's order doesn't show
      in the inbox). Checked in headless Chromium only.
The desktop-native pass's list is done.

### Desktop polish (2026-11-23)

From a UI review of the restyled Settings and the main window, in this order:
- [x] Settings: Updates and Report a problem are rows of About omnia (a Check now / Install and a Report… button),
      not sidebar rows that acted at once; search finds them there. The sidebar's coloured tiles stay.
- [x] Colour fixes: the date and time boxes follow light or dark, no `--text-primary`, only error toasts get the red
      stripe (`showToast(text, error)`; `showError` for failures, "Couldn't …" ones too), badges, the newest-message
      button and warnings use the theme's tokens (`--on-accent`, `--critical`; `--on-badge` under imported themes).
- [x] Settings and Accounts as buttons at the bottom of the rail (Accounts: a plug with the health dot at its corner,
      the panel opens beside the rail; the views and networks scroll above them); the chat list's health dot is gone
      and its ⋮ menu is the context menu (keys, Esc, no closing when the pointer leaves).
- [x] The network tabs (a person's chats) on their own bar under the chat header, so the name and ⋮ aren't pushed out
      when the contact card is open; the wheel scrolls the bar sideways.
- [x] Keyboard: Up/Down and Enter in Settings search (Enter opens the result, clears the search and focuses the
      setting's control), a ✕ to clear it, and a focus ring for Tab across the app (`:where(...)` in `base.css`, so a
      component's own focus style still wins).
- [x] Wide windows: the messages and the message box keep to 960 px in the middle (`--chat-width`, as padding so the
      scroll bar stays at the edge).
- [x] Smaller polish: Settings' page is a size container, so under 640 px of page (a window snapped to half a
      screen) the networks table and the colours wrap, and its side padding shrinks; icons for Other chats and
      Reminders, a "Try" column heading, no ▶ for Reminders; Save as a new theme beside Reset (its name form under the
      Colours heading); the colour swatches start in one column, with a colour picker beside the # box; the chosen
      theme card has an accent border; the side pane's cards, selects and action tiles in Settings' style (bordered,
      lines between rows, 72 px avatar); "Pick a chat" lists Ctrl+K, Ctrl+Shift+F and Ctrl+,.
      Checked in headless Chromium with the fake core only, not on Windows or WebKitGTK.

### GIFs and pasted emoji (2026-11-10)

- **GIF picker** (the phone's comes from its keyboard, Gboard): the composer's GIF button opens trending GIFs and a
  search from KLIPY (Tenor's public API shut down on 2026-06-30). `core/src/gifs.rs` asks KLIPY from the app (its
  rules forbid a proxy), with a random per-computer `customer_id` and the language's country as `locale`;
  `ui/src/components/GifPicker.tsx` shows them in two columns in KLIPY's order, the previews (`sm` WebP) loaded straight
  from `static.klipy.com` (allowed in the CSP), "Search KLIPY" in the box as KLIPY requires. Clicking one downloads the
  `md` GIF (`sm` if over 6 MB) and sends it as a picture, as a reply if replying. The key is built in from the
  `OMNIA_KLIPY_KEY` secret; not yet tried with a real key.
- **Pasting from Omarchy's emoji picker**: it copies the emoji as `text/plain` only and presses Shift+Insert, which
  GTK 3 (so WebKitGTK) reads as Latin-1 or not at all. `ui/src/lib/plainPaste.ts` decodes such a paste again, or for an
  empty one asks the core for the clipboard's `text/plain` (`commands::clipboard_text`), and types it in.

### VS Code colour themes (2026-11-07, issue #1)

Like omnia-android's (6004f1085f and 09cd7039aa): Settings → Colours and chat style → Colour theme offers omnia's own
colours, the built-in Dracula PyCharm (T3 Code's), the synced theme if it wasn't imported here, the imported ones
(right-click to remove) and Import… (a theme's `.json` or an extension's `.vsix`; one with several themes imports them
all and asks which to use).
- Reading and mapping (`ui/src/lib/vscode-theme.ts`): JSONC, `include`s, `tokenColors` given as a path, `.vsix`
  (fflate; `contributes.themes`, `%key%` labels from `package.nls.json`), `type` → `uiTheme` → luminance under 0.18.
  The keys are mapped onto the page's tokens as the phone's `OmniaThemeRoles` does (fallback chains, translucent
  colours over the canvas, text kept readable), plus theme-only tokens (`--sidebar`, `--code-bg`, `--placeholder`,
  `--link`, `--input-border`, `--button`, `--text-selection`, `--caret`, `--scrollbar`, `--find-*`) used by
  `ui/src/theme/vscode.css` under the root's `vscode-theme` class. A theme forces its mode (and the title bar's);
  the colours picked in Settings still go over it. Colour mixes are in sRGB (the phone's `lerp` is in Oklab), so
  derived shades can differ slightly; the theme's own colours are the same.
- Sync: `appearance`'s `theme` (`core/src/omnia/appearance.rs` keeps only `name`, `type`, `colors`, `tokens`,
  `dark`). Since 2026-11-19 the imported themes sync too, in account data `themes` (`core/src/omnia/theme_list.rs`,
  `SettingsChange::AddThemes`/`RemoveTheme`, at most 100; `ui/src/lib/themes.ts` reads it): importing or removing one
  does it on every device. The files imported here, with their full `tokenColors`, are still kept in `themes/` in the
  data folder (`core/src/matrix/themes.rs`) for the highlighter; the ones imported before were added to the account's
  list once (the `synced` marker file there).
- T3 Code mobile's themes (2026-11-19, the phone's 58556044c4): T3 Code, T3 Chat, Grove, Ocean, Ember, Iris built in
  (`ui/src/lib/t3-themes.ts`, generated from the phone's `OmniaBuiltInThemes.kt`), each with a light and a `dark` half:
  such a theme follows the light/dark setting instead of forcing a mode (`themeInMode`, `forcesMode`), and its card
  shows a light and a dark orb. Material You can't be built here (no wallpaper colours): a synced one shows as the
  phone's colours.
- Save as a new theme (2026-11-19): a button under the theme cards asks for a name and saves the selected theme (or
  omnia's own colours, with a light and a dark half) with the colours picked below written into it, on every device
  (`savedTheme`/`saveAsTheme` in `ui/src/lib/themes.ts`, ACCOUNT_DATA.md `themes`), then selects it and clears the
  picked colours, so nothing changes on screen. The bubbles go in omnia's own keys `omnia.myBubble`/`omnia.otherBubble`
  (read here and on the phone, whose `OmniaThemeRoles` has `myBubble` since then). The same name as an imported one
  replaces it; a built-in name is refused. Tests check it looks the same (Dracula PyCharm, T3 Code, omnia's own).
- Code blocks (`ui/src/lib/highlight.ts`): Shiki with its JavaScript regex engine, loaded on first use, ~55 common
  grammars (each its own chunk), only while a theme is selected. A theme imported here uses its own rules; one that
  only arrived by sync gets rules made from its resolved `tokens`. The `language-…` class stays.
- Tests: Dracula's real theme file (`ui/src/lib/testdata/`, MIT) gives the issue's colours; JSONC, a partial theme,
  a `.vsix` with an `include`, the synced form, highlighting. Seen in the fake core in headless Chromium; not yet on
  Windows or with a theme synced from the phone.

### The owner's fixes (2026-11-07)

- **Right-click blacked out the app on Windows 11**: the Mica rule made every child of `#root` and `.inbox` but the
  rail opaque, so the menus' and dialogs' see-through backdrops (and the toast) were painted with the background
  colour. Only the screens and the chat pane are now (`ui/src/theme/base.css`); dialogs dim the app again.
- **Hidden chats and folders (every synced type) across devices**: a change made here was written over this
  computer's copy, which could be behind (the 60 s settle time after a write here skipped the phone's pokes; a lost
  poke waited up to 5 min), so it could undo the phone's change. Now `Store::update` fetches the type from the server
  just before changing it, and pokes and polls fetch from the server too (never stale, so no settle time); only the
  offline start-up read uses the local store. The live test covers the phone's hide, folder and hidden folder
  arriving, and a change here just after the phone's keeping both. Spec: ACCOUNT_DATA.md's "Settle time".
- **Volume slider** on the video player (beside mute, opens on hover): synced as the new `playback` type
  (`core/src/omnia/playback.rs`, `ui/src/lib/playback.ts`; written once the slider settles). Voice and audio
  messages play at the same level (never muted). omnia-android doesn't read it yet.
- **Updates in the app**: Settings → About → Check for updates / Update and restart, and a quiet check 30 s after
  start and every 6 h that shows "omnia x is out. [Update] ✕" over the chat list (`ui/src/lib/updates.ts`).
- **Chats out of order** (2026-11-08): a chat whose latest event wasn't a message (a join, a bridge's housekeeping)
  and that omnia's server's room map didn't give a time took the time of the chat above it in the SDK's order, which
  that housekeeping bumps, so it jumped up the list. Ported the phone's `OmniaMessageTimes`: each chat's last message
  time is kept on this computer (`message_times.json` in the SDK's store folder; `core/src/omnia/message_times.rs`,
  `core/src/matrix/message_times.rs`), chats neither it nor the server knows are looked up in their timeline (5 pages)
  in the background, and a chat the server knows without a message time goes last, as on the phone. Not yet seen
  with the owner's account.
- **"Alex Rivera" pinned twice** (2026-11-08): the SDK's room list can list a room twice after a race in its
  updates (element-x-android#5031; the phone drops repeats before arranging, the desktop didn't), which showed one
  chat as two pinned circles (`arrange::tests::a_room_the_sdk_lists_twice_is_one_pinned_chat`). Now each room counts
  once (`arrange::without_repeated_rooms`), and the log warns with the repeated room ids. Not yet confirmed that this
  was the owner's case: two separate rooms with that name, both pinned and not merged, also show twice (as on the
  phone); the warning settles it.
- **Hidden folder's chats in the inbox** (2026-11-08, not fixed): the desktop's hidden logic is the phone's
  (`HiddenIndex`), and nothing in code puts a hidden folder's chat in the inbox. Stored data that would: the room is
  also in an earlier, unhidden folder (it's that folder's), the chat moved to a new room the folder doesn't list, or
  `hidden.folders` names a folder id that no longer exists (`hidden::tests::a_hidden_folders_chat_shows_...`). The
  log now says which (`Hidden folders: ...`, from `hidden::hidden_folder_report`, ids, names and counts only).
- **Still doubled chats and hidden chats in the inbox** (2026-11-08, after the two entries above): one cause fits
  both. The chat list reaches the window as diffs; if the window missed one event, or a diff was made from a list
  with a repeated row id (`diff::keyed` matches by id, so `[a, a] -> [a]` kept the second `a`), every later diff
  landed on the wrong rows for good: rows twice, and rows the core had dropped (newly hidden chats) still there.
  Nothing noticed. Now each `chatList` event has a `seq` and the row `length`; the window asks for the whole list
  (`resend_chat_list`, logged as "The window's chat list was out of step (...)") on a gap, a wrong count or a
  repeated id, and `diff::keyed` sends the whole list when ids repeat (the core logs "The arranged chat list has
  rows more than once"). Not yet confirmed with the owner's log; if the chats still show after this, the log lines
  above and the `Hidden folders:` line say which case it is.
- **The 404 "Account data not found" every 5 min**: the SDK logs it without the request (its `send` span is
  info-level, filtered out). It's a type no client has written yet, which the poll fetches every time; harmless (the
  value stays). The log now names each such type once a session (`... isn't on the server yet`).
- **A crashed web view left the window dead** (2026-11-10; opening a reel did it on Windows, while toasts still
  came): `app/src/webview_recovery.rs` reloads the page when its process dies or hangs (WebView2's `ProcessFailed`,
  WebKitGTK's `web-process-terminated`) and restarts omnia if WebView2's browser process exits. What makes the reel
  crash it isn't known yet.
- **Voice messages crashed the Linux web view** (2026-11-10, an Instagram voice message, build 33's crash report
  `2026-11-10/020949-23bd3b`): the AppImage carried GStreamer's core libraries (the host's 1.28) but none of its
  plugins, so the web view loaded the distro's, built for another GStreamer, the first time it played audio. Now the
  AppImage carries its own (`bundleMediaFramework`; `.github/omnia/gstreamer-plugins.sh` picks 34 plugins, with
  gst-libav for AAC voice messages and H.264 video, unpacked into a local sysroot) and ignores the distro's. Checked
  on Linux: AAC and H.264 decode to the end with only the AppImage's libraries. The AppImage grew from 127 to
  196 MB. The crash itself wasn't reproduced (the owner's distro is unknown); the .deb uses the system's GStreamer
  and wasn't affected.
- **Crash reports send themselves** (`app/src/crash_reports.rs`): the last run's panic at start (kept for the next
  start if offline), and a web view crash as it happens (at most one per 10 min), each with the recent logs. The
  start-up "report the crash?" prompt is gone. Read them on the server with `sudo omnia bug-reports` (on the server).
- **Chat list pictures of bridged DMs** (2026-11-10, e.g. a Messenger DM): a chat with no room picture of its own now
  shows the other person's (the one non-bridge-bot hero, else their member avatar), like Element; before, only the
  room's own picture was used, so such chats showed initials in the list while the person's picture showed in the chat.
- **Composer** (2026-11-10): the emoji button sits inside the message box on the right; "GIF" is an outlined tag
  centred in its button; the text formatting button (Aa) is off unless Settings → Writing turns it on (this
  computer's, `omnia.formatButton`); the shortcuts work either way.
- **Reels opened but didn't play** (2026-11-10, owner, Linux build 35): Instagram reels come through the bridge's
  direct media, which ignores `Range`, so `omnia-stream` downloads them whole (`Omnia::media`); that path answered
  `application/octet-stream` (plain media's type isn't registered), which `<video>` won't play, so the player never
  started. Checked on the owner's PC: the reel is H.264/HE-AAC MP4 with the index first, and the AppImage's GStreamer
  decodes it. Now the whole-file answer sniffs a video type (`media::sniff_video`, MP4 unless WebM or Ogg). Not yet
  confirmed in the app. H.265 decodes with gst-libav (avdec_h265); AV1 didn't (gst-libav
  leaves out libavcodec's dav1d), so the AppImage now also carries gst-plugins-bad's `aom` (av1dec, with the libaom
  WebKitGTK already brings). Not yet checked with an AV1 file.
  **Still didn't play (2026-11-26, owner, Linux):** the real cause was that WebKitGTK's media player won't load a custom
  scheme at all: for `omnia-stream://` it fails with `FormatError` (MEDIA_ERR_SRC_NOT_SUPPORTED) before asking for any
  bytes (only a 1445-byte MIME sniff came), whatever the codec, so no video ever played on Linux. Reproduced on Linux
  against the test server; the same bytes played from `blob:` and `http://127.0.0.1`. Now the Linux app serves videos
  from a local HTTP server (`app/src/stream_http.rs`, `127.0.0.1:<random port>/<per-run secret>/<server>/<media id>`,
  the main window asks for it with the `stream_base` command, not an init script, which would reach sign-in windows too), which answers through the same `stream::answer` as the protocol, so
  Range streaming still works. The server logs showed the Instagram bridge's direct media answers every reel with the
  whole file (200, Range ignored), so reels take the whole-download path either way. Voice messages and Telegram comments' `<audio>`/`<video>` failed
  the same way on `omnia-media://` (FormatError, no bytes asked for; Opus decodes fine over HTTP), so they're served
  at `<base>/.media/<omnia-media path>` on the same server. Windows keeps the protocols. The update feed's `updates/windows/latest.json` path
  serves both platforms (one manifest, `linux-x86_64` included), so the Linux build's check is right.
- **Old AppImage processes stayed after each update** (found on the owner's PC, 2026-11-11): the restart carried the
  old AppImage runtime's inherited descriptors (its keep-alive pipe, fd 3, and a directory fd on its mount, fd 1023)
  into the new omnia and its web view processes, so the old mount's process lived as long as the new omnia did (and
  each update chained another). The restart now closes every descriptor above 2 before it starts the new AppImage
  (`close_range` in `pre_exec`). Takes effect from the update after the one that brings it.
- **Unread count on the taskbar** can be turned off (Settings → Windows, this computer's `taskbarCount`); the tray
  icon's dot stays.
- **Unread count in the macOS menu bar** can be turned off (Settings → This Computer, macOS only, this computer's
  `menuBarCount`, on by default); the template icon stays.

### Leftovers done (2026-11-04)

- **Network logos on toasts** (`os/src/picture.rs`): a toast's picture is the chat's photo cut round with its
  network's badge over the corner, like the chat list's avatars, drawn with resvg into a PNG (toasts only show files)
  and kept in the cache folder. The logos moved to `ui/src/lib/network-logos.json` so the UI and the badge share them.
  Without a photo the badge fills the picture; Settings' "Try" shows the network's badge.
- **Toast clicks after omnia quit or restarted**: omnia registers a COM toast activator (a fixed CLSID, written
  under `HKCU\Software\Classes\CLSID` and as the app id's `CustomActivator` on every start), so Windows starts
  `omnia.exe -ToastActivated` (in the tray) or calls the running one. Each toast carries its chat (`ToastSpec::payload`,
  JSON in the activation arguments) instead of a closure, so any toast can be acted on. Clicks heard both by the toast's
  event and the activator are acted on once; ones before the window listens wait (`take_pending_chat`); a reply or
  Mark as read waits for the session to restore.
- **Merged chats' side pane**: the pinned messages and threads lists cover every room of a merged chat; each item
  carries its `roomId`, so unpinning and opening a thread go to the right room. Pins from several rooms are ordered by
  the messages' times (when each was pinned isn't known across rooms).
- **Linux cross-builds Windows**: clang, lld and `cargo-xwin` (llvm-21's `llvm-lib`/`llvm-rc`/... linked into
  `~/.local/bin`), and NSIS unpacked into `~/.local/sysroot` (its `makensis` patched to read `~/.nsis`, a link to the
  sysroot's `usr/share/nsis`, as the Debian build has `/usr/share/nsis` built in). A trial cross-build made the NSIS
  installer (about 18 min at 4 jobs). CI now can cross-build Windows on Linux instead of skipping it when the month's
  minutes are short (`pick-runner.sh`); that build has no MSI (WiX needs Windows).
- **CI cancels replaced builds** (2026-11-04): a newer push to main cancels the Linux and Windows builds still
  running for an older one (job-level `concurrency`, so a publish already under way always finishes).

### Phase 7 progress (2026-11-03)

Done:
- **Colours and chat style** (`core/src/matrix/appearance.rs`, `ui/src/lib/appearance.ts`, `AppearanceSettings.tsx`):
  this computer keeps its own copy (`appearance.json` in the data folder, so the colours show before sign-in and
  offline) and reconciles it with the synced `appearance` whenever that's read, the newest `changed_at` winning,
  like the phone's `OmniaAppearanceSync`. The UI overrides the colour tokens only for colours that were picked: the
  accent's shades worked out from the one colour (the phone's `withAccent`), your bubbles from their colour or the
  accent, readable black or white text on any bubble (luminance over 0.5), the dark or light background. Settings →
  Colours and chat style: the phone's presets, Default, a typed `#RRGGBB`, Reset, a preview, Show message times
  (the time inside each bubble).
- **Theme**: Light, Dark or like the computer (this computer's, `desktop.json`); also sets the window's title bar.
  The light tokens are under `:root[data-theme="light"]` now, not a media query.
- **Translation** (`core/src/omnia/translation.rs`, `server/translate.rs`, `matrix/translation.rs`, `ui/src/lib/
  translation.ts`): port of `OmniaTranslator`. Telegram first (`telegram-reactions/translate`, paused for its
  `retry_after`, 10 min after other errors), then Gemini with a key (`gemini-3.5-flash-lite`, the phone's request;
  5 min pause past its limits, 1 min after errors). Texts already in the reader's language go nowhere. The disk cache
  is the phone's format (`translations.jsonl`, sha-256 keys, newest 4000, compacted at twice that). Language
  detection is `rust-py3langid` (langid.py's model, 9 MB, narrowed to ~85 chat languages; whatlang was tried and got
  short Russian and French messages wrong). Settings per computer (`translation.json`: translated chats, outgoing
  languages, closed offers, the target language); the Gemini key in the secret store.
  - The chat screen: the bar (offer card "Translate to …" when the chat's language, guessed from its latest 30
    messages once there are 3, isn't the reader's; "Show original" with "n of m translated by Telegram/Gemini" or why
    not; "Translate my messages into …"; the Gemini key; ✕ stops offering), "Translate chat" in the ⋮ menu,
    "Translate"/"Show original" in a message's menu (one message, any chat, until omnia closes). Others' texts and
    captions (and then their Telegram buttons) are asked for on screen first (an `IntersectionObserver`), then newest,
    in batches of 3, 8, then 12, two at a time; shown "✨ Translated", or pulsing "✨ Translating…". Captions in the
    media viewer too. Outgoing translation covers text, replies and captions, sent as plain text (mentions kept).
  - Chat list previews of translated chats are translated (from the cache, else asked once in the background; the list
    re-arranges at most once a second).
  - Settings → Translation: the language to translate into, the Gemini key.
- **Windows 11 polish**: on Windows 11 (build 22000+, read from the registry) the window is transparent
  (`tauri.windows.conf.json`) with a Mica backdrop showing through the rail of views; the rest stays opaque. Rounded
  corners and snap layouts are Windows' own (the native title bar stays). omnia's accent is used everywhere, never
  the system's.
- Found and fixed: the settings screen never opened. Its own `Switch` component was compiled as Solid's built-in
  `<Switch>` (since phase 4).

Not done, deferred (both in `docs/FEATURES_TO_ADD.md`):
- **The on-device fallback** (the phone's ML Kit). Without Telegram or a Gemini key, a text stays untranslated and
  the bar says why.
- **A custom title bar** (Beeper's): the native one is kept until it can be tried on Windows.
- Nothing of phase 7 has run on Windows: Mica (and the transparent window on Windows 10, which may show through
  for a moment before the page draws), the title bar following the theme. Telegram's and Gemini's answers haven't
  been tried against omnia's server (unit tests and the fake core only).

### Phase 6 progress (2026-11-03)

Done:
- **Bridge logins in the core** (`core/src/omnia/bridge_login.rs`): port of `OmniaBridgeLogin` (steps, fields, cookie
  steps, errors, flow order) and `OmniaNetworkLoginModel` (the login window's state machine), with the phone's tests
  and one more (closing during a QR wait stops the long poll and cancels the login). The HTTP side
  (`server/bridge_login.rs`) talks to `provision` like the phone (11.5 min long poll for QR and emoji steps). One
  difference, on purpose: a computer prefers QR flows (WhatsApp, Telegram, Google Messages: QR first), since the
  phone's app scans the screen; the phone prefers phone numbers and codes because it can't scan itself.
- `matrix/network_login.rs`: one login window per session (`CoreEvent::NetworkLogin` / `NetworkLoginClosed`),
  `login_networks` (the bridges `provision` has; none means bot chats), `open_bridge_chat` (the bot's DM, made once,
  sent `login`, or Messenger's and Instagram's password flows like the phone).
- **Accounts panel** (the health dot, `Status.tsx`): the server row, then every network with its state, chat count
  and notification level, a bell opening that network's All / Mentions and replies / Nothing (synced
  `network_notifications`), and Log in (the login window if `provision` has the bridge, else the bot's chat) or
  Manage (the bot's chat). The banner's "Log in" goes straight to the login.
- **Login window** (`NetworkLogin.tsx`): flow choice with Recommended, forms (field types, patterns, Required),
  QR codes (drawn by the core as SVG, `qr_svg`, black on white), emoji and codes (Copy), waiting with Back, done,
  errors with Try again and "Use the bot chat instead", Discord's pasted token.
- The live test covers the bot-chat fallback (made once, one `login` sent) and opening the window.
- **Website sign-ins** (`app/src/login_web.rs`, pure parts in `core/src/omnia/login_cookies.rs` with the phone's
  `OmniaLoginCookiesTest` cases): a separate private (incognito) window shows the network's page; omnia's commands
  aren't reachable from it. A watcher thread reads it every 2 s and on each page load: cookies through the webview's
  cookie store (HttpOnly too; on its own thread, since it deadlocks on WebView2's UI thread), local storage and
  `extract_js`'s result through `eval_with_callback`. Covers the login window's cookies steps (LinkedIn, Messenger's
  and Instagram's web flows, Google Messages' "Google account" flow; initial cookies set before the page loads,
  hidden steps in a hidden window; sent by themselves at `wait_for_url_pattern`, or with Done), Discord's website
  (the token from its API requests' `Authorization`) and, when the server has no app login for Google Messages,
  the phone's Google sign-in (the cookies sent to the bot after `login google`, then its chat opens).
  - One difference from the phone: a desktop webview has no hook that sees every request (Android's
    `shouldInterceptRequest`), so `request_header` values come from an init script wrapping the page's `fetch` and
    `XMLHttpRequest`. That covers headers the site's own scripts add (Discord's `Authorization`, LinkedIn's
    `csrf-token`), not ones the browser adds itself. `request_body` sources can't be read (nor on the phone).
  - Smoke run on Linux (WebKitGTK): Google's sign-in page loads in the window and the watcher reads its address and
    cookies every 2 s without blocking the app. Not yet tried: a full sign-in, WebView2, and omnia's `provision`.
- **Search** (Ctrl+K: chats, Ctrl+Shift+F: every chat's messages; Ctrl+F is now the open chat's search pane, Tab switches; also the magnifier in the list header):
  - Chats (`arrange::search_chats`): any room's own name or omnia's name for it, without case or accents, merged
    chats as one, hidden chats and invites left out; newest first. Empty: the 8 newest chats.
  - Messages (`matrix/search.rs`): the SDK's index (matrix-sdk's `experimental-search`, encrypted on disk with the
    store's passphrase next to the SDK's stores, filled from the event cache: everything this computer has seen,
    encrypted chats too), then the server's `/search` (`server/search.rs`, port of `SynapseOmniaServerSearch`:
    unencrypted chats' whole history), each message once, page after page as the list scrolls. Each result has its
    chat's name, photo and network badge and opens the chat at the message. Edits, hidden chats, bridge housekeeping
    and Telegram ads are left out. In a chat it searches that chat's rooms (a merged chat's every room), with a chip
    to search everywhere.
  - Not ported: the phone's search history and its backfill of older messages into the index (the server covers
    unencrypted history; encrypted chats are found as far as this computer has loaded them).
  - The live test covers chat search, message search through both sources (the index directly too), paging,
    duplicates, housekeeping left out and a chat's rooms only.

Still to try for phase 6: the login window and website sign-ins against omnia's `provision` (the test server has
none), and both on Windows.

### Staying signed in (2026-11-03)

The owner found sign-in, and with it the recovery key, asked for again after a restart. Cause: the client was built
with `VersionBuilder::DiscoverNative`, which fetches `/versions` in `build()`, so restoring the saved session failed
whenever the server couldn't be reached (omnia starts with Windows, before Tailscale is up) and the UI fell back to
the sign-in screen; signing in again made a new device, which had to be verified again. Fixed:
- A restore assumes native sliding sync and needs no network: it opens offline (the Offline banner, cached chats) and
  connects when the server can be reached. Only a new sign-in asks the server.
- A restore that still fails shows the error with Try again and Sign in again, not the sign-in screen.
- The recovery key that last worked is kept in the secret store (or `recovery-key` in the data folder where there's
  none); a new sign-in on this computer verifies itself with it. Signing out forgets it; the server forgetting the
  session doesn't. The live test covers it.
- Logs also go to `logs/` in the data folder (daily, 3 kept), since a Windows release build has no console.

### Phase 5 progress (2026-11-03)

Done:
- **Interleaving** (`core/src/omnia/merged_timeline.rs`): port of `mergeTimelineItems` with its tests. The main
  room's items stay as they are, the other rooms' messages are added (ids `<room id>/<item id>`) and
  `arranged_for_omnia` (with `force`) puts everything in send order. Messages older than a room's loaded history wait
  until it has loaded more; the main room's "start of the chat" goes while another room has more to load. The room of
  the latest message leaves out bridge housekeeping (the phone counts it; a bridge reconnecting shouldn't move the
  conversation to that network).
- **A merged chat's photo** (`arrange::merged`): the main room's, else the first other room's that has one, so a
  Facebook chat with no picture merged with the person's Instagram chat shows the Instagram picture (2026-11-19).
- **The open merged chat** (`core/src/matrix/merged.rs`, `chat.rs`, `timeline.rs`): every room's live timeline,
  loaded together, one diff stream. Each message carries its `roomId` (threads open there, pins go there) and, in a
  merged chat, its `network`. Actions on a message go to its room through its id. New messages go to the room picked
  in the Send via bar (`select_send_room`, `CoreEvent::SendVia`), else the latest message's room; a reply goes to its
  original's room and picks it. Typing, members (`@` list), marking read, loading older messages and Top messages
  cover every room; a message a chat is opened at is looked for in each room; Telegram buttons and extras use their
  message's room. `composer_info` describes the room messages go to.
- **Merge picker** (`arrange::merge_candidates`, port of `mergeCandidates`): the chat's rooms, suggestions sharing a
  name or phone number (`merge_keys` over the room's name and heroes, which rows now keep), then every other room,
  newest first, with a search.
- **UI**: the Send via bar above the composer (with "Show networks"; both on/off settings are per computer, in
  local storage, like the phone's per-phone ones), a network badge beside each message, the networks under the
  header's name, "Show/Hide Send via bar" and "Merge with another chat…" in the chat's ⋮ menu, "Merge with another
  chat…" and "Unmerge" in the row menu, and the picker (search, "In this chat" with Take out and Unmerge all,
  Suggestions, Other chats). The fake core merges too.
- The live test merges two chats, checks the interleaved timeline and networks, Send via (latest room, picking,
  replying), a reaction in the other room, and unmerging.

Deferred from phase 5:
- ~~The side pane's thread and pinned message lists show the main room's only~~: done 2026-11-04.
- The list row's network badge is the newest room's, like the phone.

### Smoke run (2026-11-03)

The real Linux build (not the fake core) against the throwaway Synapse, on Linux: sign-in, sync, the chat list
(network badges, unread counts, the views rail, network shortcuts), opening a chat, sending, the list re-sorting and
the unread clearing all work. Phase 5 too: merging from the row menu's picker, the merged chat's interleaved
timeline with network badges, the header's networks, and sending through the network picked in the Send via bar. Found and fixed: a chat whose latest event is bridge housekeeping showed it as its
preview ("whatsapp bridge bot: State update…"); like the phone, it now shows none.

Not yet ported, found by the run: the phone's `OmniaMessageTimes` keeps each chat's last message time on the device
and, for a chat the room map doesn't know, looks back through its timeline for it. The desktop only has the room map,
so such a chat whose latest event is housekeeping keeps the SDK's place (by that event) and shows no time. omnia's
server has every room in its map, so this mostly shows on the test server.

### Phase 4 progress (2026-11-02)

Done:
- **Notification rules** (`core/src/omnia/notification_rules.rs`): port of `OmniaNotificationRules` with its tests
  (hidden chats and folders, merged chats under their main room, the open merged chat, network levels, omnia's chat
  names and photos) and what `omniaArranged` does with them (bridge noise and Telegram ads dropped, people on a
  network always noisy, "<sender> sent you a reel"). The desktop adds: no toast for own messages, edits, messages from
  before the session started or more than 10 minutes old when they arrive (a catch-up sync), or the chat on screen
  while the window is in front.
- **Notifications from sync** (`core/src/matrix/notifications.rs`): the SDK's notification handler (push rules run on
  each synced event, after decryption, under sliding sync too) feeds the rules; the result goes to the shell as
  `CoreEvent::Notify`. Invites notify too. A chat's toasts go when it's opened, marked read from the toast, or read
  anywhere (checked every 30 s, after a minute, every room of a merged chat; `CoreEvent::ClearNotifications`).
  `Omnia::quick_reply` (sends, then marks the chat read) and `mark_chat_read`.
- **Reminders**: a toast when one comes due while omnia runs, or at the next start if it came due less than a day
  ago, once per device (`reminders_shown.json` in the data folder), like the phone's `OmniaReminderAlarms`.
- **`os/` crate** (`omnia-os`, apart from the app so it type-checks for Windows on Linux): Windows toasts through
  WinRT (`ToastGeneric` XML with the round picture, the network's name, a reply box with Send, "Mark as read", the
  sound or silent; reminders use the reminder scenario), grouped by chat so they can be taken down; the app id set on
  the process and registered under `HKCU\Software\Classes\AppUserModelId` (the NSIS installer's shortcut has it, the
  MSI's doesn't, development runs have no shortcut). Linux: the freedesktop notification service (one notification
  per chat, replaced; Open and Mark as read). The tray's unread dot and the taskbar's number are drawn here (tested).
- **Shell** (`app/src/desktop.rs`): tray icon (Open, Quit; a click opens), closing to the tray (minimises when there
  is no tray icon), starting with the computer (`tauri-plugin-autostart`, `--hidden` starts in the tray and restores
  the session in Rust; turned on once on the first run of an installed build), the unread dot on the tray icon and
  its tooltip, the taskbar overlay number on Windows (`set_badge_count` on Linux), toast clicks (show the window and
  open the chat), quick replies and Mark as read. Its settings are this computer's (`desktop.json`).
- **Settings screen** (⋮ → Settings, `ui/src/components/Settings.tsx`): show notifications, show the message in
  them, each network's level (synced `network_notifications`, so it's in step with the phone's bells), each
  network's sound and other chats' and reminders' (this computer), a "Try" button per sound, start with Windows,
  keep running in the tray.
- The live test checks toasts end to end: none for the chat on screen, one with the name, network and sound once the
  window isn't in front, taken down after Mark as read, and a quick reply.
- `resend_state` also sends the sync and verification states (a start in the tray runs the session before the window
  listens).

Deferred from phase 4:
- Nothing of it has run on Windows. Things to watch there: toasts showing at all (the app id), the reply box's text
  arriving (`UserInput`), Mark as read, the taskbar number, starting hidden with Windows (the hidden WebView2 window
  still loads the UI).
- ~~The network's logo on toasts~~ and ~~toast clicks after omnia quit~~: done 2026-11-04 ("Leftovers done").
- Undecryptable messages say "New message"; the SDK doesn't retry them for notifications.
- Linux: no reply box (GNOME has none; KDE's needs the reply signal, which notify-rust doesn't offer), and a chat's
  notification can't be taken down once read, only replaced by the next (taken down since 2026-11-22).
- Sounds are Windows' own toast sounds only: unpackaged desktop apps can't give a toast their own sound file.

### Phase 3 progress (2026-11-01)

Done:
- **The timeline in omnia's order** (`core/src/matrix/timeline.rs`): the SDK's items go through `arranged_for_omnia`
  (send order, bridge noise and Telegram ads hidden, day dividers rebuilt in local time) and become plain entries,
  sent as keyed diffs (`diff::keyed`), so a reaction only touches its message. Entries are cached per SDK item, so
  an update rebuilds only what changed. Each entry has its content by kind (text and notices with the core's
  sanitised HTML (`ruma-html`, strict, reply fallbacks removed), emotes, photos, videos, voice messages with their
  waveform, audio, files, stickers, locations, polls with votes, deleted, undecryptable, info lines), the reply's
  original (fetched when it isn't loaded), reactions (with who reacted), thread counts, edits, send state, read
  receipts (not the user, not bridge bots; names looked up from the room's members), mentions, emoji-only.
- **Message actions** (`core/src/matrix/chat.rs`): reply, edit (text, or a file's caption), remove, react (only the
  network's `allowed_reactions`), vote, end poll, send again, don't send, copy, copy link, view source. What the
  menu offers comes from `message_actions`: the SDK's rules, the user's power level and `room_features` (reply,
  thread, edit and delete with their time limits, reactions, polls). Text longer than the network's
  `max_text_length` is refused with a sentence.
- **Files**: `send_file` (bytes from the file picker, a paste or a drop, as raw IPC with headers) checks
  `room_features`' `fileProblem` and sends the caption with the file, or as its own message after it on networks that
  drop captions. The `omnia-media` protocol also serves message files (`/file/<server>/<id>`, with a thumbnail size
  for unencrypted ones), decrypting encrypted ones (their keys are kept per session in `MediaRegistry`), with `Range`
  support so `<audio>` and `<video>` can seek. Save asks where (dialog plugin) and the core writes the file.
- Typing: who's typing in the open chat (bridge bots left out) under the timeline; the composer sends typing notices.
- **The UI**: Beeper's bubbles (name above a group, avatar by its last message, tails, purple own bubbles), the
  message replied to as a dimmer bubble above, partly under the reply (click to jump; the message flashes and
  bounces), reactions under the bubble (click to toggle), read receipts as small avatars, the hover bar (react,
  reply, more) and the right-click menu with the favourite reactions pill (synced `reactions`) and "+" (a small
  emoji grid until the real picker), photos and videos sized from the event, voice messages (play, seek by click or
  drag), file cards (click to save), locations (open in OpenStreetMap), polls (vote, results), links opened in the
  browser (opener plugin; `matrix.to` links do nothing yet). Composer: reply and edit bars, Up edits the last
  message, Esc cancels, attachments with previews (button, paste, drop on the window), Enter sends. A first media
  viewer: the chat's photos and videos with arrows, zoom (wheel, double-click) and pan, Save, Esc.
- The fake core has every message kind; the live test covers send order, hidden bridge noise, HTML bodies, replies,
  reactions, editing, removing, view source, `message_actions`, and sending and fetching a file.
- How to look at the UI on Linux without the app: `VITE_OMNIA_MOCK=1 npx vite` in `ui/`, then Playwright's
  `headless_shell` (in `~/.cache/ms-playwright`, needs `--no-sandbox`) driven over the DevTools protocol for
  screenshots. It has no colour emoji font, so emoji show as boxes there.

- **Video streaming** (`core/src/matrix/stream.rs`, `app/src/stream.rs`): `omnia-stream://` asks omnia-server's
  `media` service for byte ranges and decrypts AES-CTR at any offset, so seeking doesn't fetch the whole file;
  streamed parts go to an on-disk LRU cache (300 MB). omnia's player (`VideoPlayer.tsx`): play/pause, 10 s skips
  (arrow keys, double-click the sides), seek bar with the loaded part, speed, full screen, hold for 2x, buffering.
- **More message kinds**: albums (`OmniaAlbums`, Telegram's album ids from the server's extras), link previews
  (the homeserver's `preview_url`, cached in the core), the location's map (OpenStreetMap tiles), shields (none on
  imported history or bridged messages' devices), reels (overlay, "Reel" tag, link-only captions hidden, resolved
  through `provision`'s `resolve_media`, else Retry / Open in Instagram).
- **Deleted messages kept** (`matrix/kept.rs`, `omnia/kept_messages.rs`, `omnia/kept_media.rs`): others' messages
  seen in the chat kept for 30 days in the core's SQLite, their media (photos, thumbnails, videos up to 10 MB, 7 days,
  500 MB cap), and the server's copy for unencrypted chats (MSC2815); shown dimmed and "Deleted", menu limited to copy
  and view source.
- **Composer**: mentions (picker on `@`, pills sent as Matrix mentions), the full emoji picker (`emojibase-data`,
  skin tones, recents, search) with bundled Noto Color Emoji, the Markdown/rich text bar, voice recording (waveform
  sent with it), quote, the text length warning while typing, send later (dialog; the server sends it in unencrypted
  chats (delayed events), the app sends it when due in encrypted ones) and the Send later view.
- **Message menu**: forward (chat picker), pin, report, thread, Open in Telegram; Telegram bot buttons (links, copy,
  reply keyboards, callback presses through `telegram-reactions` `/press`), "Too large file" notices, WhatsApp polls
  (WhatsApp Desktop, else web.whatsapp.com).
- **Side pane** (`SidePane.tsx`): room details (photo, name and topic editing, encryption, notifications per room),
  members (roles, start a DM), shared media, pinned messages (and the banner over the timeline), threads list and the
  thread pane, polls. Top messages (the period's most-reacted, Telegram's own counts for Telegram chats).
- **Focused timelines**: jumping to a message that isn't loaded opens the timeline at it (`open_room_at`, paginating
  both ways); `matrix.to` links open the chat, message or person inside omnia (`resolve_link`).
- Media viewer: share (copy, open with) besides save.
- NSFW mode (Element's synced media preview setting) blurs photos, videos and stickers until clicked.
- The live test also covers kept deleted messages, send later through delayed events, and the details pane
  (members, pinning, the topic, a thread).

Deferred from phase 3:
- Keycap emoji (#️⃣, 1️⃣) don't join up: digits, `#` and `*` are kept out of the emoji font's ranges so plain numbers
  keep the text font (`ui/src/theme/emoji-font.css`).
- "Sent you a reel" notifications (phase 4, with notifications). Done in phase 4.
- Streaming, Telegram extras and reels haven't run against omnia-server's services yet (unit tests only).
- Gotcha found late: fontsource's Noto Color Emoji is OpenType-SVG, which Chromium (so WebView2) draws as nothing.
  The bundled slices are cut from Google's COLRv1 build instead (`ui/scripts/emoji-font.py`).

### Phase 2 progress (2026-11-01)

Done:
- `core/src/omnia/account_data.rs`: the `AccountDataType` trait (lenient `parse`, `write` over the last content read
  so unknown keys are kept) and JSON helpers. `is_room_id` accepts room version 12 IDs, which have no `:server`
  (Synapse 1.164 makes them; omnia-android's `MatrixPatterns` accepts them too).
- `core/src/matrix/account_data.rs`: `Store<T>` (read from the SDK's local store, whole-event writes, 60 s settle
  time, `CoreEvent::AccountData { name, value }` to the UI on change) and `run_live_sync` (the server's to-device poke
  from the user's own id → re-read at 0, 2 and 7 s like the phone's `POKE_REREADS` delays; poll every 30 s until the
  first poke, then every 5 min; always, since the desktop keeps syncing in the tray).
- **Integration tests against a throwaway Synapse**: `python3 tools/test-server/run.py` starts omnia-android's e2e
  Synapse (`omnia.test`) on port 18018 (not 18008, so it can run next to omnia-android's nightly run), seeds two
  bridged chats and runs `core/tests/live.rs` (feature `test-server`, which points `config` at it; the app never
  enables it). Covers sign-in, sync, the chat list, "(WA)" cleaning, a timeline, sending, a poked account data read
  and a write that keeps unknown keys. `--hold` keeps the server up and prints the env to export. Not in CI (it needs
  omnia-android checked out next to this repo). Gotcha: omnia-android's config sets `public_baseurl` to the
  emulator's `10.0.2.2`, and Synapse's login response makes the SDK switch to it, so the harness overrides it.

- **Stores** (`core/src/omnia/`): archived, hidden, folders, merged_chats, chat_overrides, reminders (and quick
  times), note_to_self, reactions, network_notifications, appearance, each with omnia-android's test cases plus
  malformed-event, malformed-entry, unknown-key and round-trip tests.
- **Shared logic** (`core/src/omnia/`): networks (`network.rs`, badge colours and logos as data), the room map
  (`rooms.rs`), bridge noise, timeline and chat order (`counts_for_chat_order`), merge suggestions, Telegram ads,
  status, room features, imported history, all fed by plain input structs (`event_facts.rs`) that the SDK glue fills
  in (`matrix/facts.rs`).
- **The arranged chat list** (`core/src/omnia/arrange.rs`, port of `emitArranged`): every room loaded, merged chats
  as one row, omnia names and photos, archive, hidden, folders as one row (or opened), the network filter, views
  (Inbox, Archive, Reminders, Send later, Requests, Low priority, Hidden), Beeper's sort, pinned circles, the unread
  total without hidden chats. The newer of the room map's `t` and the latest event that counts for chat order sorts
  it. `matrix/mod.rs` keeps one row per room (rebuilt only when the SDK updates it), re-arranges at most every
  200 ms, and sends `CoreEvent::ChatList` as keyed diffs (`diff::keyed`, which falls back to a reset).
- **Session wiring**: `matrix/omnia_data.rs` holds every store; live sync starts with the session; commands
  `set_chat_list_view`, `change_settings` (one `SettingsChange` enum for every settings edit), `set_pinned`,
  `set_low_priority`, `resend_state` (after a window reload).
- **Note to self** (`matrix/note_to_self.rs`): made once after a poll, checking the server's copy first so a fresh
  session doesn't make a second room. Gap: the desktop can't draw the bookmark picture yet, so it leaves `set_up`
  (pin and picture) to the phone.
- The live test also covers archiving through `change_settings`, the Archive view, networks from the bridges'
  users, and the note to self.

- **The chat list UI**: views rail (right-click picks which views show; local only, `ui/src/lib/railViews.ts`),
  network badges, sections, pinned circles with the unread chat's latest message in a bubble, the filter chips
  (Unread, People, Groups, Favourites; People and Groups exclude each other; any chip or network shows chats flat,
  out of folders, with pinned chats in the list), folders (open, header menu, "Add or remove chats" picker over
  `every_chat`), reminders (quick times and a date and time dialog), the unread total in the window title.
- **Right-click menu**: mark as read / unread, pin, mute, archive, low priority, hide, reminders, add to / move to /
  remove from a folder, rename and change photo for omnia (uploaded to the media repository only), reset, leave
  (asks first); invites get Accept / Decline. Folder rows: mark as read, add or remove chats, rename, pin, mute,
  hide, delete (asks first).
- **Folder mutes** set the rooms' Matrix push rules like the phone (`SettingsChange::room_mutes`): muting a folder
  mutes its rooms, a chat added to a muted folder is muted, one leaving it is unmuted.
- **Push rule changes reach the list**: the SDK's room list doesn't report a room's notification mode changing, so
  the room list task listens to `NotificationSettings::subscribe_to_changes` and rebuilds the rows (as Element X
  does), and sets the cached mode itself (the SDK never clears it after an unmute).
- **Status**: the health dot in the top bar (green, amber, red, grey; offline is a problem; turns red by itself when
  the report goes stale) opens a panel with the server's and every network's state; Beeper's banner for the first
  network needing attention, closable until its state changes (`ui/src/lib/status.ts`, port of the phone's rules).
- **Chat photos**: the `omnia-media` protocol (`app/src/media.rs`) serves `mxc://` thumbnails from the SDK's media
  cache, at 96, 192 or 384 px; avatars show initials until the photo loads.
- The live test also covers mark read/unread, the Unread chip, muting, folder mutes, `every_chat`, uploading a
  picture and its thumbnail, and leaving.

Deferred from phase 2:
- The Send later view (phase 3, with send later itself).
- Network logins from the status panel and banner (phase 6). Done in phase 6 (the Accounts panel).
- The note to self's bookmark picture (left to the phone, see above).
- The tray icon's unread dot and the taskbar badge (phase 4). Done in phase 4.
- Accepting an invite isn't in the live test (the test server seeds no invite yet).
- Linux builds the app crate with the real system libraries since 2026-11-03 (no stand-in `pkg-config` needed).
  The tray library is installed too, so the Linux build can also be run there.

## Decisions

### Stack: a Rust core on matrix-rust-sdk, with a Tauri 2 window

- **Core (Rust):** `matrix-sdk` + `matrix-sdk-ui` as plain Rust crates. These are the same crates omnia-android
  reaches through FFI (`RoomListService`, `Timeline`, sliding sync, the send queue, the event cache, crypto, the search
  index), so chats behave the same as on the phone. All Matrix work, omnia's stores, sorting, filtering and media
  decryption run in Rust. Nothing Matrix-related runs in JavaScript.
- **Window (Tauri 2):** the UI is HTML/CSS drawn by the system's **WebView2** (Edge's engine, already on every Windows
  10/11 PC), not a bundled Chromium. Expect an installer of about 10-15 MB and about 100-200 MB of RAM with a big account,
  against Element Desktop's 400 MB+ and ~150 MB download. The UI only renders what the core sends it.
- **UI (SolidJS + TypeScript, Vite):** SolidJS updates only what changed (no virtual DOM), which keeps a chat list of
  thousands of rows and a busy timeline smooth. Long lists are virtualised (`@tanstack/solid-virtual`). Styling is
  plain CSS with design tokens (`ui/src/theme/`), built from omnia-android's colours so the two apps match.
- **One codebase for Windows and Linux.** Tauri also builds for Linux (WebKitGTK), and the owner chose to build the
  Linux app from this repo instead of a separate `omnia-linux`. Development and most testing can happen
  on Linux in the Linux build; Windows-only parts (toasts, tray, autostart, installer) are tested on the owner's PC.

Why not the alternatives:

| Option | Why not |
| --- | --- |
| Element Desktop fork | Electron (heavy, the thing to avoid); its Matrix code is matrix-js-sdk, so every omnia feature would be rewritten in a different SDK from the phone's. |
| WinUI 3 / .NET with SDK bindings | Windows only (Linux would be a second app); matrix-rust-sdk has no maintained C# bindings. |
| Compose Multiplatform Desktop, sharing omnia-android's Kotlin | Element X's code is tied to Android (Appyx, Metro, Context, resources), so little would really share; a JVM app starts slowly and uses more memory; the Rust SDK's Kotlin bindings ship only for Android. |
| Pure-Rust GUI (Slint, iced, gpui) | Fastest, but text input with IME and emoji, rich text, video and HTML message bodies are still weak or missing. Revisit if WebView2 turns out too slow. |

### Shape of the code

```
omnia-windows/
  core/          Rust library: Matrix client, omnia stores and logic, no UI (unit-tested on Linux)
    src/matrix/      session, sync, room list, timeline, send queue, crypto, search
    src/omnia/       ports of omnia-android's libraries/omnia (account data stores, networks, bridge noise, ...)
    src/server/      omnia-server's HTTP services (_omnia/provision, media, telegram-reactions, rageshake, ...)
  os/            what differs per system: Windows toasts and app id, Linux notifications, badge pictures
  app/           Tauri 2 shell: commands, events to the UI, tray, toasts, custom protocols, updater
  ui/            SolidJS front end: screens, components, theme
  docs/          this plan, KNOWN_GAPS.md
```

- The UI talks to the core through Tauri **commands** (UI → core: open chat, send, archive, ...) and **events**
  (core → UI: list diffs, timeline diffs, typing, status). Lists are sent as diffs (the SDK's `VectorDiff`s, after
  omnia's arranging), never re-sent whole, so a new message doesn't re-render the inbox.
- **Media** never goes through JSON: an `omnia-media://` custom protocol serves thumbnails, images and files from the
  core (decrypted in Rust, cached on disk), and `omnia-stream://` serves videos with HTTP Range support, decrypting
  AES-CTR from any block, from omnia-server's `media` service (Synapse ignores Range requests). The UI's `<video>`
  element plays it directly. Same idea as omnia-android's `OmniaMediaStreams`.
- **Settings stores** (archive, folders, hidden, ...) are ports of omnia-android's `libraries/omnia` classes, written
  against the same account data spec, with the spec's rules: whole-object writes, a 60 s settle time after a write,
  lenient parsing, **keep unknown keys**, never delete.
- **Live settings sync:** the core listens for the to-device poke `app.omnia.account_data` (the Rust
  SDK can subscribe to custom to-device events directly) and re-reads that type at 0, 2 and 5 s; it also polls every
  30 s until the first poke, then every 5 min, like the phone.
- **Shared logic is ported, then tested against the same cases.** omnia-android's unit tests for `OmniaNetwork`,
  `BridgeNoise`, `TimelineOrder`, `MergeSuggestions`, `OmniaTelegramAds`, `OmniaDisplayNames`, the stores' parsing and
  so on become Rust tests in `core/` with the same inputs and expected outputs, so both apps make the same decisions.

### Things the desktop does differently from the phone

- **Notifications:** no FCM. The app keeps syncing in the background (it stays in the tray when its window is closed
  and starts with Windows, both on by default (owner, 2026-11-01) and switchable) and shows **Windows toast notifications** with the
  sender's photo, the network's logo and name, a quick-reply box and "Mark as read". omnia-server's push rules
  (hidden chats, silenced networks, Telegram ads) decide what notifies, as they do for pushes; the app applies
  `OmniaNotificationRules` on top (merged chats, bridge noise). The phone's per-network Android channels become a
  per-network sound choice in settings.
- **Reminders:** a toast at the reminder's time while omnia runs (it runs in the tray); one that came due while the PC
  was off shows at the next start, if less than a day late.
- **Send later:** unencrypted chats use Synapse's delayed events (MSC4140) as the phone does, so they send with the PC
  off. Encrypted chats send from the app while it runs; the scheduled list warns that the PC must be on. The list is
  read from the server's `delayed_events`, so it's shared with the phone.
- **Layout:** two panes (chat list on the left, the chat on the right) with a third pane for chat details, search
  results or the media viewer. Beeper's desktop layout is the reference: a narrow rail of views (Inbox, Archive,
  Reminders, networks, ...) in place of the phone's bottom bar. The window shrinks to a single pane under ~700 px.
- **Keyboard first:** Ctrl+K jumps to a chat (and to Hidden chats), Ctrl+F searches the open chat, Ctrl+Shift+F every
  chat, Alt+Up/Down moves between chats, Up/Down and Enter move through the focused list, Up edits your last message,
  Esc closes. On the focused row or the open chat: Ctrl+Shift+A archive, Ctrl+U read/unread, Ctrl+Shift+P pin,
  Ctrl+Shift+M mute, Ctrl+Shift+S snooze. On the hovered message: R reply, E edit, F forward, T thread, C copy, Delete
  remove. Every action also has a right-click menu (with real submenus) and the common ones a hover button.
- **Translation:** Telegram's free translation, then Gemini (same model and key setting as the phone). ML Kit doesn't
  exist on Windows; the on-device fallback is Firefox's Bergamot models (`translateLocally`/`bergamot-translator`,
  downloaded per language on first use) or none at first (see phases).
- **Google Messages sign-in:** opens Google's sign-in in a separate Tauri webview window and reads its cookies once
  signed in (Tauri 2's webview cookie API; check it gets HttpOnly cookies on WebView2 before relying on it), then sends
  `login google` and the cookies to `@gmessagesbot` like the phone. Same for the other cookie logins of omnia's login
  window.
- **Emoji:** Noto Color Emoji (Gboard's design, as on the phone) is bundled as a web font and used for every emoji.
- **Crash and bug reports:** to omnia's rageshake server (`<homeserver>/_omnia/rageshake/api/submit`), app name
  `omnia-windows`, never to Element. A Rust panic hook and a WebView error handler save the report; the next start
  offers to send it, with the stack trace and Copy, like the phone's crash screen.

## Feature parity checklist

Every feature of omnia-android, grouped like its `CLAUDE.md` and `KNOWN_GAPS.md`. Each row is done when it works
against the real server and its omnia-android unit tests (where any) pass as Rust tests. "Same" means same behaviour
and same account data as the phone.

Parity pass (2026-11-04, against omnia-android at `1b5079cfa2`): a ticked row is done in code and tests (the fake core,
unit tests, the throwaway Synapse); none has been tried on Windows or against omnia's server yet (
has the checks). An unticked row says what's missing. Fixed in the pass: time dividers and the RCS/SMS hint (new on
the phone), the Accounts panel's status dots and last message times, Inter bundled, editing favourite reactions
(Settings), the Send later view in the rail, NSFW mode in the inbox menu, Settings' account, sign out and About (the
source link), the splash and sign-in logo, the note to self's bookmark picture, keeping messages seen in
notifications, and restarting sync after an error or a sleep.

### A. Foundations

- [x] Sign-in locked to omnia's server (`https://homeserver.example:8448`, server name `example.com`),
      password login; session kept in Windows Credential Manager (keyring crate), stores in `%LOCALAPPDATA%\omnia`.
- [x] Encryption: verify with the recovery key or another device (existing rooms stay encrypted), key backup.
      New rooms and DMs unencrypted (like `isEncryptionDisabledByHomeserver`).
      Another device: the recovery key dialog's "Use another device instead" asks the verified sessions (the SDK
      only asks those signed by the cross-signing key; with none, it says to use the recovery key), and a request
      from another session shows Accept / Decline; both compare seven emoji (`core/src/matrix/verification.rs`).
      The live test verifies a second session end to end.
- [x] Sync through sliding sync; offline banner; reconnects after sleep and network changes.
      Sync starts again after an error (5 s to 2 min) and after the computer sleeps.
- [x] `omnia` lowercase everywhere it shows; the gradient "O" app icon, tray icon (and an unread dot on it), splash.
- [x] "(WA)" stripped from names everywhere (`OmniaDisplayNames.clean`).
- [x] Live settings sync (to-device poke + polling), settle time, keep unknown keys.
- [x] Bug reports and crash reports to omnia's server.
      "Report a problem" (inbox menu, Settings → About, the session-failed screen) sends a rageshake (`app`
      `omnia-windows`, the recent logs gzipped) to `<homeserver>/_omnia/rageshake/api/submit` (`core/src/bug_report.rs`).
      A panic is written to `crash.txt`; the next start offers to report it. Checked against omnia-server's
      `omnia-rageshake.py` run locally.
- [x] Settings screen: account, notifications, appearance, translation, start with Windows, close to tray, sign out,
      sessions, blocked users, about (licence and source link: AGPL).
      Sessions: each device with when and where it was last online and whether it's verified; rename, and sign out
      another (with the password). Blocked people (Matrix's ignore list): Block from a member's profile, Unblock in
      Settings. Both checked against the throwaway Synapse.

### B. Chat list

- [x] Every room loaded and sorted by latest *message* (`countsForChatOrder`: joins, room changes and bridge
      housekeeping don't move a chat), using the server's room map (`rooms`) for network and last message time, then
      the timeline. Later: page in the room map's order instead of loading every room (omnia-server PLAN open item 5).
      Not done: paging in the room map's order (the phone's room window).
- [x] Network badges on avatars (`NetworkBadge`: rounded square, the network's colour and white logo), from the room
      map, else the room's members.
- [x] Sections: pinned, normal, low priority (with the "Low priority" header); unread chats bold with a bright preview.
- [x] Pinned chats as circles above the list (unread ring, count badge, bold name, latest message bubble).
- [x] Previews without bridge noise or Telegram ads; translated previews for translated chats.
- [x] Filters: networks (only those with chats), Unread, Groups (Element's "Rooms"), People, Favourites.
- [x] Views (the phone's Spaces sheet, here the side rail): Inbox, Archive, Reminders, Send later, Requests, Low
      priority, Hidden, each network. Pick which show in the rail (local only, like the phone's bar).
- [x] Archive (`archived`), back when a newer message comes.
- [x] Folders (`folders`): one entry in the inbox, open to see its chats; pin, mute (mutes its rooms), rename, delete,
      hide; picker to add chats.
- [x] Hidden chats and folders (`hidden`): out of every list and search except the Hidden view.
- [x] Merged chats (`merged_chats`): one entry; "Merge with another chat" with suggestions (`MergeSuggestions`),
      unmerge, take one room out; pin and low priority change every room.
- [x] Chat names and photos for omnia only (`chat_overrides`): rename, change photo (uploaded to omnia's server only),
      reset; shown in the list, search, header, details, notifications; search finds the new name.
- [x] Reminders (`reminders`): quick times and a date/time picker; clock and time on the row; Reminders view.
- [x] Mark as read / unread (folders too), mute, low priority, leave, pin. Right-click menu with all of the phone's
      chat menu items.
- [x] Unread count (hidden chats left out) in the title bar, tray icon and taskbar badge (overlay icon).
- [x] Note to self (`note_to_self`): found or made once, pinned and given the bookmark avatar, same rules as the phone.
- [x] Status: per-network health from `status` (dot and text in Accounts), banner over the list for a network that
      needs attention (Quiet: amber), the health button in the top bar; offline counts as a problem.
- [x] NSFW mode button (Element's media preview setting, synced), also hides your own media.
- [x] New chat / new room / start DM; invites (Requests view, accept/decline).
      New chat (the pencil by the list's title) finds people in the user's rooms by name (Synapse's directory leaves
      the bridges' people out), then the directory, or a typed Matrix ID, and opens or starts the DM; New room makes
      an unencrypted room with a name, topic and invites. Starting a DM with a bridged person relies on the bridge
      starting the chat when its ghost is invited (mautrix bridgev2 does); not tried against omnia's bridges yet.
- [x] Matrix spaces (their own screen, from the title menu), "New space".
      ⋮ → Matrix spaces lists the user's spaces; one shows its rooms and subspaces from the server's hierarchy (Open,
      or Join); New space makes a private, unencrypted one. Spaces stay out of the chat list. Live-tested.

### C. Inside a chat

- [x] Timeline in send order, rebuilt day dividers, bridge noise and Telegram ads hidden (`arrangedForOmnia`,
      `OmniaNoiseCache`).
- [x] Beeper's layout: name above a group, avatar by its last message, round bubbles with a tail on the last, rounder
      radius, min width 40, purple own bubbles with white text, readable text on any bubble colour, replied-to message
      as a dimmer bubble above, times hidden unless turned on, hovered (desktop's stand-in for a tap), failed or edited.
- [x] Message kinds: text (HTML, mentions, links with previews), images, videos, albums (`OmniaAlbums`, Telegram's
      real album ids), files, voice messages (waveform, seek by drag/click), stickers, polls, locations (map image),
      emotes, notices, edits, replies, threads, reactions, redactions, read receipts (bridge bots left out), typing.
- [x] Composer: rich text and Markdown, mentions, emoji picker, paste and drag-and-drop files, attachment preview,
      voice recording, reply, edit, quote, "Send via" network picker for merged chats, text length warning, file checks
      against the network (`room_features`: `fileProblem`), a file's caption sent as its own message after it.
- [x] Message menu (right-click and hover bar): the phone's favourite reactions pill (`reactions`, editable) and "+"
      picker; reply, thread, edit, remove, copy, copy link, forward, pin, report, view source, translate / show
      original, "Open in Telegram"; edit/remove/reply/thread/end poll and reactions limited by the network
      (`room_features`), edits/unsends past their time limit removed.
- [x] Deleted messages kept and shown (dimmed, "Deleted"): local SQLite copy for 30 days of others' messages seen in
      a notification or the chat, kept media (photos, thumbnails, videos up to 10 MB, 7 days, 500 MB cap), and the
      server's copy for unencrypted chats (MSC2815). Menu limited to copy / view source.
- [x] Shields: no "not encrypted" mark on imported history, no device warnings on bridged messages.
- [x] Reels: overlay and "Reel" tag, link-only captions hidden, unresolved reels fetched through `provision`'s
      `resolve_media`, plays in omnia's player when the video comes, else Retry / Open in Instagram; "sent you a reel"
      notifications.
- [x] Video player: streamed (`omnia-stream://`, Range + AES-CTR), play/pause, 10 s skips (also arrow keys and
      double-click sides), seek bar with the loaded part, speed, full screen, hold for 2x, buffering spinner, on-disk
      LRU cache of streamed videos (300 MB).
- [x] Media viewer: zoom and pan, gallery of the chat's media, save, share (copy / open with), keyboard arrows.
- [x] Telegram extras: bot buttons under messages (links, copy, reply keyboards, callback presses through
      `telegram-reactions` `/press`), "Too large file" notices open Telegram, "Open in Telegram" in every Telegram
      message's menu.
- [x] WhatsApp polls open the chat in WhatsApp (WhatsApp Desktop if installed, else web.whatsapp.com).
- [x] Focused message (reply jump, search result, permalink) flashes and bounces.
- [x] Top messages: the period's most-reacted messages, Telegram's own counts for Telegram chats.
- [ ] Translation (Telegram-style): chat translation bar and floating offer, per-message translate, captions and
      Telegram buttons translated, outgoing translation, disk cache keyed by hash; Telegram's translation, then
      Gemini, then the on-device fallback. (Phase 7: all but the on-device fallback.)
      **Missing:** the on-device fallback (`docs/FEATURES_TO_ADD.md`).
- [x] Send later: dialog, scheduled list, delayed events in unencrypted chats.
- [x] Merged chat screen: interleaved timeline, each message's network badge ("Show networks"), Send via bar (shown or
      hidden from the ⋮ menu), reply sets the Send via room, combined typing and members, header shows networks,
      focused timelines from whichever room has the event.
- [x] Chat ⋮ menu (`OmniaChatMenu`): translate chat, Send via bar, NSFW mode, and Element's items.
- [x] Pinned messages, room details, members, room settings, notification settings per room, polls, threads list.
- [x] Times between messages (like Google Messages): each day's divider has its first message's time, and a message an
      hour or more after the one before it on the same day gets a small time above it.
- [x] RCS or SMS: a Google Messages chat's composer says "RCS message" or "Text message" (`room_features`' id).
- [x] Ad blocking (`reported_ads`): Telegram posts marked as ads (hashtags, erid, ad phrases, "реклама" with a tax
      id) and messages like the ones reported ("Report as ad", with the links to hide too) are hidden from chats,
      previews, chat order, notifications and search; Settings → Ad blocking turns markings off, lists the recently
      hidden ("Not an ad") and the reported ads (Remove). Previews and chat order match by text and links only (the
      SDK's latest event has no ID).
- [x] Telegram comments: Telegram's footer in a channel post's bubble opens the comments as a chat in the side pane
      (see "Catching up with the phone"), translated in a translated chat or from the pane's button.

### D. Accounts and networks

- [x] Accounts screen: each network, chat count, status dot and text, Server row.
- [x] Log in through omnia's login window (`OmniaBridgeLogins`: provisioning API through `provision`, flows in
      `orderedLoginFlows` order, forms, QR / code / emoji waits, cookie logins in a webview, Discord's token), else
      the bridge bot's chat with `login`. Google Messages' Google sign-in.
- [x] Network notifications (`network_notifications`): all / mentions / off per network, from a bell on each network.

### E. Search

- [x] Chat search (by omnia names too), message search with the SDK's index plus the server's `/search` results
      (`withOmniaServerSearch`), network badges on results, hidden chats left out.

### F. Look and settings

- [x] Beeper look: `omniaSemanticColors` (purple accent), pure black dark mode, thin dividers from the text, Google
      Sans Text-like font (Windows has no Google Sans; bundle an open equivalent such as Inter, or Google Sans Text if
      its licence allows), 46 px chat avatars.
- [x] Colours and chat style (`appearance`): accent, both bubbles, dark and light backgrounds, show message times;
      presets and hex; newest `changed_at` wins; light, dark and follow-Windows themes.
- [x] VS Code colour themes (`appearance`'s `theme`): import a `.json` or `.vsix`, Dracula PyCharm built in, synced,
      code blocks highlighted with the theme.
- [x] T3 Code mobile's themes built in, light and dark halves (`dark`), and the imported themes synced to every
      device (`themes`), like the phone (2026-11-19).
- [ ] Windows 11 polish: Mica backdrop behind the side rail, custom title bar with snap layouts, rounded corners,
      system accent ignored in favour of omnia's.
      **Missing:** the custom title bar (`docs/FEATURES_TO_ADD.md`).

## Phases

Each phase ends with a build the owner runs on Windows. Order follows what makes the app usable day to day soonest.

1. **Skeleton** (about a week). Repo, Tauri 2 + SolidJS + core crate, sign-in to omnia, sync, recovery key, a plain
   chat list and a plain timeline with text sending. CI: GitHub Actions builds the Windows installer (NSIS `.exe`
   and MSI) and the Linux build, runs `cargo test` and the UI's tests, publishes pre-releases like omnia-android's
   (`debug-<run>`, newest 5) with the runner fallback (Linux cross-builds Windows with `cargo-xwin` when the month's
   minutes run out; Windows runners use minutes at 2x). Tauri's updater checks GitHub releases (signed with an
   updater key kept like the Android release key, in repo secrets and offline backup).
2. **omnia's chat list** (B): room map, sorting, badges, sections, pinned circles, filters, views rail, archive,
   hidden, folders, reminders, note to self, chat names and photos, status banner. All account data stores with their
   tests.
3. **Chat screen** (C, without merged chats and translation): Beeper's layout, every message kind, composer,
   message menu with network limits, media viewer, video streaming and player, deleted messages, reels, Telegram
   extras, top messages, send later.
4. **Notifications and background**: tray, autostart, toasts with quick reply, per-network sounds, reminders,
   `OmniaNotificationRules`, unread badges.
5. **Merged chats** (C and B parts): merged list entries, `MergedTimeline`-like interleaving in the core, Send via,
   per-message networks, merge picker and suggestions.
6. **Accounts and search** (D, E): Accounts screen, login window with every flow, Google sign-in, network
   notifications, chat and message search with the server's results.
7. **Translation and appearance** (C, F): translation through Telegram and Gemini, the on-device fallback, the
   Colours and chat style settings, themes, Windows 11 polish.
8. **Parity pass and release**: walk this checklist against the phone side by side, fix differences, measure
   (cold start under 1.5 s, chat switch under 100 ms, 60 fps scrolling, under 250 MB RAM with the owner's account),
   first signed release `v0.1.0`.

## Testing

- `core/`: Rust unit tests (ported cases from omnia-android) and integration tests against a throwaway local Synapse
  with fake bridge users, reusing omnia-android's `tools/omnia/e2e` server setup (`omnia.test`).
- The real app against the test server: `cargo build -p omnia --features test-server,tauri/custom-protocol`, then run
  it with `OMNIA_TEST_HOMESERVER`, `OMNIA_TEST_SERVER_NAME` and `OMNIA_DATA_DIR` from `tools/test-server/run.py
  --hold` (the `test-server` feature is development only; releases never enable it). On headless Linux it needs a
  virtual display (Xvfb), `WEBKIT_DISABLE_DMABUF_RENDERER=1`, and its own D-Bus session with no services to start
  (`dbus-run-session --config-file=<a bare session config>`): GTK's start-up otherwise waits on the desktop portal,
  which can't start there.
- `ui/`: component tests (Vitest + Solid Testing Library) and a few end-to-end flows with WebdriverIO and
  `tauri-driver` on the Linux build in CI.
- Never test against the owner's real account except read-only.

## Owner's answers (2026-11-01)

1. **Linux:** built from this repo (no separate `omnia-linux`). It may be renamed `omnia-desktop` later.
2. **Code signing:** none. SmartScreen's warning on the first install of each version is fine.
3. **Distribution:** GitHub releases with Tauri's built-in updater only.
4. **Background running:** on by default: stays in the tray when the window closes and starts with Windows.
