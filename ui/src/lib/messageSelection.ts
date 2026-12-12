// Multi-select in a chat (omnia-android's `OmniaMessageSelection`): "Select" in a message's menu (or Ctrl+click on a
// message) starts a selection; messages then toggle (Shift+click picks the range from the last clicked one), and the
// chat's top bar becomes Copy, Forward and Delete. Copy and Delete leave the selection; Delete is offered when at
// least one selected message can be removed (the ones that can't are skipped), and is confirmed first.

import { createSignal } from "solid-js";
import type { EventEntry, MessageActions, TimelineEntry } from "./core";
import { translatableText } from "./translation";

/** The selected messages' timeline ids (`EventEntry.id`). */
const [selected, setSelected] = createSignal<string[]>([]);

export const selectedMessages = selected;

/** The message last clicked: where a Shift+click's range starts. */
let anchor: string | null = null;

/** The messages in the order they're drawn (oldest first), for a range: the chat's timeline registers it. */
let drawn: () => readonly TimelineEntry[] = () => [];
export function setMessageOrder(order: () => readonly TimelineEntry[]): void {
  drawn = order;
}

/** Whether messages are being selected (as soon as one is picked; unpicking the last one ends it). */
export const isSelectingMessages = () => selected().length > 0;

/**
 * Whether a message can be part of the selection: sent, and not a state change or info line, a call card, or a copy
 * omnia kept of a deleted message.
 */
export function canBeSelected(entry: Pick<EventEntry, "eventId" | "sendState" | "deleted" | "call" | "content">): boolean {
  if (entry.eventId === null || entry.sendState === "sending" || entry.sendState === "failed") return false;
  return !entry.deleted && !entry.call && entry.content.type !== "info" && entry.content.type !== "deleted";
}

export function startSelectingMessages(entry: Pick<EventEntry, "id" | "eventId" | "sendState" | "deleted" | "call" | "content">): void {
  if (canBeSelected(entry)) {
    setSelected([entry.id]);
    anchor = entry.id;
  }
}

/** Picks or unpicks a message; unpicking the last one ends the selection. */
export function toggleMessageSelected(entry: Pick<EventEntry, "id" | "eventId" | "sendState" | "deleted" | "call" | "content">): void {
  if (!canBeSelected(entry)) return;
  anchor = entry.id;
  setSelected((ids) => (ids.includes(entry.id) ? ids.filter((i) => i !== entry.id) : [...ids, entry.id]));
}

/**
 * The ids a Shift+click on `to` adds: the selectable messages from `from` to it (either way round) in timeline
 * order, skipping what can't be selected. With no start, or one that isn't in the timeline, just `to`.
 */
export function rangeIds(timeline: readonly TimelineEntry[], from: string | null, to: string): string[] {
  const events = timeline.filter((e): e is EventEntry => e.kind === "event");
  const end = events.findIndex((e) => e.id === to);
  if (end < 0) return [];
  const start = from === null ? -1 : events.findIndex((e) => e.id === from);
  const [a, b] = start < 0 ? [end, end] : start < end ? [start, end] : [end, start];
  return events.slice(a, b + 1).filter(canBeSelected).map((e) => e.id);
}

/** Shift+click: picks the range from the last clicked message to this one, keeping what's picked already. */
export function extendMessageSelection(to: Pick<EventEntry, "id" | "eventId" | "sendState" | "deleted" | "call" | "content">): void {
  if (!canBeSelected(to)) return;
  const range = rangeIds(drawn(), anchor, to.id);
  const add = range.length > 0 ? range : [to.id];
  anchor = to.id;
  setSelected((ids) => [...ids, ...add.filter((id) => !ids.includes(id))]);
}

export function isMessageSelected(id: string): boolean {
  return selected().includes(id);
}

export function stopSelectingMessages(): void {
  setSelected([]);
  anchor = null;
}

/** The selected messages, oldest first (`timeline` as drawn: an album is selected as a whole, each of its pictures
 * is one of the messages). */
export function selectedEntries(timeline: readonly TimelineEntry[], ids: readonly string[]): EventEntry[] {
  return timeline
    .flatMap((e) => (e.kind === "event" && ids.includes(e.id) ? (e.content.type === "album" ? e.content.items : [e]) : []))
    .sort((a, b) => a.timestamp - b.timestamp);
}

/** The text copying `entries` (oldest first) gives: one line per message with text (or a caption), each starting
 * "Sender: " when the selection has several senders. */
export function copyTextOf(entries: readonly EventEntry[]): string {
  const withText = entries.flatMap((e) => {
    const text = translatableText(e.content);
    return text ? [{ e, text }] : [];
  });
  const severalSenders = new Set(withText.map(({ e }) => e.sender)).size > 1;
  return withText.map(({ e, text }) => (severalSenders ? `${e.senderName}: ${text}` : text)).join("\n");
}

/** What the selection allows, from each message's own actions (the core's `messageActions`). */
export type Availability = { canCopy: boolean; canForward: boolean; canDelete: boolean };

export function availability(entries: readonly EventEntry[], actions: readonly MessageActions[]): Availability {
  if (entries.length === 0 || actions.length !== entries.length) return { canCopy: false, canForward: false, canDelete: false };
  return {
    canCopy: entries.some((e) => translatableText(e.content) !== null),
    canForward: actions.every((a) => a.forward),
    canDelete: actions.some((a) => a.remove),
  };
}

/** The selected messages that can be removed (`actions[i]` is for `entries[i]`); the others are left alone. */
export function removableEntries(entries: readonly EventEntry[], actions: readonly MessageActions[]): EventEntry[] {
  if (actions.length !== entries.length) return [];
  return entries.filter((_, i) => actions[i].remove);
}

/** The title of the Delete confirmation: "Delete 2 of 3 messages?" when only some of the selection can be removed. */
export function deleteTitle(removableCount: number, totalCount: number = removableCount): string {
  if (removableCount < totalCount) return `Delete ${removableCount} of ${totalCount} messages?`;
  return removableCount === 1 ? "Delete this message?" : `Delete ${removableCount} messages?`;
}
