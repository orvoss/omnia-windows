// Voice messages: the waveform sent with them, live level bars, and the recording format.

/** Peak of each of `buckets` equal slices of `samples`, scaled so the loudest is 1 (all zeros stay zeros), each
 * rounded to three places. A voice message's waveform is about 100 values between 0 and 1. */
export function downsample(samples: ArrayLike<number>, buckets = 100): number[] {
  if (samples.length === 0 || buckets <= 0) return [];
  const n = Math.min(buckets, samples.length);
  const peaks: number[] = [];
  for (let b = 0; b < n; b++) {
    const from = Math.floor((b * samples.length) / n);
    const to = Math.max(from + 1, Math.floor(((b + 1) * samples.length) / n));
    let peak = 0;
    for (let i = from; i < to; i++) peak = Math.max(peak, Math.abs(samples[i]));
    peaks.push(peak);
  }
  const loudest = Math.max(...peaks);
  return peaks.map((p) => (loudest > 0 ? Math.round((p / loudest) * 1000) / 1000 : 0));
}

/** Loudness 0 to 1 of an AnalyserNode's byte time-domain data (128 is silence), for the live bars. */
export function levelOf(bytes: ArrayLike<number>): number {
  if (bytes.length === 0) return 0;
  let sum = 0;
  for (let i = 0; i < bytes.length; i++) {
    const v = (bytes[i] - 128) / 128;
    sum += v * v;
  }
  // Speech's RMS is small; a square root makes quiet talking visible.
  return Math.min(1, Math.sqrt(Math.sqrt(sum / bytes.length)) * 1.2);
}

/** Recording formats in order of preference: Ogg Opus where the WebView can (WebKitGTK), else WebM Opus (WebView2),
 * else MP4. */
export const RECORDING_TYPES = ["audio/ogg;codecs=opus", "audio/webm;codecs=opus", "audio/webm", "audio/mp4"];

export function pickRecordingType(isSupported: (type: string) => boolean): string | null {
  return RECORDING_TYPES.find(isSupported) ?? null;
}

/** "0:07", "1:05:03". */
export function recordingTime(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const s = String(total % 60).padStart(2, "0");
  const m = Math.floor(total / 60) % 60;
  const h = Math.floor(total / 3600);
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}
