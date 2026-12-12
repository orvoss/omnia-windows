import { For, Show, createEffect, createMemo, createSignal, on, onMount } from "solid-js";
import { Portal } from "solid-js/web";
import { fromDateTimeInputs, toDateTimeInputs } from "../lib/chatList";
import { core } from "../lib/core";
import { showToast, showError } from "../lib/overlays";
import { scheduled } from "../lib/scheduled";
import { needsThisPc, quickTimes, scheduledCountText, scheduledFor, scheduledTime, type ScheduledMessage } from "../lib/sendLater";
import { session } from "../lib/session";
import { Icon } from "./Icon";
import "./Recovery.css"; // the dialog's look
import "./SendLater.css";

/** The open chat's rooms: a merged chat has several. */
function openRoomIds(): string[] {
  const open = session.openRoomId();
  if (!open) return [];
  const row = session.rooms.find((r) => r.roomId === open || r.mergedRoomIds.includes(open));
  return row ? [row.roomId, ...row.mergedRoomIds] : [open];
}

/** The messages scheduled in the open chat. */
const chatScheduled = createMemo(() => scheduledFor(scheduled(), openRoomIds()));

/** A clock button next to Send: opens the dialog to schedule what's in the composer (`text`) for later. */
export function SendLaterButton(props: { text: string; replyTo: string | null; replyName: string | null; room: string | null; disabled?: boolean; onScheduled: () => void }) {
  const [open, setOpen] = createSignal(false);
  return (
    <>
      <button class="icon-button send-later-button" aria-label="Send later" title="Send later" disabled={props.disabled || !session.openRoomId()} onClick={() => setOpen(true)}>
        <Icon name="clock" size={20} />
      </button>
      <Show when={open()}>
        <ScheduleDialog
          initialText={props.text}
          replyTo={props.replyTo}
          replyName={props.replyName}
          room={props.room}
          onClose={() => setOpen(false)}
          onScheduled={() => {
            setOpen(false);
            props.onScheduled();
          }}
        />
      </Show>
    </>
  );
}

function ScheduleDialog(props: { initialText: string; replyTo: string | null; replyName: string | null; room: string | null; onClose: () => void; onScheduled: () => void }) {
  const now = Date.now();
  const quick = quickTimes(now);
  const [body, setBody] = createSignal(props.initialText);
  /** The chosen quick time's index, or -1 for the date and time below. */
  const [choice, setChoice] = createSignal(0);
  const start = toDateTimeInputs(quick[0].at);
  const [date, setDate] = createSignal(start.date);
  const [time, setTime] = createSignal(start.time);
  const [busy, setBusy] = createSignal(false);
  const at = () => (choice() >= 0 ? quick[choice()].at : fromDateTimeInputs(date(), time()));
  const past = () => choice() < 0 && (at() ?? Infinity) <= Date.now();
  let input!: HTMLTextAreaElement;
  onMount(() => input.focus());

  async function submit(e: Event) {
    e.preventDefault();
    const when = at();
    // A merged chat's room the message is meant for (a reply's, or the Send via bar's), not just the opened one.
    const roomId = props.room ?? session.openRoomId();
    if (when === null || past() || !body().trim() || !roomId || busy()) return;
    setBusy(true);
    try {
      await core.scheduleMessage(roomId, body(), when, props.replyTo);
      showToast(`Scheduled for ${scheduledTime(when)}`);
      props.onScheduled();
    } catch (error) {
      showError(error);
      setBusy(false);
    }
  }

  return (
    <Portal>
      <div class="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && props.onClose()}>
        <form
          class="dialog send-later-dialog"
          onSubmit={submit}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.stopPropagation();
              props.onClose();
            }
          }}
        >
          <h2>Send later</h2>
          <Show when={props.replyName}>
            <p class="send-later-reply">Replying to {props.replyName}</p>
          </Show>
          <textarea ref={input} class="field send-later-message" rows={3} placeholder="Message" aria-label="Message" value={body()} onInput={(e) => setBody(e.currentTarget.value)} />
          <div class="send-later-times" role="radiogroup" aria-label="When">
            <For each={quick}>
              {(q, i) => (
                <button type="button" role="radio" aria-checked={choice() === i()} class="send-later-time" classList={{ chosen: choice() === i() }} onClick={() => setChoice(i())}>
                  <span>{q.label}</span>
                  <span class="send-later-when">{scheduledTime(q.at, now)}</span>
                </button>
              )}
            </For>
            <button type="button" role="radio" aria-checked={choice() < 0} class="send-later-time" classList={{ chosen: choice() < 0 }} onClick={() => setChoice(-1)}>
              <span>Pick a date and time</span>
            </button>
          </div>
          <Show when={choice() < 0}>
            <div class="time-fields">
              <input class="field" type="date" aria-label="Date" value={date()} onInput={(e) => setDate(e.currentTarget.value)} />
              <input class="field" type="time" aria-label="Time" value={time()} onInput={(e) => setTime(e.currentTarget.value)} />
            </div>
          </Show>
          <Show when={past()}>
            <p class="error">That time has already passed.</p>
          </Show>
          <div class="dialog-buttons">
            <button type="button" class="button quiet" onClick={props.onClose}>
              Cancel
            </button>
            <button class="button" type="submit" disabled={busy() || !body().trim() || at() === null || past()}>
              Schedule
            </button>
          </div>
        </form>
      </div>
    </Portal>
  );
}

