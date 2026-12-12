import { For, Show, createEffect, createMemo, createSignal, on, onCleanup } from "solid-js";
import { outgoingLanguage } from "../lib/translation";
import { core, errorText, type ComposerInfo, type RoomMembers, type VoiceRecording } from "../lib/core";
import { composerInsert, consumeInsert } from "../lib/composerBus";
import { formatEdit, type Format } from "../lib/markdown";
import { activeMention, ROOM_MENTION, searchMembers, type Member, type Mention } from "../lib/mentions";
import { lengthWarning } from "../lib/textLength";
import { editableText, fileSize, lastOwnEditable } from "../lib/messages";
import { session, liveGeneration, setComposerMode } from "../lib/session";
import { EmojiPicker } from "./EmojiPicker";
import { GifPicker } from "./GifPicker";
import type { Gif } from "../lib/gifs";
import { FormatBar } from "./FormatBar";
import { formatButton } from "../lib/composerPrefs";
import { Icon } from "./Icon";
import { MentionPicker } from "./MentionPicker";
import { VoiceRecorder } from "./VoiceRecorder";
import { ScheduledBar, SendLaterButton } from "./SendLater";
import { SendViaBar } from "./SendViaBar";
import { scheduleRoom, sendViaWarning, sendViaWarningTexts, warningKey } from "../lib/merged";
import { askToConfirm, showError } from "../lib/overlays";
import "./Composer.css";

/** Typing notices are sent again this often while typing (the server's default lasts 30 s). */
const TYPING_REFRESH_MS = 4000;
/** And stop after this long without a key. */
const TYPING_IDLE_MS = 5000;

type Attachment = { file: File; preview: string | null };

/** The composer's hint: a Google Messages chat says how it goes, like Google Messages does. */
export function messageHint(protocol: "rcs" | "sms" | null | undefined): string {
  return protocol === "rcs" ? "RCS message" : protocol === "sms" ? "Text message" : "Message";
}

