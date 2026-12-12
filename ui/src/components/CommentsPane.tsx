import { For, Show, createEffect, createMemo, createResource, createSignal, on, onCleanup } from "solid-js";
import { openUrl } from "@tauri-apps/plugin-opener";
import { core, errorText, type ChatRow, type EventEntry } from "../lib/core";
import {
  COMMENT_FILE_MAX,
  COMMENT_QUICK_REACTIONS,
  COMMENTS_REFRESH_MS,
  commentMediaKind,
  formatDuration,
  isNearEnd,
  mediaLabel,
  quoteText,
  sameSender,
  toggledReaction,
  uploadProblem,
  withCommentReaction,
} from "../lib/comments";
import { avatarHue, clock, dayLabel } from "../lib/format";
import { commentAvatarUrl, telegramCommentFileUrl, telegramCommentMediaUrl } from "../lib/media";
import { fileSize, isMedia } from "../lib/messages";
import { openContextMenu, showError, showToast } from "../lib/overlays";
import { refreshLinkedChat } from "../lib/linkedChat";
import { session, setLiveComments } from "../lib/session";
import { COMMENT_CAPTION_MAX, COMMENT_UPLOAD_MAX, commentsLabel, type TgComment, type TgComments } from "../lib/telegram";
import { openTelegramLink } from "../lib/telegramActions";
import { isRoomTranslated } from "../lib/translation";
import { Avatar } from "./Avatar";
import { Icon } from "./Icon";

