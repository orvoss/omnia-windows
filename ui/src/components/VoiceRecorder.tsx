import { For, Show, createSignal, onCleanup } from "solid-js";
import type { VoiceRecording } from "../lib/core";
import { downsample, levelOf, pickRecordingType, recordingTime } from "../lib/waveform";
import { Icon } from "./Icon";
import "./VoiceRecorder.css";

/** Held longer than this, the press is "hold to record": letting go sends. Shorter, it's a click and recording
 * goes on until Send or Cancel. */
const HOLD_MS = 400;
/** Shorter recordings are mistakes. */
const MIN_MS = 1000;
/** Live level bars shown, and how often one is added. */
const BARS = 36;
const BAR_EVERY_MS = 70;
/** A voice message's waveform has this many values. */
const WAVEFORM_VALUES = 100;

type Phase = "idle" | "starting" | "recording";

/**
 * The mic button (shown when the composer is empty) and, while recording, the bar with Cancel, the timer, live level
 * bars and Send. Hold the button to record and let go to send (slide off it first to cancel), or click it to
 * record until Send; Esc cancels. Records with MediaRecorder as Ogg Opus where the WebView can, else WebM Opus.
 */
export function VoiceRecorder(props: {
  disabled: boolean;
  onSend: (voice: VoiceRecording) => Promise<void>;
  onError: (message: string) => void;
  /** Tells the composer to hide its text box while recording. */
  onActive: (active: boolean) => void;
}) {
  const [phase, setPhase] = createSignal<Phase>("idle");
  const [latched, setLatched] = createSignal(false);
  const [outside, setOutside] = createSignal(false);
  const [elapsed, setElapsed] = createSignal(0);
  const [bars, setBars] = createSignal<number[]>(Array(BARS).fill(0));

  let stream: MediaStream | null = null;
  let recorder: MediaRecorder | null = null;
  let context: AudioContext | null = null;
  let analyser: AnalyserNode | null = null;
  let chunks: Blob[] = [];
  let levels: number[] = [];
  let timer: number | undefined;
  let startedAt = 0;
  let downAt = 0;
  let pointerDown = false;
  let armed = false;

  function setActive(active: boolean) {
    props.onActive(active);
    if (active) window.addEventListener("keydown", onKey, true);
    else window.removeEventListener("keydown", onKey, true);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      finish(false);
    } else if (e.key === "Enter" && latched()) {
      e.preventDefault();
      e.stopPropagation();
      finish(true);
    }
  }

  async function begin() {
    const type = typeof MediaRecorder === "undefined" || !navigator.mediaDevices ? null : pickRecordingType((t) => MediaRecorder.isTypeSupported(t));
    if (!type) {
      setPhase("idle");
      props.onError("Recording voice messages isn't available on this computer");
      return;
    }
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true } });
    } catch {
      setPhase("idle");
      props.onError("omnia can't use the microphone. Allow it in your system's privacy settings.");
      return;
    }
    context = new AudioContext();
    analyser = context.createAnalyser();
    analyser.fftSize = 512;
    context.createMediaStreamSource(stream).connect(analyser);
    chunks = [];
    levels = [];
    recorder = new MediaRecorder(stream, { mimeType: type });
    recorder.ondataavailable = (e) => e.data.size > 0 && chunks.push(e.data);
    recorder.start();
    startedAt = performance.now();
    setElapsed(0);
    setBars(Array(BARS).fill(0));
    setOutside(false);
    // Let go before the microphone was ready: the press was a click.
    setLatched(!pointerDown);
    setPhase("recording");
    setActive(true);
    const data = new Uint8Array(analyser.fftSize);
    timer = window.setInterval(() => {
      setElapsed(performance.now() - startedAt);
      analyser!.getByteTimeDomainData(data);
      const level = levelOf(data);
      levels.push(level);
      setBars((b) => [...b.slice(1), level]);
    }, BAR_EVERY_MS);
  }

  /** Stops recording; with `send`, sends it (unless it's too short). */
  async function finish(send: boolean) {
    const current = recorder;
    if (!current || phase() !== "recording") return;
    const durationMs = performance.now() - startedAt;
    const type = current.mimeType;
    const stopped = new Promise<void>((resolve) => (current.onstop = () => resolve()));
    if (current.state !== "inactive") current.stop();
    await stopped;
    release();
    if (!send) return;
    if (durationMs < MIN_MS) {
      props.onError("That recording is too short");
      return;
    }
    const blob = new Blob(chunks, { type });
    const waveform = await waveformOf(blob);
    try {
      await props.onSend({ bytes: new Uint8Array(await blob.arrayBuffer()), mime: type || "audio/webm", durationMs, waveform });
    } catch (e) {
      props.onError(e instanceof Error ? e.message : String(e));
    }
  }

  /** The waveform from the recording itself (decoded with Web Audio), else from the levels seen while recording. */
  async function waveformOf(blob: Blob): Promise<number[]> {
    try {
      const ctx = new AudioContext();
      try {
        const audio = await ctx.decodeAudioData(await blob.arrayBuffer());
        return downsample(audio.getChannelData(0), WAVEFORM_VALUES);
      } finally {
        ctx.close();
      }
    } catch {
      return downsample(levels, WAVEFORM_VALUES);
    }
  }

  function release() {
    window.clearInterval(timer);
    stream?.getTracks().forEach((t) => t.stop());
    context?.close().catch(() => {});
    stream = recorder = context = analyser = null;
    armed = false;
    setLatched(false);
    setPhase("idle");
    setActive(false);
  }
  onCleanup(() => {
    if (recorder && recorder.state !== "inactive") recorder.stop();
    release();
  });

  function onPointerDown(e: PointerEvent) {
    if (props.disabled) return;
    if (phase() === "idle") {
      pointerDown = true;
      downAt = performance.now();
      e.currentTarget instanceof HTMLElement && e.currentTarget.setPointerCapture(e.pointerId);
      setPhase("starting");
      begin();
    } else if (latched()) {
      armed = true;
    }
  }
  function onPointerMove(e: PointerEvent) {
    if (pointerDown && phase() === "recording") setOutside(!inside(e));
  }
  function onPointerUp(e: PointerEvent) {
    if (!pointerDown) return;
    pointerDown = false;
    if (phase() !== "recording") return;
    if (performance.now() - downAt > HOLD_MS) finish(inside(e));
    else setLatched(true);
  }
  function inside(e: PointerEvent): boolean {
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    return e.clientX >= box.left - 8 && e.clientX <= box.right + 8 && e.clientY >= box.top - 24 && e.clientY <= box.bottom + 24;
  }

  return (
    <>
      <Show when={phase() === "recording"}>
        <button type="button" class="icon-button voice-cancel" aria-label="Cancel recording" title="Cancel (Esc)" onClick={() => finish(false)}>
          <Icon name="trash" size={20} />
        </button>
        <div class="voice-live" classList={{ cancelling: outside() }}>
          <span class="voice-dot" />
          <span class="voice-time">{recordingTime(elapsed())}</span>
          <div class="voice-bars" aria-hidden="true">
            <For each={bars()}>{(level) => <span style={{ height: `${Math.max(3, Math.round(level * 24))}px` }} />}</For>
          </div>
          <Show when={!latched()}>
            <span class="voice-hint">{outside() ? "Release to cancel" : "Release to send, slide away to cancel"}</span>
          </Show>
        </div>
      </Show>
      <button
        type="button"
        class="send-button voice-button"
        classList={{ cancelling: outside() }}
        aria-label={phase() === "recording" ? "Send voice message" : "Record a voice message (hold, or click to start)"}
        title={phase() === "recording" ? "Send" : "Record a voice message"}
        disabled={props.disabled}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerUp}
        onClick={() => {
          if (armed) finish(true);
        }}
      >
        <Icon name={phase() === "recording" ? "send" : "mic"} size={20} />
      </button>
    </>
  );
}
