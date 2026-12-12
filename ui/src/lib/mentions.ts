// The composer's `@` list: finding the `@word` being typed, searching the chat's members, and putting the pick in.

export type Member = { userId: string; name: string; avatar: string | null };

/** Someone picked in the list; the text has `@<name>` where they were picked (sent as the core's `Mention`). */
export type Mention = { userId: string; name: string };

/** What the `@` list offers besides people. */
export const ROOM_MENTION = "room";

/** The longest name typed after an `@` before the list gives up. */
const MAX_QUERY = 32;

/** The `@query` the cursor is in, if any: an `@` at the start or after a space or punctuation, followed by up to
 * a few words with no line break, and not starting with a space. */
export function activeMention(text: string, cursor: number): { start: number; query: string } | null {
  const before = text.slice(0, cursor);
  const start = before.lastIndexOf("@");
  if (start < 0) return null;
  const previous = before[start - 1];
  if (previous !== undefined && /[\p{L}\p{N}]/u.test(previous)) return null;
  const query = before.slice(start + 1);
  if (query.length > MAX_QUERY || /[\n]/.test(query) || /^\s/.test(query)) return null;
  return { start, query };
}

const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** How well `query` matches a member, higher is better, 0 for none: name starts with it, a word of the name does,
 * the name contains it, the user id does, else the letters appear in order (a fuzzy match on the name). */
export function memberScore(member: Member, query: string): number {
  const q = fold(query.trim());
  if (!q) return 1;
  const name = fold(member.name);
  const id = fold(member.userId.replace(/^@/, ""));
  if (name.startsWith(q)) return 100 - Math.min(name.length, 50) / 100;
  if (name.split(/[\s\-_.]+/).some((w) => w.startsWith(q))) return 80;
  if (name.includes(q)) return 60;
  if (id.startsWith(q)) return 50;
  if (id.includes(q)) return 40;
  let at = 0;
  for (const c of q) {
    at = name.indexOf(c, at) + 1;
    if (at === 0) return 0;
  }
  return 10;
}

/** The members matching `query`, best first (members keep their order among equals), at most `limit`. */
export function searchMembers(members: readonly Member[], query: string, limit = 8): Member[] {
  return members
    .map((m, i) => ({ m, i, score: memberScore(m, query) }))
    .filter((x) => x.score > 0)
    .sort((a, b) => b.score - a.score || a.i - b.i)
    .slice(0, limit)
    .map((x) => x.m);
}

/** The text with the `@query` that starts at `start` and ends at `cursor` replaced by `@name ` and where the
 * cursor goes. */
export function insertMention(text: string, start: number, cursor: number, name: string): { text: string; cursor: number } {
  const inserted = `@${name} `;
  return { text: text.slice(0, start) + inserted + text.slice(cursor), cursor: start + inserted.length };
}