export function Composer() {
  let input!: HTMLTextAreaElement;
  const [text, setText] = createSignal("");
  const [error, setError] = createSignal<string | null>(null);
  const [attachments, setAttachments] = createSignal<Attachment[]>([]);
  const [dragging, setDragging] = createSignal(false);
  /** What the open chat's network allows (the text length warning); null until the core answers. */
  const [info, setInfo] = createSignal<ComposerInfo | null>(null);
  /** The chat's members, fetched the first time `@` is typed in it. */
  const [members, setMembers] = createSignal<RoomMembers | null>(null);
  let membersAsked = false;
  /** People picked from the `@` list for the text being written. */
  const [picked, setPicked] = createSignal<Mention[]>([]);
  const [cursor, setCursor] = createSignal(0);
  const [mentionIndex, setMentionIndex] = createSignal(0);
  /** Where the `@` list was closed with Esc, so it stays shut for that `@`. */
  const [dismissedAt, setDismissedAt] = createSignal<number | null>(null);
  // The popup over the composer: the emoji or the GIF picker.
  const [popup, setPopup] = createSignal<"emoji" | "gif" | null>(null);
  const emojiOpen = () => popup() === "emoji";
  const [formatOpen, setFormatOpen] = createSignal(localStorage.getItem("omnia.formatBar") === "1");
  const [recording, setRecording] = createSignal(false);
  /** The text being written before an edit started, given back when the edit is cancelled. */
  let draft = "";

  // A new chat gets an empty composer with the cursor in it.
  createEffect(
    on(session.openRoomId, () => {
      setText("");
      setError(null);
      setPicked([]);
      setPopup(null);
      clearAttachments();
      queueMicrotask(() => input?.focus());
    }),
  );

  // What the new chat's network allows, and its members once `@` is typed.
  createEffect(
    on(session.generation, (gen) => {
      setInfo(null);
      setMembers(null);
      membersAsked = false;
      if (gen !== null) core.composerInfo(gen).then((i) => session.generation() === gen && setInfo(i), () => {});
    }),
  );
  // Picking another room of a merged chat changes where messages go, and so the network whose limit applies.
  createEffect(
    on(
      () => session.sendVia()?.selected,
      (selected) => {
        const gen = session.generation();
        if (selected === undefined || gen === null) return;
        core.composerInfo(gen).then((i) => session.generation() === gen && session.sendVia()?.selected === selected && setInfo(i), () => {});
      },
      { defer: true },
    ),
  );
  const warning = createMemo(() => lengthWarning(text(), info()?.features?.maxTextLength, info()?.networkName));

  // The `@name` being typed, and who it could be.
  const mention = createMemo(() => {
    const m = activeMention(text(), cursor());
    return m && m.start !== dismissedAt() ? m : null;
  });
  createEffect(() => {
    const gen = session.generation();
    if (mention() && gen !== null && !membersAsked) {
      membersAsked = true;
      core.roomMembers(gen).then(
        (m) => session.generation() === gen && setMembers(m),
        () => setMembers({ members: [], canMentionRoom: false }),
      );
    }
  });
  const mentionItems = createMemo<Member[]>(() => {
    const m = mention();
    const data = members();
    if (!m || !data) return [];
    const people = searchMembers(data.members, m.query);
    const everyone: Member[] = data.canMentionRoom && ROOM_MENTION.startsWith(m.query.toLowerCase()) ? [{ userId: ROOM_MENTION, name: "room", avatar: null }] : [];
    return m.query ? [...everyone, ...people] : [...people, ...everyone];
  });
  createEffect(on(() => mention()?.query, () => setMentionIndex(0)));
  createEffect(() => {
    if (!activeMention(text(), cursor())) setDismissedAt(null);
  });

  // Quote (the message menu) puts text at the cursor.
  createEffect(() => {
    const request = composerInsert();
    if (!request || !input) return;
    consumeInsert();
    const at = input.selectionEnd ?? input.value.length;
    const lead = at > 0 && input.value[at - 1] !== "\n" ? "\n" : "";
    replaceRange(at, at, lead + request.text);
  });

  // Editing puts the message's text in; replying just focuses.
  createEffect(
    on(session.composerMode, (mode, previous) => {
      if (mode?.kind === "edit") {
        if (previous?.kind !== "edit") draft = text();
        setText(editableText(mode.entry.content));
      } else if (previous?.kind === "edit") {
        setText(draft);
      }
      queueMicrotask(() => {
        grow();
        input?.focus();
        if (mode?.kind === "edit") input.setSelectionRange(input.value.length, input.value.length);
      });
    }),
  );

  // Typing notices.
  let typingSentAt = 0;
  let idleTimer: number | undefined;
  function typing(on: boolean) {
    const gen = session.generation();
    if (gen === null) return;
    window.clearTimeout(idleTimer);
    if (on) {
      if (Date.now() - typingSentAt > TYPING_REFRESH_MS) {
        typingSentAt = Date.now();
        core.setTyping(gen, true).catch(() => {});
      }
      idleTimer = window.setTimeout(() => typing(false), TYPING_IDLE_MS);
    } else if (typingSentAt) {
      typingSentAt = 0;
      core.setTyping(gen, false).catch(() => {});
    }
  }
  onCleanup(() => typing(false));

  /** Replaces text in the box the way typing would (so the browser's undo works), then selects `selStart` to
   * `selEnd`, which default to after the new text. */
  function replaceRange(from: number, to: number, insert: string, selStart = from + insert.length, selEnd = selStart) {
    input.focus();
    input.setSelectionRange(from, to);
    const done = insert === "" ? document.execCommand("delete") : document.execCommand("insertText", false, insert);
    if (!done) {
      input.setRangeText(insert, from, to, "end");
      input.dispatchEvent(new Event("input", { bubbles: true }));
    }
    input.setSelectionRange(selStart, selEnd);
    setCursor(selStart);
  }

  function applyFormat(format: Format) {
    const edit = formatEdit(input.value, input.selectionStart, input.selectionEnd, format);
    replaceRange(edit.from, edit.to, edit.insert, edit.selStart, edit.selEnd);
  }

  function pickMention(member: Member) {
    const m = mention();
    if (!m) return;
    const room = member.userId === ROOM_MENTION;
    if (!room) setPicked([...picked().filter((p) => p.userId !== member.userId), { userId: member.userId, name: member.name }]);
    replaceRange(m.start, cursor(), `@${member.name} `);
  }

  function insertEmoji(emoji: string) {
    const at = input.selectionStart ?? input.value.length;
    setPopup(null);
    replaceRange(at, input.selectionEnd ?? at, emoji);
  }

  function toggleFormatBar() {
    const open = !formatOpen();
    setFormatOpen(open);
    localStorage.setItem("omnia.formatBar", open ? "1" : "0");
    input?.focus();
  }

  /** Sends a GIF picked in the GIF picker straight away, as a reply if the composer is replying. */
  async function sendGif(gif: Gif) {
    setPopup(null);
    const gen = await liveGeneration();
    if (gen === null) return;
    const mode = session.composerMode();
    const replyTo = mode?.kind === "reply" ? mode.entry.eventId : null;
    if (mode?.kind === "reply") setComposerMode(null);
    input?.focus();
    try {
      await core.sendGif(gen, gif.send, gif.title, replyTo);
      setError(null);
    } catch (e) {
      setError(errorText(e));
    }
  }

  // The popup closes on a click anywhere else.
  const closeEmoji = (e: MouseEvent) => {
    if (popup() && !(e.target as Element).closest(".composer-popup, .emoji-button, .gif-button")) setPopup(null);
  };
  window.addEventListener("mousedown", closeEmoji);
  onCleanup(() => window.removeEventListener("mousedown", closeEmoji));

  /** The mentions of the text being sent: the people picked whose name is still in it, and `@room` if it may. */
  function mentionsOf(body: string) {
    return {
      users: picked().filter((p) => body.includes(`@${p.name}`)),
      room: members()?.canMentionRoom === true && /(^|[^\p{L}\p{N}])@room(?![\p{L}\p{N}])/u.test(body),
    };
  }

  /** Sends a recording (VoiceRecorder), as a reply if the composer is replying. */
  async function sendVoice(voice: VoiceRecording) {
    const mode = session.composerMode();
    const gen = await liveGeneration();
    if (gen === null) return;
    const replyTo = mode?.kind === "reply" ? mode.entry.eventId : null;
    setComposerMode(null);
    await core.sendVoice(gen, voice, replyTo);
    setError(null);
  }

  function grow() {
    if (!input) return;
    input.style.height = "auto";
    input.style.height = `${Math.min(input.scrollHeight, 200)}px`;
  }

  function addFiles(files: Iterable<File>) {
    const added = [...files].map((file) => ({ file, preview: file.type.startsWith("image/") ? URL.createObjectURL(file) : null }));
    if (added.length) setAttachments([...attachments(), ...added]);
    input?.focus();
  }

  function removeAttachment(a: Attachment) {
    if (a.preview) URL.revokeObjectURL(a.preview);
    setAttachments(attachments().filter((x) => x !== a));
  }

  function clearAttachments() {
    attachments().forEach((a) => a.preview && URL.revokeObjectURL(a.preview));
    setAttachments([]);
  }

  /** Who the composer is replying to, for the Send later dialog. */
  const replyName = () => {
    const mode = session.composerMode();
    return mode?.kind === "reply" ? (mode.entry.own ? "yourself" : mode.entry.senderName) : null;
  };

  function pickFiles() {
    const picker = document.createElement("input");
    picker.type = "file";
    picker.multiple = true;
    picker.addEventListener("change", () => picker.files && addFiles(picker.files));
    picker.click();
  }

  // Pairs of networks (theirs > chosen) already sent on anyway in this chat, so it doesn't ask again.
  let sentAnyway = new Set<string>();
  createEffect(on(() => session.openRoomId(), () => (sentAnyway = new Set())));

  /** Sending a new typed message on another network than the other person last wrote on asks first. */
  function send() {
    const mode = session.composerMode();
    const warning = text().trim() && attachments().length === 0 ? sendViaWarning(session.sendVia(), mode?.kind ?? "normal", sentAnyway) : null;
    if (!warning) return sendNow();
    const t = sendViaWarningTexts(warning);
    askToConfirm({
      title: t.title,
      text: t.text,
      confirm: t.switchTo,
      onConfirm: () => {
        const gen = session.generation();
        // Send once the core has switched rooms.
        if (gen === null) return;
        core.selectSendRoom(gen, warning.theirs.roomId).then(() => sendNow(), showError);
      },
      other: {
        label: t.anyway,
        onSelect: () => {
          sentAnyway.add(warningKey(warning));
          void sendNow();
        },
      },
    });
  }

  async function sendNow() {
    const body = text();
    const mode = session.composerMode();
    const files = attachments();
    // In a chat opened at an older message, new messages go to the live chat (opened again first); an edit stays,
    // as its message is in the timeline shown.
    const gen = mode?.kind === "edit" ? session.generation() : await liveGeneration();
    if (gen === null || (!body.trim() && files.length === 0 && mode?.kind !== "edit")) return;
    setText("");
    queueMicrotask(grow);
    typing(false);
    try {
      if (mode?.kind === "edit") {
        setComposerMode(null);
        draft = "";
        setText("");
        await core.editMessage(gen, mode.entry.id, body, mentionsOf(body));
      } else {
        const replyTo = mode?.kind === "reply" ? mode.entry.eventId : null;
        // The chat's outgoing translation ("Translate my messages into …" on its bar).
        const translateTo = outgoingLanguage(session.openRoomId());
        setComposerMode(null);
        if (files.length > 0) {
          clearAttachments();
          // The text is the caption of the first file (sent as its own message on networks that drop captions).
          for (const [i, a] of files.entries()) {
            const bytes = new Uint8Array(await a.file.arrayBuffer());
            await core.sendFile(gen, bytes, a.file.name || "pasted", i === 0 ? body.trim() || null : null, i === 0 ? replyTo : null, translateTo);
          }
        } else {
          await core.sendText(gen, body, replyTo, mentionsOf(body), translateTo);
        }
      }
      setPicked([]);
      setError(null);
    } catch (e) {
      setError(errorText(e));
      setText(body);
    }
  }

  // Files dropped anywhere on the chat.
  function onDragOver(e: DragEvent) {
    if (session.generation() === null || !e.dataTransfer?.types.includes("Files")) return;
    e.preventDefault();
    setDragging(true);
  }
  function onDrop(e: DragEvent) {
    setDragging(false);
    if (!e.dataTransfer?.files.length || session.generation() === null) return;
    e.preventDefault();
    addFiles(e.dataTransfer.files);
  }
  const onDragLeave = (e: DragEvent) => e.relatedTarget === null && setDragging(false);
  window.addEventListener("dragover", onDragOver);
  window.addEventListener("drop", onDrop);
  window.addEventListener("dragleave", onDragLeave);
  onCleanup(() => {
    window.removeEventListener("dragover", onDragOver);
    window.removeEventListener("drop", onDrop);
    window.removeEventListener("dragleave", onDragLeave);
  });

  function onKeyDown(e: KeyboardEvent) {
    if (e.isComposing) return;
    // The `@` list takes the arrows, Enter, Tab and Esc while it's open.
    const items = mentionItems();
    if (items.length > 0 && mention()) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        setMentionIndex((mentionIndex() + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length);
        return;
      }
      if ((e.key === "Enter" && !e.shiftKey) || e.key === "Tab") {
        e.preventDefault();
        pickMention(items[Math.min(mentionIndex(), items.length - 1)]);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        setDismissedAt(mention()!.start);
        return;
      }
    }
    if (e.key === "Escape" && popup()) {
      e.preventDefault();
      e.stopPropagation();
      setPopup(null);
      return;
    }
    // Formatting shortcuts. Ctrl+K stays the jump-to-chat shortcut, so links are Ctrl+Shift+K.
    if ((e.ctrlKey || e.metaKey) && !e.altKey) {
      const key = e.key.toLowerCase();
      const format: Format | null = e.shiftKey
        ? key === "x" ? "strike" : key === "k" ? "link" : null
        : key === "b" ? "bold" : key === "i" ? "italic" : key === "e" ? "code" : null;
      if (format) {
        e.preventDefault();
        applyFormat(format);
        return;
      }
    }
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      send();
    } else if (e.key === "Escape" && (session.composerMode() || attachments().length)) {
      e.preventDefault();
      e.stopPropagation();
      setComposerMode(null);
      clearAttachments();
    } else if (e.key === "ArrowUp" && text() === "" && !session.composerMode()) {
      const last = lastOwnEditable(session.timeline);
      if (last) {
        e.preventDefault();
        setComposerMode({ kind: "edit", entry: last });
      }
    }
  }

  return (
    <div class="composer">
      <Show when={dragging()}>
        <div class="drop-hint">Drop files to send them</div>
      </Show>
      <Show when={error()}>
        <div class="composer-error error">{error()}</div>
      </Show>
      <Show when={session.composerMode()}>
        {(mode) => (
          <div class="composer-mode">
            <Icon name={mode().kind === "edit" ? "edit" : "reply"} size={16} />
            <div class="composer-mode-text">
              <span class="composer-mode-title">
                {mode().kind === "edit" ? "Editing" : `Replying to ${mode().entry.own ? "yourself" : mode().entry.senderName}`}
              </span>
              <span class="composer-mode-quote">{mode().entry.summary}</span>
            </div>
            <button class="icon-button" aria-label="Cancel" onClick={() => setComposerMode(null)}>
              <Icon name="close" size={18} />
            </button>
          </div>
        )}
      </Show>
      <Show when={attachments().length > 0}>
        <div class="attachments">
          <For each={attachments()}>
            {(a) => (
              <div class="attachment">
                <Show when={a.preview} fallback={<span class="attachment-icon"><Icon name="file" /></span>}>
                  <img src={a.preview!} alt="" />
                </Show>
                <span class="attachment-name">{a.file.name || "Pasted picture"}</span>
                <span class="attachment-size">{fileSize(a.file.size)}</span>
                <button class="attachment-remove" aria-label="Remove" onClick={() => removeAttachment(a)}>
                  <Icon name="close" size={14} />
                </button>
              </div>
            )}
          </For>
        </div>
      </Show>
      <ScheduledBar />
      <Show when={warning()}>
        <div class="composer-warning">{warning()}</div>
      </Show>
      <Show when={mentionItems().length > 0}>
        <MentionPicker items={mentionItems()} selected={mentionIndex()} onPick={pickMention} onHover={setMentionIndex} />
      </Show>
      <Show when={popup()}>
        <div
          class="composer-popup"
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.preventDefault();
              e.stopPropagation();
              setPopup(null);
              input?.focus();
            }
          }}
        >
          <Show when={popup() === "gif"} fallback={<EmojiPicker onSelect={insertEmoji} />}>
            <GifPicker onPick={sendGif} />
          </Show>
        </div>
      </Show>
      <SendViaBar />
      <Show when={formatButton() && formatOpen() && !recording()}>
        <FormatBar onFormat={applyFormat} />
      </Show>
      <div class="composer-row">
        <button
          class="icon-button attach-button"
          style={{ display: recording() ? "none" : undefined }}
          aria-label="Attach files"
          onClick={pickFiles}
          disabled={session.generation() === null || session.composerMode()?.kind === "edit"}
        >
          <Icon name="plus" size={24} />
        </button>
        <div class="composer-field" style={{ display: recording() ? "none" : undefined }}>
        <textarea
          ref={input}
          class="composer-input"
          rows={1}
          placeholder={attachments().length ? "Add a caption" : messageHint(info()?.features?.textingProtocol)}
          value={text()}
          onInput={(e) => {
            setText(e.currentTarget.value);
            setCursor(e.currentTarget.selectionStart);
            grow();
            typing(e.currentTarget.value.length > 0);
          }}
          onBlur={() => typing(false)}
          onPaste={(e) => {
            const files = e.clipboardData?.files;
            if (files?.length) {
              e.preventDefault();
              addFiles(files);
            }
          }}
          onKeyDown={onKeyDown}
          onKeyUp={(e) => setCursor(e.currentTarget.selectionStart)}
          onClick={(e) => setCursor(e.currentTarget.selectionStart)}
        />
          <button
            class="icon-button emoji-button"
            classList={{ active: emojiOpen() }}
            aria-label="Emoji"
            title="Emoji"
            onClick={() => setPopup(emojiOpen() ? null : "emoji")}
          >
            <Icon name="smile" size={20} />
          </button>
        </div>
        <Show when={formatButton()}>
          <button
            class="icon-button attach-button format-toggle"
            classList={{ active: formatOpen() }}
            style={{ display: recording() ? "none" : undefined }}
            aria-label="Formatting"
            title="Formatting"
            onClick={toggleFormatBar}
          >
            Aa
          </button>
        </Show>
        <button
          class="icon-button attach-button gif-button"
          classList={{ active: popup() === "gif" }}
          style={{ display: recording() ? "none" : undefined }}
          aria-label="GIF"
          title="GIF"
          disabled={session.generation() === null || session.composerMode()?.kind === "edit"}
          onClick={() => setPopup(popup() === "gif" ? null : "gif")}
        >
          <span class="gif-mark">GIF</span>
        </button>
        <SendLaterButton
          text={text()}
          replyTo={session.composerMode()?.kind === "reply" ? session.composerMode()!.entry.eventId : null}
          replyName={replyName()}
          room={scheduleRoom(session.composerMode()?.kind === "reply" ? session.composerMode()!.entry.roomId : null, session.sendVia(), session.openRoomId())}
          disabled={session.composerMode()?.kind === "edit" || attachments().length > 0}
          onScheduled={() => {
            setText("");
            setComposerMode(null);
            queueMicrotask(() => {
              grow();
              input?.focus();
            });
          }}
        />
        <Show
          when={text().trim() || attachments().length > 0 || session.composerMode()?.kind === "edit"}
          fallback={
            <VoiceRecorder
              disabled={session.generation() === null}
              onSend={sendVoice}
              onError={setError}
              onActive={setRecording}
            />
          }
        >
          <button
            class="send-button"
            aria-label={session.composerMode()?.kind === "edit" ? "Save" : "Send"}
            disabled={(!text().trim() && attachments().length === 0) || session.generation() === null}
            onClick={send}
          >
            <Icon name={session.composerMode()?.kind === "edit" ? "check" : "send"} size={20} />
          </button>
        </Show>
      </div>
    </div>
  );
}
