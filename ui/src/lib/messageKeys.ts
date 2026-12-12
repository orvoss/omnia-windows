// The keys of the message under the pointer (R reply, E edit, F forward, T thread, Delete remove, C copy) and the
// hover bar's tooltips that name them. Pure: components/Message.tsx tracks the hovered message and runs the action.

import type { EventEntry, MessageActions } from "./core";
import type { MessageMenuAction } from "./messages";

/** What the thread pane has no room for: its messages are in the thread already, and it has no composer modes. */
export const HIDDEN_IN_THREAD: readonly MessageMenuAction[] = ["reply", "thread", "quote", "edit"];

const KEYS: Record<string, MessageMenuAction> = {
  r: "reply",
  e: "edit",
  f: "forward",
  t: "thread",
  c: "copy",
  Delete: "remove",
};

/** The shortcut shown in a tooltip. */
export const ACTION_KEYS: Partial<Record<MessageMenuAction, string>> = {
  reply: "R",
  edit: "E",
  forward: "F",
  thread: "T",
  copy: "C",
  remove: "Delete",
};

/** "Reply (R)": a bar button's tooltip. */
export function keyTitle(label: string, action: MessageMenuAction): string {
  const key = ACTION_KEYS[action];
  return key ? `${label} (${key})` : label;
}

/** The minimal shape of an element a key was pressed on. */
export type KeyTarget = { tagName?: string; isContentEditable?: boolean } | null;

/** Whether the key goes to something being typed in. */
export function isTyping(target: KeyTarget): boolean {
  if (!target) return false;
  const tag = (target.tagName ?? "").toUpperCase();
  return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || target.isContentEditable === true;
}

/** Whether the message can be edited from the bar or the key: the core allows it and it's the user's own, sent. */
export function canEdit(entry: Pick<EventEntry, "own" | "eventId">, actions: Pick<MessageActions, "edit">): boolean {
  return entry.own && entry.eventId !== null && actions.edit;
}

/** Which of a message's actions the bar offers (besides React and More). */
export function barActions(
  entry: Pick<EventEntry, "own" | "eventId">,
  actions: MessageActions | null,
  inThreadPane: boolean,
): { reply: boolean; edit: boolean; forward: boolean; thread: boolean } {
  return {
    reply: !inThreadPane && entry.eventId !== null,
    edit: !inThreadPane && actions !== null && canEdit(entry, actions),
    forward: actions?.forward === true,
    thread: !inThreadPane && actions?.thread === true,
  };
}

export type KeyPress = { key: string; ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean; repeat?: boolean };

/** Whether the key press is one of the message keys (before asking the core what the message allows). */
export function isMessageKey(press: KeyPress, inThreadPane: boolean): boolean {
  if (press.ctrlKey || press.metaKey || press.altKey || press.shiftKey || press.repeat) return false;
  const action = KEYS[press.key.length === 1 ? press.key.toLowerCase() : press.key];
  return !!action && !(inThreadPane && HIDDEN_IN_THREAD.includes(action));
}

/** The action a key press does to the hovered message, or null (another key, a modifier held, not allowed). */
export function messageKeyAction(
  press: KeyPress,
  entry: Pick<EventEntry, "own" | "eventId">,
  actions: MessageActions,
  inThreadPane: boolean,
): MessageMenuAction | null {
  if (press.ctrlKey || press.metaKey || press.altKey || press.shiftKey || press.repeat) return null;
  const action = KEYS[press.key.length === 1 ? press.key.toLowerCase() : press.key];
  if (!action || (inThreadPane && HIDDEN_IN_THREAD.includes(action))) return null;
  switch (action) {
    case "reply":
      return actions.reply && entry.eventId !== null ? action : null;
    case "edit":
      return canEdit(entry, actions) ? action : null;
    case "forward":
      return actions.forward ? action : null;
    case "thread":
      return actions.thread ? action : null;
    case "copy":
      return actions.copy ? action : null;
    case "remove":
      return actions.remove ? action : null;
    default:
      return null;
  }
}
