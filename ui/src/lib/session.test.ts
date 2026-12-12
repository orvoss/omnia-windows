import { beforeEach, describe, expect, it, vi } from "vitest";
import type { CoreEvent, TimelineEntry } from "./core";

const openRoomMock = vi.fn<(roomId: string) => Promise<number>>();
const openRoomAtMock = vi.fn<(roomId: string, eventId: string) => Promise<number>>();
const closeRoomMock = vi.fn<(generation: number) => Promise<void>>(async () => {});

vi.mock("./core", () => ({
  core: {
    openRoom: (roomId: string) => openRoomMock(roomId),
    openRoomAt: (roomId: string, eventId: string) => openRoomAtMock(roomId, eventId),
    closeRoom: (generation: number) => closeRoomMock(generation),
    setChatListView: vi.fn(async () => {}),
  },
  errorText: (e: unknown) => (e instanceof Error ? e.message : String(e)),
}));

import { closeRoom, handleCoreEvent, openRoom, retryOpenRoom, session } from "./session";

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

const divider = (id: string): TimelineEntry => ({ kind: "dayDivider", id, timestamp: 1 });

const resetEvent = (roomId: string, generation: number, id: string): CoreEvent => ({
  type: "timeline",
  roomId,
  generation,
  diffs: [{ op: "reset", values: [divider(id)] }],
});

describe("session openRoom races and recovery", () => {
  beforeEach(() => {
    openRoomMock.mockReset();
    openRoomAtMock.mockReset();
    closeRoomMock.mockReset();
    closeRoomMock.mockResolvedValue(undefined);
    closeRoom();
  });

  it("adopts the newer Reset and closes the stale generation during an A -> B -> A race", async () => {
    const firstA = deferred<number>();
    const openB = deferred<number>();
    const secondA = deferred<number>();
    openRoomMock
      .mockReturnValueOnce(firstA.promise)
      .mockReturnValueOnce(openB.promise)
      .mockReturnValueOnce(secondA.promise);

    const p1 = openRoom("!a:x");
    const p2 = openRoom("!b:x");
    const p3 = openRoom("!a:x");

    // Stale first A emits its Reset while openRoomId is "!a:x" again.
    handleCoreEvent(resetEvent("!a:x", 10, "old-a"));
    expect(session.generation()).toBe(10);
    expect(session.timeline.map((e) => e.id)).toEqual(["old-a"]);

    // Newer A's Reset MUST still be adopted (not dropped because generation() !== null).
    handleCoreEvent(resetEvent("!a:x", 12, "new-a"));
    expect(session.generation()).toBe(12);
    expect(session.timeline.map((e) => e.id)).toEqual(["new-a"]);

    // Stale firstA resolves late: it must be closed, not overwrite generation 12.
    firstA.resolve(10);
    openB.resolve(11);
    secondA.resolve(12);
    await Promise.all([p1, p2, p3]);

    expect(session.generation()).toBe(12);
    expect(session.openRoomId()).toBe("!a:x");
    expect(session.opening()).toBe(false);
    expect(closeRoomMock).toHaveBeenCalledWith(10);
    expect(closeRoomMock).toHaveBeenCalledWith(11);
    expect(closeRoomMock).not.toHaveBeenCalledWith(12);
  });

  it("surfaces open errors and allows clicking the same room again to retry", async () => {
    openRoomMock.mockRejectedValueOnce(new Error("Couldn't open chat"));
    await expect(openRoom("!fail:x")).rejects.toThrow("Couldn't open chat");
    expect(session.openRoomId()).toBe("!fail:x");
    expect(session.opening()).toBe(false);
    expect(session.openError()).toBe("Couldn't open chat");

    // Clicking the same failed room again must retry instead of returning early.
    openRoomMock.mockResolvedValueOnce(20);
    const retry = openRoom("!fail:x");
    handleCoreEvent(resetEvent("!fail:x", 20, "loaded"));
    await retry;
    expect(session.openError()).toBeNull();
    expect(session.generation()).toBe(20);
    expect(session.timeline.map((e) => e.id)).toEqual(["loaded"]);
  });

  it("ignores errors from an older superseded open request", async () => {
    const slowA = deferred<number>();
    const fastB = deferred<number>();
    openRoomMock.mockReturnValueOnce(slowA.promise).mockReturnValueOnce(fastB.promise);

    const pA = openRoom("!slow:x").catch(() => {});
    const pB = openRoom("!fast:x");
    fastB.resolve(30);
    handleCoreEvent(resetEvent("!fast:x", 30, "ok"));
    await pB;

    slowA.reject(new Error("Timed out"));
    await pA;

    expect(session.openRoomId()).toBe("!fast:x");
    expect(session.generation()).toBe(30);
    expect(session.openError()).toBeNull();
  });

  it("retries the active room via retryOpenRoom", async () => {
    openRoomMock.mockRejectedValueOnce(new Error("Offline")).mockResolvedValueOnce(40);
    await expect(openRoom("!retry:x")).rejects.toThrow("Offline");
    expect(session.openError()).toBe("Offline");

    const p = retryOpenRoom();
    handleCoreEvent(resetEvent("!retry:x", 40, "fresh"));
    await p;
    expect(session.openError()).toBeNull();
    expect(session.generation()).toBe(40);
  });
});