/** Opens a comment's link: Telegram's in its app, a website's in the browser. */
function open(url: string) {
  if (url.startsWith("tg://")) openTelegramLink(url);
  else if (/^https?:\/\//i.test(url)) openUrl(url).catch(showError);
}

/** A sender's name colour, like the chat's. */
const nameColour = (id: string) => `hsl(${avatarHue(id)} 55% 58%)`;

/**
 * A Telegram channel post's comments (its discussion group's replies), which the bridge doesn't bring over, drawn as a
 * chat like Telegram's comments: the post at the top, "Discussion started", day dividers, the comments as bubbles
 * (pictures, names in their colour, answers quoting the comment they answer, photos, videos, voice messages, files,
 * reactions) and a field to comment, answer or post a file. Read and written in the bridged discussion group's Matrix
 * room when it has one (the core sends each change), else through omnia's server, read again every 15 s while open.
 * A translated chat's comments are translated too. Port of omnia-android's
 * `OmniaTelegramCommentsDialog`.
 */
export function CommentsPane(props: { roomId: string; eventId: string; room: ChatRow | null }) {
  let scroller!: HTMLDivElement;
  const [comments, setComments] = createSignal<TgComments | null>(null);
  const [failed, setFailed] = createSignal<unknown>(null);
  const [replyTo, setReplyTo] = createSignal<TgComment | null>(null);
  const [draft, setDraft] = createSignal("");
  const [sending, setSending] = createSignal(false);
  const [sendFailed, setSendFailed] = createSignal(false);
  const [translated, setTranslated] = createSignal(isRoomTranslated(session.openRoomId()));
  const key = () => `${props.roomId} ${props.eventId}`;

  /** Shows `next`, keeping the reader where they are unless they were at the end (then new comments come into view). */
  function show(next: TgComments) {
    const follow = comments() === null || isNearEnd(scroller);
    setComments(next);
    if (follow) requestAnimationFrame(() => (scroller.scrollTop = scroller.scrollHeight));
  }

  /**
   * The comments come from the bridged discussion group's Matrix room (`live`): the core sends each change, so they
   * aren't read again, and what's posted, attached and reacted to goes there too. Otherwise they're omnia's server's.
   */
  const [live, setLive] = createSignal(false);
  /** The last comments the core gave (live), what a refused reaction goes back to. */
  let lastLive: TgComments | null = null;

  /** Opens the post's comments (live when its discussion group is bridged), or with `quiet` reads the server's again. */
  async function load(quiet = false) {
    const asked = key();
    if (!quiet) setFailed(null);
    try {
      const answer = quiet ? await core.telegramComments(props.roomId, props.eventId) : await core.openTelegramComments(props.roomId, props.eventId);
      if (asked !== key()) return;
      if (!quiet) setLive(answer.live === true);
      // Changes that arrived while the answer did are newer than it.
      const newer = answer.live ? session.liveComments() : null;
      const shown = newer && newer.roomId === props.roomId && newer.eventId === props.eventId ? newer.comments : answer;
      lastLive = answer.live ? shown : null;
      if (JSON.stringify(shown) !== JSON.stringify(comments())) show(shown);
    } catch (e) {
      if (asked === key() && !quiet) setFailed(e);
    }
  }

  createEffect(
    on(key, () => {
      const asked = key();
      setComments(null);
      setLive(false);
      lastLive = null;
      setLiveComments(null);
      setReplyTo(null);
      setDraft("");
      setSendFailed(false);
      // The earlier post's live comments stop first, so they can't end the ones about to open.
      core
        .closeTelegramComments()
        .catch(() => {})
        .then(() => {
          if (asked === key()) void load();
        });
    }),
  );
  // The core's changes to live comments.
  createEffect(() => {
    const change = session.liveComments();
    if (!live() || !change || change.roomId !== props.roomId || change.eventId !== props.eventId) return;
    lastLive = change.comments;
    show(change.comments);
  });
  // Server comments are kept current while open, like Telegram's (quietly: a failed read leaves what's shown). Live
  // ones keep themselves.
  const timer = setInterval(() => {
    if (comments() && !live() && !sending()) load(true);
  }, COMMENTS_REFRESH_MS);
  onCleanup(() => {
    clearInterval(timer);
    setLiveComments(null);
    core.closeTelegramComments().catch(() => {});
  });

  // The post the comments are under, from the open chat's timeline.
  const post = createMemo(() =>
    session.timeline.find((e): e is EventEntry => e.kind === "event" && (e as EventEntry).eventId === props.eventId) ?? null,
  );
  const postText = () => {
    const p = post();
    if (!p) return "";
    const c = p.content as { caption?: string | null; body?: string };
    return (c.caption ?? c.body ?? (isMedia(p.content) ? "" : p.summary)) || "";
  };

  // Translated like the chat they're under (or from the head's button): original to translation.
  const [translations] = createResource(
    () => (translated() ? { list: comments(), post: postText() } : undefined),
    async ({ list, post }) => {
      const texts = [...new Set([post, ...(list?.comments ?? []).map((x) => x.text)].filter((t) => t.trim()))];
      if (texts.length === 0) return new Map<string, string>();
      const answer = await core.translate(texts, null);
      return new Map(texts.flatMap((t, i): [string, string][] => (answer.results[i] ? [[t, answer.results[i]!.text]] : [])));
    },
  );
  const translation = (text: string) => (translated() ? (translations.latest?.get(text) ?? null) : null);
  const telegramLink = () => comments()?.link ?? session.telegramExtras[props.eventId]?.link ?? null;
  const byId = createMemo(() => new Map((comments()?.comments ?? []).map((c) => [c.id, c])));

  function afterPosting() {
    setDraft("");
    setReplyTo(null);
    refreshLinkedChat();
    // Live comments show what was posted when it arrives from the group.
    if (!live()) load(true);
  }

  async function send() {
    const text = draft().trim();
    const gen = session.generation();
    if (!text || sending() || gen === null) return;
    setSending(true);
    setSendFailed(false);
    try {
      await core.sendTelegramComment(gen, props.roomId, props.eventId, text, replyTo()?.id ?? null);
      afterPosting();
    } catch (e) {
      console.warn("Couldn't post a Telegram comment", errorText(e));
      setSendFailed(true);
    } finally {
      setSending(false);
    }
  }

  function attach() {
    const input = document.createElement("input");
    input.type = "file";
    input.addEventListener("change", async () => {
      const file = input.files?.[0];
      const gen = session.generation();
      if (!file || gen === null) return;
      const caption = draft().trim();
      const problem = uploadProblem(file.size, caption, COMMENT_UPLOAD_MAX, COMMENT_CAPTION_MAX);
      if (problem) return showToast(problem);
      setSending(true);
      setSendFailed(false);
      try {
        const bytes = new Uint8Array(await file.arrayBuffer());
        await core.sendTelegramCommentFile(gen, props.roomId, props.eventId, bytes, file.name, file.type || null, caption || null, replyTo()?.id ?? null);
        afterPosting();
      } catch (e) {
        console.warn("Couldn't post a Telegram file comment", errorText(e));
        setSendFailed(true);
      } finally {
        setSending(false);
      }
    });
    input.click();
  }

  /** Sets (or with null takes back) the user's reaction: shown at once, put back if Telegram refuses it. */
  function react(comment: TgComment, emoji: string | null) {
    const shown = comments();
    if (!shown) return;
    setComments({ ...shown, comments: shown.comments.map((c) => (c.id === comment.id ? withCommentReaction(c, emoji) : c)) });
    core.reactToTelegramComment(props.roomId, props.eventId, comment.id, emoji).catch(() => {
      showError("Couldn't react to the comment. The group may not allow that reaction.");
      if (live()) {
        if (lastLive) setComments(lastLive);
      } else {
        load(true);
      }
    });
  }

  function menu(comment: TgComment, x: number, y: number) {
    openContextMenu({
      x,
      y,
      items: [
        { kind: "reactions", keys: COMMENT_QUICK_REACTIONS, chosen: comment.chosen, onSelect: (emoji) => react(comment, toggledReaction(comment, emoji)) },
        { kind: "item", label: "Reply", onSelect: () => setReplyTo(comment) },
        ...(comment.text.trim() ? [{ kind: "item" as const, label: "Copy", onSelect: () => navigator.clipboard.writeText(comment.text).catch(showError) }] : []),
        ...(comment.link ? [{ kind: "item" as const, label: "Open in Telegram", onSelect: () => openTelegramLink(comment.link!) }] : []),
      ],
    });
  }

  return (
    <div class="comments-pane">
      <div class="comments-head">
        <span>{comments() && comments()!.total > 0 ? commentsLabel(comments()!.total) : "Comments"}</span>
        <button
          class="icon-button"
          classList={{ active: translated() }}
          aria-label={translated() ? "Show original" : "Translate"}
          title={translated() ? "Show original" : "Translate"}
          onClick={() => setTranslated(!translated())}
        >
          <Icon name="translate" size={18} />
        </button>
        <Show when={telegramLink()}>
          {(link) => (
            <button class="icon-button" aria-label="Open in Telegram" title="Open in Telegram" onClick={() => openTelegramLink(link())}>
              <Icon name="openWith" size={18} />
            </button>
          )}
        </Show>
      </div>
      <div class="comments-scroller selectable" ref={scroller}>
        <Show when={post()}>
          {(p) => (
            <div class="comment-row">
              <Avatar id={props.room?.roomId ?? p().sender} name={props.room?.name ?? p().senderName} avatar={props.room?.avatar ?? p().senderAvatar} size={32} />
              <div class="comment-bubble">
                <div class="comment-name" style={{ color: "var(--accent)" }}>
                  {props.room?.name ?? p().senderName}
                </div>
                <Show when={isMedia(p().content)}>
                  <div class="comment-media-label">📷 Photo or video</div>
                </Show>
                <Show when={postText().trim()}>
                  <div class="comment-text comment-post-text">{translation(postText()) ?? postText()}</div>
                  <Show when={translation(postText())}>
                    <span class="translation-mark">✨ Translated</span>
                  </Show>
                </Show>
                <span class="comment-time">{clock(p().timestamp)}</span>
              </div>
            </div>
          )}
        </Show>
        <div class="comment-notice-wrap">
          <Show when={failed()}>
            <span class="comment-notice" title={errorText(failed())}>
              Couldn't load the comments. Try again, or open them in Telegram.
            </span>
            <button class="button quiet" onClick={() => load()}>
              Try again
            </button>
          </Show>
          <Show when={!failed() && comments() === null}>
            <span class="comment-notice">Loading…</span>
          </Show>
          <Show when={comments()}>
            {(c) => <span class="comment-notice">{c().comments.length === 0 ? "No comments yet." : "Discussion started"}</span>}
          </Show>
        </div>
        <For each={comments()?.comments ?? []}>
          {(comment, i) => {
            const list = () => comments()?.comments ?? [];
            const previous = () => list()[i() - 1];
            const next = () => list()[i() + 1];
            const newDay = () => !previous() || dayLabel(previous()!.timestamp) !== dayLabel(comment.timestamp);
            return (
              <>
                <Show when={newDay()}>
                  <div class="comment-notice-wrap">
                    <span class="comment-notice">{dayLabel(comment.timestamp)}</span>
                  </div>
                </Show>
                <CommentBubble
                  comment={comment}
                  roomId={props.roomId}
                  eventId={props.eventId}
                  answered={comment.replyTo !== null ? (byId().get(comment.replyTo) ?? null) : null}
                  translation={translation(comment.text)}
                  showName={newDay() || !sameSender(previous(), comment)}
                  showAvatar={!sameSender(next(), comment)}
                  onMenu={(x, y) => menu(comment, x, y)}
                  onReact={(emoji) => react(comment, toggledReaction(comment, emoji))}
                  onQuote={(id) => scroller.querySelector(`[data-comment="${id}"]`)?.scrollIntoView({ block: "center", behavior: "smooth" })}
                />
              </>
            );
          }}
        </For>
      </div>
      <Show when={comments() && !failed()}>
        <form
          class="comment-composer"
          onSubmit={(e) => {
            e.preventDefault();
            send();
          }}
        >
          <Show when={sendFailed()}>
            <div class="comment-send-failed">Your comment wasn't posted. Try again, or comment in Telegram.</div>
          </Show>
          <Show when={replyTo()}>
            {(answered) => (
              <div class="comment-replying">
                <Icon name="reply" size={18} />
                <Quote comment={answered()} />
                <button type="button" class="icon-button" aria-label="Cancel reply" onClick={() => setReplyTo(null)}>
                  <Icon name="close" size={16} />
                </button>
              </div>
            )}
          </Show>
          <div class="comment-field-row">
            <button type="button" class="icon-button" aria-label="Attach a photo, video or file" title="Attach a photo, video or file" disabled={sending()} onClick={attach}>
              <Icon name="paperclip" size={20} />
            </button>
            <textarea
              class="field"
              rows="1"
              placeholder={replyTo() ? "Answer" : "Comment"}
              value={draft()}
              onInput={(e) => setDraft(e.currentTarget.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
                  e.preventDefault();
                  send();
                } else if (e.key === "Escape" && replyTo()) {
                  e.preventDefault();
                  e.stopPropagation();
                  setReplyTo(null);
                }
              }}
            />
            <button class="icon-button send" aria-label="Send" title="Send" disabled={sending() || !draft().trim()}>
              <Show when={!sending()} fallback={<span class="spinner small" />}>
                <Icon name="send" size={20} />
              </Show>
            </button>
          </div>
        </form>
      </Show>
    </div>
  );
}

