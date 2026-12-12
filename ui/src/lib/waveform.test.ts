import { expect, it } from "vitest";
import { downsample, levelOf, pickRecordingType, recordingTime } from "./waveform";

it("downsamples to peaks scaled to the loudest", () => {
  const samples = [0, 0.5, -1, 0.25, 0, 0, 0.1, -0.1];
  expect(downsample(samples, 4)).toEqual([0.5, 1, 0, 0.1]);
});

it("handles short, silent and empty input", () => {
  expect(downsample([0.5, 0.25], 100)).toEqual([1, 0.5]);
  expect(downsample([0, 0, 0], 3)).toEqual([0, 0, 0]);
  expect(downsample([], 10)).toEqual([]);
});

it("reads loudness from time-domain bytes", () => {
  expect(levelOf(new Uint8Array(64).fill(128))).toBe(0);
  expect(levelOf(new Uint8Array(64).fill(255))).toBe(1);
  expect(levelOf([])).toBe(0);
});

it("prefers ogg opus when the WebView records it", () => {
  expect(pickRecordingType(() => true)).toBe("audio/ogg;codecs=opus");
  expect(pickRecordingType((t) => t.startsWith("audio/webm"))).toBe("audio/webm;codecs=opus");
  expect(pickRecordingType(() => false)).toBeNull();
});

it("shows the time as minutes and seconds", () => {
  expect(recordingTime(7400)).toBe("0:07");
  expect(recordingTime(65_000)).toBe("1:05");
  expect(recordingTime(3_723_000)).toBe("1:02:03");
});
