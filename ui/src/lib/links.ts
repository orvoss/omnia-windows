// Links in messages that stay inside omnia: matrix.to and matrix: permalinks open the chat at the message, mentions
// open the person's profile in the chat's side pane. Everything else opens in the browser (MessageContent's openLink).

import { core, type MemberInfo } from "./core";
import { showPane } from "./panes";
import { showError, showToast } from "./overlays";
import { openRoom, openRoomAt, session } from "./session";
import { jumpToMessage } from "./jump";

/** Whether omnia opens `href` itself. */
export function isMatrixLink(href: string): boolean {
  return href.startsWith("https://matrix.to/#/") || href.startsWith("matrix:");
}

/** Opens a matrix.to / matrix: link inside omnia. */
export async function openMatrixLink(href: string): Promise<void> {
  try {
    const target = await core.resolveLink(href);
    if (target.kind === "user") return showProfile(target.userId);
    if (target.kind === "other") return showError("omnia can't open that link");
    if (!target.joined) return showToast("You're not in that chat");
    if (target.roomId === session.openRoomId()) {
      if (target.eventId) jumpToMessage(target.eventId);
      return;
    }
    if (target.eventId) await openRoomAt(target.roomId, target.eventId);
    else await openRoom(target.roomId);
  } catch (e) {
    showError(e);
  }
}

async function showProfile(userId: string) {
  const room = session.openRoomId();
  const members = room ? await core.chatMembers(room).catch(() => [] as MemberInfo[]) : [];
  const member = members.find((m) => m.userId === userId) ?? {
    userId,
    name: userId.replace(/^@/, "").split(":")[0],
    avatar: null,
    role: "member" as const,
    powerLevel: 0,
    bridgeBot: false,
    invited: false,
  };
  showPane({ kind: "profile", member });
}
