// Pure helpers for the chat list: what the virtual list draws, the quick reminder times, and Alt+Up/Down.

import type { ChatRow } from "./core";

const HOUR = 60 * 60 * 1000;

/** One thing the virtual list draws: a chat or folder row (by index into `session.rooms`), or a section header. */
export type ListItem = { kind: "row"; index: number } | { kind: "header"; key: string; label: string };

/**
 * Where the "Low priority" header goes: before the first low-priority row, which the core sorts last. Not at the
 * very top: then the whole list is low priority (its own view) and the header would only repeat the title.
 */
export function lowPriorityHeaderAt(rows: readonly Pick<ChatRow, "lowPriority">[]): number | null {
  const first = rows.findIndex((r) => r.lowPriority);
  return first > 0 ? first : null;
}

/** The rows with their section headers in between. */
export function listItems(rows: readonly Pick<ChatRow, "lowPriority">[]): ListItem[] {
  const header = lowPriorityHeaderAt(rows);
  const items: ListItem[] = [];
  rows.forEach((_, index) => {
    if (index === header) items.push({ kind: "header", key: "lowPriority", label: "Low priority" });
    items.push({ kind: "row", index });
  });
  return items;
}

export type QuickReminder = { label: string; at: number };

/**
 * The reminder times the menu offers: in 1 hour, tonight at 6 pm (only while that is more than an hour away, else
 * it would be the first one again or in the past) and tomorrow at 9 am, in local time.
 */
export function quickReminderTimes(now: number): QuickReminder[] {
  const inAnHour = now + HOUR;
  const tonight = new Date(now);
  tonight.setHours(18, 0, 0, 0);
  const tomorrow = new Date(now);
  tomorrow.setDate(tomorrow.getDate() + 1);
  tomorrow.setHours(9, 0, 0, 0);
  const times: QuickReminder[] = [{ label: "In 1 hour", at: inAnHour }];
  if (tonight.getTime() > inAnHour) times.push({ label: "Tonight, 6 pm", at: tonight.getTime() });
  times.push({ label: "Tomorrow, 9 am", at: tomorrow.getTime() });
  return times;
}

/**
 * The chat Alt+Up (`step` -1) or Alt+Down (1) goes to: the one next to the open chat among `chats` (folder rows
 * are skipped by the caller). With none open, Down goes to the first and Up to the last. Stops at the ends.
 */
export function neighbourChat<T extends Pick<ChatRow, "roomId">>(chats: readonly T[], openRoomId: string | null, step: -1 | 1): T | null {
  if (chats.length === 0) return null;
  const at = chats.findIndex((c) => c.roomId === openRoomId);
  if (at < 0) return step === 1 ? chats[0] : chats[chats.length - 1];
  return chats[Math.min(chats.length - 1, Math.max(0, at + step))];
}

const pad = (n: number) => String(n).padStart(2, "0");

/** A time as the `<input type="date">` and `<input type="time">` values for it, in local time. */
export function toDateTimeInputs(ms: number): { date: string; time: string } {
  const d = new Date(ms);
  return { date: `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`, time: `${pad(d.getHours())}:${pad(d.getMinutes())}` };
}

/** The time a date and a time input's values mean in local time, or null if either is incomplete. */
export function fromDateTimeInputs(date: string, time: string): number | null {
  const d = date.match(/^(\d{4})-(\d{2})-(\d{2})$/);
  const t = time.match(/^(\d{2}):(\d{2})/);
  if (!d || !t) return null;
  return new Date(+d[1], +d[2] - 1, +d[3], +t[1], +t[2], 0, 0).getTime();
}

/** Folds case and accents, so "zoe" finds "Zoë". */
export function searchKey(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
}

/** The chats whose name has every word of `query`, in their order. */
export function matchingChats<T extends Pick<ChatRow, "name">>(chats: readonly T[], query: string): T[] {
  const words = searchKey(query).split(/\s+/).filter(Boolean);
  if (words.length === 0) return [...chats];
  return chats.filter((c) => {
    const name = searchKey(c.name);
    return words.every((w) => name.includes(w));
  });
}
