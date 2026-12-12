import { createMemo, type Accessor } from "solid-js";

type Key = string | number;

function sameKeys(a: readonly Key[], b: readonly Key[]): boolean {
  if (a === b) return true;
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}

/**
 * A virtualizer `getItemKey` that keeps the same function identity while the keys stay the same.
 *
 * `@tanstack/virtual-core` rebuilds every row's offset whenever `getItemKey` (or the count) changes identity. A new
 * message, reaction or typing notice replaces the list's array without changing a single key, and the old code handed
 * the virtualizer a new closure each time. Here the function is replaced only when the key sequence really differs
 * (a row inserted, removed or moved, a header shifting while the count stays the same), which the virtualizer needs to
 * know about; measured sizes are kept by key either way.
 */
export function createStableKeyFn(keys: Accessor<readonly Key[]>): Accessor<(index: number) => Key> {
  const stable = createMemo(keys, undefined, { equals: sameKeys });
  return createMemo(() => {
    const list = stable();
    return (index: number) => list[index] ?? index;
  });
}

/** The chat list's row keys: a chat's id, a header's own key (the list's index when one is missing). */
export function roomListKeys(
  items: readonly ({ kind: "row"; index: number } | { kind: "header"; key: string })[],
  rows: readonly { id: string }[],
): Key[] {
  return items.map((item, i) => (item.kind === "row" ? (rows[item.index]?.id ?? i) : item.key));
}

/** The timeline's row keys: each entry's id. */
export function timelineRowKeys(rows: readonly { id: string }[]): Key[] {
  return rows.map((row) => row.id);
}
