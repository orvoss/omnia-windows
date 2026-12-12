// What an empty chat list says: a title and one line on how chats get there (the phone's `OmniaEmptyLists`, with its
// long presses turned into the desktop's right-clicks).

import type { View } from "./core";

export type EmptyListText = { title: string; hint: string };

const FOLDER: EmptyListText = { title: "This folder is empty", hint: "Right-click a chat and choose Add to folder." };

const VIEWS: Partial<Record<View, EmptyListText>> = {
  archive: { title: "No archived chats", hint: "Right-click a chat and choose Archive to tidy it away here." },
  reminders: { title: "No reminders", hint: "Right-click a chat and choose Remind me or Snooze to come back to it later." },
  sendLater: { title: "Nothing scheduled", hint: "In a chat, click Send later by the message box to send a message at a set time." },
  requests: { title: "No requests", hint: "Invitations to new chats show up here." },
  lowPriority: { title: "No low priority chats", hint: "Right-click a chat and choose Low priority to move it out of the way." },
  hidden: { title: "No hidden chats", hint: "Right-click a chat and choose Hide. Hidden chats only show here." },
  people: { title: "No people yet", hint: "One-to-one chats show here, one entry per person across all your networks." },
  codes: { title: "No codes", hint: "Chats whose latest message is a verification code show here, with a button to copy it." },
};

/** The text for an empty list, or null for the inbox (and a filtered list), which just says nothing is there. */
export function emptyListText(view: View, inFolder: boolean): EmptyListText | null {
  return inFolder ? FOLDER : (VIEWS[view] ?? null);
}