/** "N scheduled messages" above the composer, opening the chat's scheduled list. Nothing when there are none. */
export function ScheduledBar() {
  const [open, setOpen] = createSignal(false);
  // Messages scheduled from the phone, or sent or cancelled there, show when a chat opens.
  createEffect(on(session.openRoomId, (id) => id && core.refreshScheduled().catch(() => {})));
  // The list closes by itself once the last one is sent or cancelled.
  createEffect(() => chatScheduled().length === 0 && setOpen(false));
  return (
    <Show when={chatScheduled().length > 0}>
      <button class="scheduled-bar" onClick={() => setOpen(true)}>
        <Icon name="clock" size={16} />
        <span>{scheduledCountText(chatScheduled().length)}</span>
      </button>
      <Show when={open()}>
        <ScheduledList onClose={() => setOpen(false)} />
      </Show>
    </Show>
  );
}

function ScheduledList(props: { onClose: () => void }) {
  const [working, setWorking] = createSignal<string | null>(null);
  async function run(id: string, command: Promise<void>) {
    setWorking(id);
    try {
      await command;
    } catch (error) {
      showError(error);
    } finally {
      setWorking(null);
    }
  }
  return (
    <Portal>
      <div class="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && props.onClose()}>
        <div
          class="dialog send-later-dialog"
          role="dialog"
          aria-label="Scheduled messages"
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.stopPropagation();
              props.onClose();
            }
          }}
        >
          <h2>{scheduledCountText(chatScheduled().length)}</h2>
          <Show when={needsThisPc(chatScheduled())}>
            <p class="send-later-warning">Messages marked "Sends from this PC" are in an encrypted chat, so omnia has to be running on this PC at their time.</p>
          </Show>
          <ul class="scheduled-list">
            <For each={chatScheduled()}>{(m) => <ScheduledRow message={m} busy={working() === m.id} onSendNow={() => run(m.id, core.sendScheduledNow(m.id))} onCancel={() => run(m.id, core.cancelScheduled(m.id))} />}</For>
          </ul>
          <div class="dialog-buttons">
            <button type="button" class="button quiet" autofocus onClick={props.onClose}>
              Close
            </button>
          </div>
        </div>
      </div>
    </Portal>
  );
}

function ScheduledRow(props: { message: ScheduledMessage; busy: boolean; onSendNow: () => void; onCancel: () => void }) {
  return (
    <li class="scheduled-row">
      <div class="scheduled-text">
        <span class="scheduled-time">{scheduledTime(props.message.at)}</span>
        <Show when={props.message.delayId === null}>
          <span class="scheduled-pc">Sends from this PC</span>
        </Show>
        <span class="scheduled-body">{props.message.body}</span>
      </div>
      <button class="button quiet" disabled={props.busy} onClick={props.onSendNow}>
        Send now
      </button>
      <button class="button quiet" disabled={props.busy} onClick={props.onCancel}>
        Cancel
      </button>
    </li>
  );
}
