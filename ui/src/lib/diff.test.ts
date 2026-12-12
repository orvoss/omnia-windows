import { describe, expect, it } from "vitest";
import { applyDiff, type ListDiff } from "./diff";

describe("applyDiff", () => {
  it("rebuilds the core's list from its diffs", () => {
    // Same steps as core/src/diff.rs's test: [1,2,3] → push_front 0 → insert(2,9) → set(0,7) → remove(1)
    // → push_back 5 → pop_front → truncate 3.
    const diffs: ListDiff<number>[] = [
      { op: "append", values: [1, 2, 3] },
      { op: "pushFront", value: 0 },
      { op: "insert", index: 2, value: 9 },
      { op: "set", index: 0, value: 7 },
      { op: "remove", index: 1 },
      { op: "pushBack", value: 5 },
      { op: "popFront" },
      { op: "truncate", length: 3 },
    ];
    const list: number[] = [];
    for (const d of diffs) applyDiff(list, d);
    expect(list).toEqual([9, 2, 3]);
  });

  it("resets and clears", () => {
    const list = [1, 2];
    applyDiff(list, { op: "reset", values: [4] });
    expect(list).toEqual([4]);
    applyDiff(list, { op: "clear" });
    expect(list).toEqual([]);
  });

  it("ignores out-of-range indexes instead of growing holes", () => {
    const list = [1];
    applyDiff(list, { op: "set", index: 5, value: 2 });
    applyDiff(list, { op: "remove", index: 5 });
    applyDiff(list, { op: "insert", index: 9, value: 3 });
    expect(list).toEqual([1, 3]);
  });

  describe("large diffs", () => {
    const N = 200_000;
    const big = () => Array.from({ length: N }, (_, i) => i);

    it("resets to 200,000 items without overflowing the call stack", () => {
      const list = [-1, -2];
      applyDiff(list, { op: "reset", values: big() });
      expect(list.length).toBe(N);
      expect(list[0]).toBe(0);
      expect(list[N - 1]).toBe(N - 1);
    });

    it("appends 200,000 items without overflowing the call stack, keeping existing ones", () => {
      const list = [-1, -2];
      applyDiff(list, { op: "append", values: big() });
      expect(list.length).toBe(N + 2);
      expect(list.slice(0, 3)).toEqual([-1, -2, 0]);
      expect(list[N + 1]).toBe(N - 1);
    });

    it("still applies the other ops on a 200,000-item list", () => {
      const list = big();
      applyDiff(list, { op: "pushFront", value: -1 });
      applyDiff(list, { op: "pushBack", value: N });
      applyDiff(list, { op: "insert", index: 1000, value: -9 });
      applyDiff(list, { op: "set", index: 0, value: -7 });
      applyDiff(list, { op: "remove", index: 1 });
      applyDiff(list, { op: "popFront" });
      applyDiff(list, { op: "popBack" });
      expect(list.length).toBe(N);
      expect(list[998]).toBe(-9);
      applyDiff(list, { op: "truncate", length: 10 });
      expect(list.length).toBe(10);
      applyDiff(list, { op: "clear" });
      expect(list).toEqual([]);
    });
  });
});
