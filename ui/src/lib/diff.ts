// Applies the core's list diffs (core/src/diff.rs), so lists are never sent whole.

export type ListDiff<T> =
  | { op: "append"; values: T[] }
  | { op: "clear" }
  | { op: "pushFront"; value: T }
  | { op: "pushBack"; value: T }
  | { op: "popFront" }
  | { op: "popBack" }
  | { op: "insert"; index: number; value: T }
  | { op: "set"; index: number; value: T }
  | { op: "remove"; index: number }
  | { op: "truncate"; length: number }
  | { op: "reset"; values: T[] };

// A loop, not `list.push(...values)`: spreading a huge array into an argument list throws
// "RangeError: Maximum call stack size exceeded" (a 200,000-item reset or append).
function pushAll<T>(list: T[], values: readonly T[]): void {
  for (let i = 0; i < values.length; i++) list.push(values[i]);
}

/** Applies `diff` to `list` in place (works on a Solid store array inside `produce`). */
export function applyDiff<T>(list: T[], diff: ListDiff<T>): void {
  switch (diff.op) {
    case "append":
      pushAll(list, diff.values);
      break;
    case "clear":
      list.length = 0;
      break;
    case "pushFront":
      list.unshift(diff.value);
      break;
    case "pushBack":
      list.push(diff.value);
      break;
    case "popFront":
      list.shift();
      break;
    case "popBack":
      list.pop();
      break;
    case "insert":
      list.splice(Math.min(diff.index, list.length), 0, diff.value);
      break;
    case "set":
      if (diff.index < list.length) list[diff.index] = diff.value;
      break;
    case "remove":
      if (diff.index < list.length) list.splice(diff.index, 1);
      break;
    case "truncate":
      if (diff.length < list.length) list.length = diff.length;
      break;
    case "reset":
      list.length = 0;
      pushAll(list, diff.values);
      break;
  }
}
