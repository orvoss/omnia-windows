import { beforeEach, describe, expect, it, vi } from "vitest";
import { AUDIO_SPEEDS, HOLD_SPEED, SPEEDS, bufferedEnd, formatSpeed, fractionOf, loadAudioSpeed, loadVideoSpeed, nextAudioSpeed, nextFeedback, nextSpeed, playerTime, saveAudioSpeed, saveVideoSpeed, skipTarget, thirdOf } from "./video";

const ranges = (...spans: [number, number][]) => ({ length: spans.length, start: (i: number) => spans[i][0], end: (i: number) => spans[i][1] });

describe("the video player's logic", () => {
  it("the speed button steps 1, 1.25, 1.5, 2, 0.5 and round again", () => {
    expect([1, 1.25, 1.5, 2, 0.5].map(nextSpeed)).toEqual([1.25, 1.5, 2, 0.5, 1]);
    expect(nextSpeed(3)).toBe(1);
    expect([1, 1.25, 0.5, 2].map(formatSpeed)).toEqual(["1×", "1.25×", "0.5×", "2×"]);
  });

  it("skips stay inside the video", () => {
    expect(skipTarget(30, 10, 100)).toBe(40);
    expect(skipTarget(5, -10, 100)).toBe(0);
    expect(skipTarget(95, 10, 100)).toBe(100);
    expect(skipTarget(5, 10, NaN)).toBe(15);
  });

  it("a double-click on the outer thirds skips, the middle doesn't", () => {
    expect(thirdOf(10, 300)).toBe("back");
    expect(thirdOf(150, 300)).toBe("middle");
    expect(thirdOf(250, 300)).toBe("forward");
    expect(thirdOf(100, 300)).toBe("middle");
    expect(thirdOf(5, 0)).toBe("middle");
  });

  it("the seek bar turns a position into a fraction", () => {
    expect(fractionOf(150, 100, 200)).toBe(0.25);
    expect(fractionOf(50, 100, 200)).toBe(0);
    expect(fractionOf(999, 100, 200)).toBe(1);
    expect(fractionOf(5, 0, 0)).toBe(0);
  });

  it("the loaded part is the stretch around the position", () => {
    expect(bufferedEnd(ranges([0, 20], [50, 80]), 10)).toBe(20);
    expect(bufferedEnd(ranges([0, 20], [50, 80]), 60)).toBe(80);
    expect(bufferedEnd(ranges([0, 20], [50, 80]), 30)).toBe(30);
    expect(bufferedEnd(ranges(), 5)).toBe(5);
  });

  it("times read like a player's", () => {
    expect(playerTime(0)).toBe("0:00");
    expect(playerTime(125.9)).toBe("2:05");
    expect(playerTime(3725)).toBe("1:02:05");
    expect(playerTime(NaN)).toBe("0:00");
  });

  it("clicks in a row on one side add up, the other side starts again", () => {
    const first = nextFeedback(null, true);
    expect(first).toMatchObject({ forward: true, seconds: 10 });
    const second = nextFeedback(first, true);
    expect(second.seconds).toBe(20);
    expect(second.id).not.toBe(first.id);
    expect(nextFeedback(second, false)).toMatchObject({ forward: false, seconds: 10 });
  });
});

describe("the remembered video speed", () => {
  beforeEach(() => localStorage.clear());

  it("is 1× until one is saved, then comes back as saved", () => {
    expect(loadVideoSpeed()).toBe(1);
    for (const speed of SPEEDS) {
      saveVideoSpeed(speed);
      expect(loadVideoSpeed()).toBe(speed);
    }
    saveVideoSpeed(1.5);
    expect(localStorage.getItem("omnia.videoSpeed")).toBe("1.5");
  });

  it("falls back to 1× for a stored value that isn't one of the speeds", () => {
    for (const bad of ["3", "0", "-1", "fast", "", "NaN", "Infinity", "1.26"]) {
      localStorage.setItem("omnia.videoSpeed", bad);
      expect(loadVideoSpeed(), bad).toBe(1);
    }
  });

  it("copes with storage that throws", () => {
    const get = vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("blocked");
    });
    const set = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("full");
    });
    expect(loadVideoSpeed()).toBe(1);
    expect(() => saveVideoSpeed(2)).not.toThrow();
    get.mockRestore();
    set.mockRestore();
  });

  it("leaves the hold-for-2× speed alone: it isn't one to step through or save", () => {
    expect(HOLD_SPEED).toBe(2);
    saveVideoSpeed(0.5);
    // Holding plays at 2× without touching what's remembered.
    expect(loadVideoSpeed()).toBe(0.5);
    expect(nextSpeed(loadVideoSpeed())).toBe(1);
  });
});

describe("the voice message speed", () => {
  beforeEach(() => localStorage.clear());

  it("steps 1×, 1.5×, 2× and round again, and any other speed starts over", () => {
    expect(AUDIO_SPEEDS).toEqual([1, 1.5, 2]);
    expect([1, 1.5, 2].map(nextAudioSpeed)).toEqual([1.5, 2, 1]);
    expect(nextAudioSpeed(3)).toBe(1);
    expect(nextAudioSpeed(0.5)).toBe(1);
    expect(nextAudioSpeed(NaN)).toBe(1);
  });

  it("is 1× until one is saved, then comes back as saved", () => {
    expect(loadAudioSpeed()).toBe(1);
    for (const speed of AUDIO_SPEEDS) {
      saveAudioSpeed(speed);
      expect(loadAudioSpeed()).toBe(speed);
    }
    saveAudioSpeed(1.5);
    expect(localStorage.getItem("omnia.audioSpeed")).toBe("1.5");
  });

  it("is kept apart from the video speed", () => {
    saveVideoSpeed(0.5);
    expect(loadAudioSpeed()).toBe(1);
    saveAudioSpeed(2);
    expect(loadVideoSpeed()).toBe(0.5);
  });

  it("falls back to 1× for a stored value that isn't one of the speeds", () => {
    for (const bad of ["3", "0", "-1", "fast", "", "NaN", "Infinity", "1.25", "0.5"]) {
      localStorage.setItem("omnia.audioSpeed", bad);
      expect(loadAudioSpeed(), bad).toBe(1);
    }
  });

  it("copes with storage that throws", () => {
    const get = vi.spyOn(Storage.prototype, "getItem").mockImplementation(() => {
      throw new Error("blocked");
    });
    const set = vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
      throw new Error("full");
    });
    expect(loadAudioSpeed()).toBe(1);
    expect(() => saveAudioSpeed(2)).not.toThrow();
    get.mockRestore();
    set.mockRestore();
  });
});
