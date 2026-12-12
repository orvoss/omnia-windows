import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const changeSettings = vi.fn(async (_change: unknown) => {});
vi.mock("./core", () => ({ core: { changeSettings: (c: unknown) => changeSettings(c) }, errorText: String }));

import { applyPlayback, playback, setPlayback } from "./playback";
import { handleCoreEvent } from "./session";

describe("playback", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    changeSettings.mockClear();
  });
  afterEach(() => vi.useRealTimers());

  it("is full and unmuted until something is synced, then follows the account data", () => {
    expect(playback()).toEqual({ volume: 1, muted: false });
    handleCoreEvent({ type: "accountData", name: "playback", value: { volume: 0.4, muted: true } });
    expect(playback()).toEqual({ volume: 0.4, muted: true });
  });

  it("changes at once while dragging, and saves once the slider settles", async () => {
    setPlayback({ volume: 0.2, muted: false });
    setPlayback({ volume: 0.3 });
    setPlayback({ volume: 1.5 });
    expect(playback()).toEqual({ volume: 1, muted: false });
    expect(changeSettings).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1000);
    expect(changeSettings).toHaveBeenCalledTimes(1);
    expect(changeSettings).toHaveBeenCalledWith({ type: "setPlayback", volume: 1, muted: false });
  });

  it("lets go of a change that failed to save, so synced levels aren't blocked for good", async () => {
    changeSettings.mockRejectedValueOnce(new Error("offline"));
    handleCoreEvent({ type: "accountData", name: "playback", value: { volume: 0.4, muted: false } });
    setPlayback({ volume: 0.9 });
    expect(playback().volume).toBe(0.9);
    await vi.advanceTimersByTimeAsync(1000);
    expect(changeSettings).toHaveBeenCalledTimes(1);
    // Back to the synced level, and a later synced change shows.
    expect(playback()).toEqual({ volume: 0.4, muted: false });
    handleCoreEvent({ type: "accountData", name: "playback", value: { volume: 0.7, muted: true } });
    expect(playback()).toEqual({ volume: 0.7, muted: true });
  });

  it("keeps a newer change when an older save fails", async () => {
    let fail!: (e: Error) => void;
    changeSettings.mockImplementationOnce(() => new Promise<void>((_, reject) => (fail = reject)));
    setPlayback({ volume: 0.2, muted: false });
    await vi.advanceTimersByTimeAsync(1000);
    setPlayback({ volume: 0.3 });
    fail(new Error("offline"));
    await vi.advanceTimersByTimeAsync(0);
    expect(playback().volume).toBe(0.3);
    await vi.advanceTimersByTimeAsync(1000);
    expect(changeSettings).toHaveBeenLastCalledWith({ type: "setPlayback", volume: 0.3, muted: false });
  });

  it("puts the level on a media element", () => {
    const media = { volume: 1, muted: false } as HTMLMediaElement;
    applyPlayback(media, { volume: 0.25, muted: true });
    expect(media.volume).toBe(0.25);
    expect(media.muted).toBe(true);
  });
});
