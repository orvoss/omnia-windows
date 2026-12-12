// What a click on a link in a message does.

import { openUrl } from "@tauri-apps/plugin-opener";
import { isMatrixLink, openMatrixLink } from "./links";
import { isOpenableLink } from "./messages";
import { attempt } from "./overlays";
import { isTelegramChatLink, openTelegramChatLink } from "./telegramLinks";

/** Opens web links in the browser, matrix.to / matrix: links (mentions, permalinks) and bridged Telegram links inside
 * omnia; anything else (javascript:, file:) does nothing. */
export function openLink(e: MouseEvent) {
  const a = (e.target as HTMLElement).closest("a");
  if (!a) return;
  e.preventDefault();
  const href = a.getAttribute("href") ?? "";
  if (isMatrixLink(href)) openMatrixLink(href);
  else if (isTelegramChatLink(href)) openTelegramChatLink(href);
  else if (isOpenableLink(href)) attempt(openUrl(href));
}
