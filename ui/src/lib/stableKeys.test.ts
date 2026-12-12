import { createComputed, createRoot, createSignal } from "solid-js";
import { describe, expect, it } from "vitest";
import { createStableKeyFn, roomListKeys, timelineRowKeys } from "./stableKeys";

describe("createStableKeyFn", () => {
  it("returns each position's key, falling back to the index", () => {
    createRoot((dispose) => {
      const keyOf = createStableKeyFn(() => ["a", "b", "c"]);
      expect([0, 1, 2].map((i) => keyOf()(i))).toEqual(["a", "b", "c"]);
      expect(keyOf()(5)).toBe(5);
      dispose();
    });
  });

  it("keeps the same function when the list is rebuilt with the same keys", () => {
    createRoot((dispose) => {
      const [rows, setRows] = createSignal([{ id: "a", n: 0 }, { id: "b", n: 0 }]);
      const keyOf = createStableKeyFn(() => timelineRowKeys(rows()));
      const first = keyOf();
      // A reaction or typing notice: new objects and a new array, same ids.
      setRows([{ id: "a", n: 1 }, { id: "b", n: 1 }]);
      expect(keyOf()).toBe(first);
      expect(keyOf()(1)).toBe("b");
      dispose();
    });
  });

  it("changes the function when keys are added, removed or moved, even at the same count", () => {
    createRoot((dispose) => {
      const [keys, setKeys] = createSignal<string[]>(["a", "b"]);
      const keyOf = createStableKeyFn(keys);
      const first = keyOf();
      setKeys(["a", "b", "c"]);
      const second = keyOf();
      expect(second).not.toBe(first);
      expect(second(2)).toBe("c");
      // Same count, a key moved (the virtualizer must measure again).
      setKeys(["a", "c", "b"]);
      const third = keyOf();
      expect(third).not.toBe(second);
      expect([0, 1, 2].map((i) => third(i))).toEqual(["a", "c", "b"]);
      dispose();
    });
  });

  it("doesn't re-notify a computation that reads it when only the objects changed", () => {
    createRoot((dispose) => {
      const [rows, setRows] = createSignal([{ id: "a" }, { id: "b" }]);
      const keyOf = createStableKeyFn(() => timelineRowKeys(rows()));
      let reads = 0;
      // Mirrors how solid-virtual reads options.getItemKey inside createComputed on every option change.
      createComputed(() => {
        keyOf();
        reads++;
      });
      expect(reads).toBe(1);
      setRows([{ id: "a" }, { id: "b" }]);
      expect(reads).toBe(1);
      setRows([{ id: "a" }, { id: "c" }]);
      expect(reads).toBe(2);
      dispose();
    });
  });
});

describe("roomListKeys", () => {
  it("uses chat ids for rows and the header's key for headers", () => {
    const rows = [{ id: "!a:x" }, { id: "!b:x" }];
    const items = [
      { kind: "row", index: 0 },
      { kind: "header", key: "lowPriority" },
      { kind: "row", index: 1 },
    ] as const;
    expect(roomListKeys(items, rows)).toEqual(["!a:x", "lowPriority", "!b:x"]);
  });

  it("falls back to the list index for a row that is missing", () => {
    expect(roomListKeys([{ kind: "row", index: 4 }], [])).toEqual([0]);
  });

  it("matches the previous key function's output", () => {
    const rows = [{ id: "!a:x" }, { id: "!b:x" }, { id: "!c:x" }];
    const items = [
      { kind: "header", key: "letter:A" },
      { kind: "row", index: 0 },
      { kind: "row", index: 1 },
      { kind: "header", key: "letter:C" },
      { kind: "row", index: 2 },
    ] as const;
    const old = (i: number) => {
      const item = items[i];
      return item?.kind === "row" ? (rows[item.index]?.id ?? i) : (item?.key ?? i);
    };
    expect(roomListKeys(items, rows)).toEqual(items.map((_, i) => old(i)));
  });
});