/** The comment an answer quotes: a line in the sender's colour, their name and the start of their comment. */
function Quote(props: { comment: TgComment; onClick?: () => void }) {
  const colour = () => nameColour(props.comment.senderPeer ?? props.comment.sender);
  return (
    <button type="button" class="comment-quote" style={{ "--quote": colour() }} onClick={() => props.onClick?.()} disabled={!props.onClick}>
      <span class="comment-quote-name">{props.comment.sender}</span>
      <span class="comment-quote-text">{quoteText(props.comment)}</span>
    </button>
  );
}

function CommentBubble(props: {
  comment: TgComment;
  roomId: string;
  eventId: string;
  answered: TgComment | null;
  translation: string | null;
  showName: boolean;
  showAvatar: boolean;
  onMenu: (x: number, y: number) => void;
  onReact: (emoji: string) => void;
  onQuote: (id: number) => void;
}) {
  const c = () => props.comment;
  const who = () => c().senderPeer ?? c().sender;
  return (
    <div class="comment-row" data-comment={c().id}>
      <span class="comment-avatar">
        <Show when={props.showAvatar}>
          <Avatar id={who()} name={c().sender} size={32} src={commentAvatarUrl(c().senderPeer, 32)} />
        </Show>
      </span>
      <div
        class="comment-bubble"
        onContextMenu={(e) => {
          e.preventDefault();
          props.onMenu(e.clientX, e.clientY);
        }}
        onClick={(e) => {
          // A click on the bubble itself (not a link, a player or a reaction) opens its menu, as a tap does on the phone.
          if ((e.target as HTMLElement).closest("button, a, audio, video, img")) return;
          if (window.getSelection()?.toString()) return;
          props.onMenu(e.clientX, e.clientY);
        }}
      >
        <Show when={props.showName}>
          <div class="comment-name" style={{ color: nameColour(who()) }}>
            {c().sender}
          </div>
        </Show>
        <Show when={props.answered}>{(answered) => <Quote comment={answered()} onClick={() => props.onQuote(answered().id)} />}</Show>
        <CommentMedia comment={c()} roomId={props.roomId} eventId={props.eventId} />
        <Show when={c().text.trim()}>
          <div class="comment-text">{props.translation ?? c().text}</div>
          <Show when={props.translation}>
            <span class="translation-mark">✨ Translated</span>
          </Show>
        </Show>
        <Show when={c().links.length > 0}>
          <div class="comment-links">
            <For each={c().links}>
              {([text, url]) => (
                <button class="comment-link" title={url} onClick={() => open(url)}>
                  <span class="comment-link-text">{text}</span>
                  <Show when={text !== url}>
                    <span class="comment-link-url">{url}</span>
                  </Show>
                </button>
              )}
            </For>
          </div>
        </Show>
        <Show when={c().reactions.length > 0}>
          <div class="reactions comment-reactions">
            <For each={c().reactions}>
              {([emoji, count]) => (
                <button class="reaction" classList={{ own: c().chosen.includes(emoji) }} onClick={() => props.onReact(emoji)}>
                  <span class="reaction-key">{emoji}</span>
                  <span class="reaction-count">{count}</span>
                </button>
              )}
            </For>
          </div>
        </Show>
        <span class="comment-time">{clock(c().timestamp)}</span>
      </div>
    </div>
  );
}

