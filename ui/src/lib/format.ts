// Times and initials as the chat list and timeline show them.

const DAY = 24 * 60 * 60 * 1000;

function startOfDay(ms: number): number {
  const d = new Date(ms);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

/** The chat list's time: the clock today, the weekday this week, else the date. */
export function listTime(ms: number, now = Date.now()): string {
  const days = Math.round((startOfDay(now) - startOfDay(ms)) / DAY);
  if (days <= 0) return clock(ms);
  if (days === 1) return "Yesterday";
  if (days < 7) return new Date(ms).toLocaleDateString(undefined, { weekday: "short" });
  const sameYear = new Date(ms).getFullYear() === new Date(now).getFullYear();
  return new Date(ms).toLocaleDateString(undefined, sameYear ? { day: "numeric", month: "short" } : { dateStyle: "short" });
}

/** A day divider's text: Today, Yesterday, else the full date. */
export function dayLabel(ms: number, now = Date.now()): string {
  const days = Math.round((startOfDay(now) - startOfDay(ms)) / DAY);
  if (days === 0) return "Today";
  if (days === 1) return "Yesterday";
  const sameYear = new Date(ms).getFullYear() === new Date(now).getFullYear();
  return new Date(ms).toLocaleDateString(undefined, {
    weekday: "long",
    day: "numeric",
    month: "long",
    ...(sameYear ? {} : { year: "numeric" }),
  });
}

export function clock(ms: number): string {
  return new Date(ms).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

/** A timeline divider's text, like Google Messages: "Yesterday · 9:15 pm" for a new day, just the time for a gap. */
export function dividerLabel(d: { timestamp: number; timeGap?: boolean }, now = Date.now()): string {
  return d.timeGap ? clock(d.timestamp) : `${dayLabel(d.timestamp, now)} · ${clock(d.timestamp)}`;
}

/** Up to two letters for an avatar without a photo. */
export function initials(name: string): string {
  const words = name
    .replace(/[^\p{L}\p{N}\s]/gu, " ")
    .trim()
    .split(/\s+/)
    .filter(Boolean);
  if (words.length === 0) return "#";
  const letters = words.length === 1 ? [...words[0]].slice(0, 1) : [[...words[0]][0], [...words[words.length - 1]][0]];
  return letters.join("").toUpperCase();
}

/** A steady colour for an avatar, from the room or user id. */
export function avatarHue(id: string): number {
  let h = 0;
  for (const c of id) h = (h * 31 + c.codePointAt(0)!) >>> 0;
  return h % 360;
}

/** The unread badge's text: mentions win, a chat marked unread shows a dot (empty). */
export function badgeText(unread: number, mentions: number): string {
  if (mentions > 0) return mentions > 99 ? "99+" : String(mentions);
  if (unread > 0) return unread > 99 ? "99+" : String(unread);
  return "";
}

/** A reminder's time on a chat row: the clock today, "Tomorrow, 9:00 am", else the date and the clock. */
export function reminderTime(ms: number, now = Date.now()): string {
  const days = Math.round((startOfDay(ms) - startOfDay(now)) / DAY);
  if (days === 0) return clock(ms);
  if (days === 1) return `Tomorrow, ${clock(ms)}`;
  const sameYear = new Date(ms).getFullYear() === new Date(now).getFullYear();
  const date = new Date(ms).toLocaleDateString(undefined, sameYear ? { day: "numeric", month: "short" } : { dateStyle: "short" });
  return `${date}, ${clock(ms)}`;
}

/** The window's title: "omnia", with the unread total (hidden chats left out) when there is one. */
export function windowTitle(unreadTotal: number): string {
  return unreadTotal > 0 ? `omnia (${unreadTotal > 999 ? "999+" : unreadTotal})` : "omnia";
}

/** A letter avatar's colours: the hue of the id, a mid tint with a white letter in light mode; in dark mode the bright
 * tint with a dark letter, like Google Messages' (a dark tint with a bright letter looks muddy on black). */
export function letterColours(id: string, light: boolean): { background: string; color: string } {
  const hue = avatarHue(id);
  return light
    ? { background: `hsl(${hue} 45% 42%)`, color: "#fff" }
    : { background: `hsl(${hue} 70% 76%)`, color: `hsl(${hue} 45% 16%)` };
}