/** A comment's photo, sticker, video, voice message or file, from omnia's server. */
function CommentMedia(props: { comment: TgComment; roomId: string; eventId: string }) {
  const c = () => props.comment;
  const [pictureFailed, setPictureFailed] = createSignal(false);
  const [playing, setPlaying] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const tooBig = () => (c().size ?? 0) > COMMENT_FILE_MAX;
  const inTelegram = () => c().link && openTelegramLink(c().link!);
  const fileUrl = () => telegramCommentFileUrl(props.roomId, props.eventId, c().id);

  async function openFile() {
    if (busy()) return;
    if (tooBig()) return inTelegram();
    setBusy(true);
    try {
      await core.openTelegramCommentFile(props.roomId, props.eventId, c().id, c().fileName || `comment-${c().id}`);
    } catch (e) {
      showError(`Couldn't open the file (${errorText(e)}). Opening it in Telegram.`);
      inTelegram();
    } finally {
      setBusy(false);
    }
  }

  const picture = () => (
    <Show
      when={!pictureFailed()}
      fallback={
        <button class="comment-media-label link-button" onClick={inTelegram} disabled={!c().link}>
          {mediaLabel(c().media ?? "photo")} (open in Telegram)
        </button>
      }
    >
      <img
        class="comment-picture"
        classList={{ sticker: c().media === "sticker" }}
        src={telegramCommentMediaUrl(props.roomId, props.eventId, c().id) ?? undefined}
        alt={mediaLabel(c().media ?? "photo")}
        loading="lazy"
        onError={() => setPictureFailed(true)}
        onClick={inTelegram}
      />
    </Show>
  );

  return (
    <Show when={commentMediaKind(c())}>
      {(kind) => (
        <>
          <Show when={kind() === "picture"}>{picture()}</Show>
          <Show when={kind() === "video"}>
            <Show
              when={playing()}
              fallback={
                <div class="comment-video">
                  {picture()}
                  <button class="comment-play" aria-label="Play" onClick={() => (tooBig() ? inTelegram() : setPlaying(true))}>
                    <Icon name="play" size={22} />
                  </button>
                  <Show when={c().duration !== null}>
                    <span class="comment-duration">{formatDuration(c().duration!)}</span>
                  </Show>
                </div>
              }
            >
              <video class="comment-picture" src={fileUrl() ?? undefined} controls autoplay onError={() => (setPlaying(false), showError("Couldn't play the video."))} />
            </Show>
          </Show>
          <Show when={kind() === "voice"}>
            <Show when={!tooBig()} fallback={<button class="comment-media-label link-button" onClick={inTelegram}>🎤 Voice message (open in Telegram)</button>}>
              <VoicePlayer src={fileUrl()} duration={c().duration} />
            </Show>
          </Show>
          <Show when={kind() === "file"}>
            <button class="comment-file" onClick={openFile} title={tooBig() ? "Over 50 MB: opens in Telegram" : "Open"}>
              <span class="comment-file-icon">
                <Show when={!busy()} fallback={<span class="spinner small" />}>
                  <Icon name={c().media === "video" ? "videoCall" : "file"} size={18} />
                </Show>
              </span>
              <span class="comment-file-text">
                <span class="comment-file-name">{c().fileName?.trim() || mediaLabel(c().media ?? "file")}</span>
                <Show when={c().duration !== null || (c().size ?? 0) > 0}>
                  <span class="comment-file-details">
                    {[c().duration !== null ? formatDuration(c().duration!) : null, (c().size ?? 0) > 0 ? fileSize(c().size) : null].filter(Boolean).join(" · ")}
                  </span>
                </Show>
              </span>
            </button>
          </Show>
          <Show when={kind() === "label"}>
            <button class="comment-media-label link-button" onClick={inTelegram} disabled={!c().link}>
              {mediaLabel(c().media!)}
              {c().media === "sticker" ? "" : " (open in Telegram)"}
            </button>
          </Show>
        </>
      )}
    </Show>
  );
}

/** A comment's voice message, played in place: play/pause, how far it is and its length. */
function VoicePlayer(props: { src: string | null; duration: number | null }) {
  let audio!: HTMLAudioElement;
  const [playing, setPlaying] = createSignal(false);
  const [at, setAt] = createSignal(0);
  const [length, setLength] = createSignal(props.duration ?? 0);
  const [failed, setFailed] = createSignal(false);
  onCleanup(() => audio?.pause());

  return (
    <div class="comment-voice">
      <button
        class="comment-voice-button"
        aria-label={playing() ? "Pause" : "Play"}
        disabled={failed()}
        onClick={() => (audio.paused ? audio.play().catch(() => setFailed(true)) : audio.pause())}
      >
        <Icon name={playing() ? "pause" : "play"} size={18} />
      </button>
      <input
        class="comment-voice-seek"
        type="range"
        min="0"
        max={length() || 1}
        step="0.1"
        value={at()}
        aria-label="Position"
        onInput={(e) => (audio.currentTime = Number(e.currentTarget.value))}
      />
      <span class="comment-voice-time">{failed() ? "Couldn't load" : formatDuration(playing() || at() > 0 ? at() : length())}</span>
      <audio
        ref={audio}
        src={props.src ?? undefined}
        preload="none"
        onPlay={() => setPlaying(true)}
        onPause={() => setPlaying(false)}
        onEnded={() => (setPlaying(false), setAt(0))}
        onTimeUpdate={() => setAt(audio.currentTime)}
        onLoadedMetadata={() => Number.isFinite(audio.duration) && setLength(audio.duration)}
        onError={() => setFailed(true)}
      />
    </div>
  );
}
