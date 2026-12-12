import { Show, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { applyPlayback, playback, setPlayback } from "../lib/playback";
import { HIDE_AFTER_MS, HOLD_AFTER_MS, HOLD_SPEED, SKIP_SECONDS, bufferedEnd, formatSpeed, fractionOf, loadVideoSpeed, nextFeedback, nextSpeed, playerTime, saveVideoSpeed, skipTarget, thirdOf } from "../lib/video";
import type { SkipFeedback } from "../lib/video";
import { exitFullscreen, fullscreenElement, onFullscreenChange, requestFullscreen } from "../lib/fullscreen";
import { Icon } from "./Icon";
import "./VideoPlayer.css";

/**
 * omnia's own video player, in place of the browser's bar (a port of omnia-android's OmniaVideoControls): play and
 * pause in the middle with 10 s skips, the time, a seek bar that shows how much has loaded, the speed button, mute
 * with a volume slider (synced, `lib/playback.ts`) and full screen over a dark fade at the bottom, and a thin progress line while the controls are hidden (they hide
 * 3 s after the mouse stops while it plays). Left and Right skip 10 s, a double-click on the left or right third
 * skips too (the middle goes full screen), and holding the mouse button down plays at 2x while it's held.
 */
export function VideoPlayer(props: { src: string }) {
  let box!: HTMLDivElement;
  let video!: HTMLVideoElement;
  const [playing, setPlaying] = createSignal(false);
  const [time, setTime] = createSignal(0);
  const [length, setLength] = createSignal(0);
  const [loaded, setLoaded] = createSignal(0);
  const [waiting, setWaiting] = createSignal(true);
  const [speed, setSpeed] = createSignal(loadVideoSpeed());
  const [holding, setHolding] = createSignal(false);
  const [full, setFull] = createSignal(false);
  const [shown, setShown] = createSignal(true);
  const [dragging, setDragging] = createSignal<number | null>(null);
  const [feedback, setFeedback] = createSignal<SkipFeedback | null>(null);

  let hideTimer: number | undefined;
  let holdTimer: number | undefined;
  let clickTimer: number | undefined;
  let feedbackTimer: number | undefined;
  let justHeld = false;

  const fraction = (seconds: number) => (length() > 0 ? Math.max(0, Math.min(1, seconds / length())) : 0);
  const played = () => dragging() ?? fraction(time());
  const buffering = () => waiting() && !video?.paused;

  function wake() {
    setShown(true);
    clearTimeout(hideTimer);
    if (playing()) hideTimer = window.setTimeout(() => setShown(false), HIDE_AFTER_MS);
  }

  function toggle() {
    if (video.paused) void video.play().catch(() => {});
    else video.pause();
  }

  function skip(delta: number) {
    video.currentTime = skipTarget(video.currentTime, delta, video.duration);
    setTime(video.currentTime);
    wake();
  }

  function applyRate() {
    video.playbackRate = holding() ? HOLD_SPEED : speed();
  }

  function toggleFull() {
    // With WebKit's prefixed API as a fallback, for macOS 12.0–12.2.
    if (fullscreenElement()) void exitFullscreen();
    else void requestFullscreen(box);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key !== "ArrowLeft" && e.key !== "ArrowRight") return;
    // The volume slider's own arrows change the volume.
    if ((e.target as Element | null)?.classList?.contains("vp-volume-slider")) return;
    e.preventDefault();
    e.stopPropagation();
    skip(e.key === "ArrowLeft" ? -SKIP_SECONDS : SKIP_SECONDS);
  }
  const onFullscreen = () => setFull(fullscreenElement() === box);
  let stopFullscreen: (() => void) | undefined;

  // The synced level and mute, also when another device changes them.
  createEffect(() => applyPlayback(video, playback()));
  const muted = () => playback().muted || playback().volume === 0;
  function toggleMute() {
    // Unmuting at no volume brings the sound back at half.
    if (muted()) setPlayback({ muted: false, volume: playback().volume === 0 ? 0.5 : playback().volume });
    else setPlayback({ muted: true });
    wake();
  }

  onMount(() => {
    // Captured, so the viewer's own keys don't see these (it steps the gallery with its buttons while a video shows).
    window.addEventListener("keydown", onKey, true);
    stopFullscreen = onFullscreenChange(onFullscreen);
  });
  onCleanup(() => {
    window.removeEventListener("keydown", onKey, true);
    stopFullscreen?.();
    clearTimeout(hideTimer);
    clearTimeout(holdTimer);
    clearTimeout(clickTimer);
    clearTimeout(feedbackTimer);
    if (fullscreenElement() === box) void exitFullscreen();
  });

  function endHold() {
    clearTimeout(holdTimer);
    if (holding()) {
      setHolding(false);
      applyRate();
    }
  }

  function surfaceDown(e: PointerEvent) {
    if (e.button !== 0) return;
    justHeld = false;
    clearTimeout(holdTimer);
    holdTimer = window.setTimeout(() => {
      if (video.paused) return;
      justHeld = true;
      setHolding(true);
      applyRate();
    }, HOLD_AFTER_MS);
  }

  function surfaceClick() {
    if (justHeld) {
      justHeld = false;
      return;
    }
    // Waits a moment, so a double-click doesn't also pause.
    clearTimeout(clickTimer);
    clickTimer = window.setTimeout(() => {
      toggle();
      wake();
    }, 220);
  }

  function surfaceDouble(e: MouseEvent) {
    clearTimeout(clickTimer);
    const rect = box.getBoundingClientRect();
    const third = thirdOf(e.clientX - rect.left, rect.width);
    if (third === "middle") return toggleFull();
    const forward = third === "forward";
    skip(forward ? SKIP_SECONDS : -SKIP_SECONDS);
    setFeedback((previous) => nextFeedback(previous, forward));
    const id = feedback()!.id;
    clearTimeout(feedbackTimer);
    feedbackTimer = window.setTimeout(() => feedback()?.id === id && setFeedback(null), 800);
  }

  function seekDown(e: PointerEvent) {
    if (e.button !== 0 || length() <= 0) return;
    const bar = e.currentTarget as HTMLElement;
    bar.setPointerCapture(e.pointerId);
    const at = (m: PointerEvent) => {
      const rect = bar.getBoundingClientRect();
      return fractionOf(m.clientX, rect.left, rect.width);
    };
    setDragging(at(e));
    const move = (m: PointerEvent) => setDragging(at(m));
    const up = (m: PointerEvent) => {
      bar.removeEventListener("pointermove", move);
      bar.removeEventListener("pointerup", up);
      bar.removeEventListener("pointercancel", up);
      // While dragging the bar follows the mouse; the video seeks when it's let go.
      if (m.type === "pointerup") video.currentTime = at(m) * length();
      setTime(at(m) * length());
      setDragging(null);
      wake();
    };
    bar.addEventListener("pointermove", move);
    bar.addEventListener("pointerup", up);
    bar.addEventListener("pointercancel", up);
  }

  function progress() {
    setTime(video.currentTime);
    setLoaded(bufferedEnd(video.buffered, video.currentTime));
  }

  const Track = (p: { thick?: boolean }) => (
    <div class="vp-track" classList={{ thick: p.thick }}>
      <div class="vp-loaded" style={{ width: `${Math.max(fraction(loaded()), played()) * 100}%` }} />
      <div class="vp-played" style={{ width: `${played() * 100}%` }} />
    </div>
  );

  return (
    <div class="video-player" classList={{ idle: !shown() && playing(), full: full() }} ref={box} onMouseMove={wake}>
      <video
        ref={video}
        class="vp-video"
        src={props.src}
        autoplay
        playsinline
        onPlay={() => {
          setPlaying(true);
          wake();
        }}
        onPause={() => {
          setPlaying(false);
          setWaiting(false);
          wake();
        }}
        onEnded={() => setShown(true)}
        onWaiting={() => setWaiting(true)}
        onStalled={() => setWaiting(true)}
        onPlaying={() => setWaiting(false)}
        onCanPlay={() => setWaiting(false)}
        onSeeked={() => setWaiting(false)}
        onLoadedMetadata={() => {
          setLength(video.duration);
          // Loading a video resets its rate, so the remembered speed goes on again.
          applyRate();
        }}
        onDurationChange={() => setLength(video.duration)}
        onTimeUpdate={progress}
        onProgress={progress}
      />
      <div
        class="vp-surface"
        onPointerDown={surfaceDown}
        onPointerUp={endHold}
        onPointerLeave={endHold}
        onPointerCancel={endHold}
        onClick={surfaceClick}
        onDblClick={surfaceDouble}
      />
      <Show when={feedback()}>
        {(f) => (
          <div class="vp-feedback" classList={{ forward: f().forward }}>
            {f().forward ? `${f().seconds} s ▸▸` : `◂◂ ${f().seconds} s`}
          </div>
        )}
      </Show>
      <Show when={holding()}>
        <div class="vp-hold">2× ▸▸</div>
      </Show>
      <Show when={!shown() && buffering()}>
        <div class="vp-centre">
          <div class="vp-spinner" />
        </div>
      </Show>
      <div class="vp-centre-controls" classList={{ hidden: !shown() }}>
        <button class="vp-skip" aria-label="Back 10 seconds" onClick={() => skip(-SKIP_SECONDS)}>
          <Icon name="rewind" size={30} />
          <span>10</span>
        </button>
        <button class="vp-play" aria-label={playing() ? "Pause" : "Play"} onClick={() => { toggle(); wake(); }}>
          <Show when={buffering()} fallback={<Icon name={playing() ? "pause" : "play"} size={32} />}>
            <div class="vp-spinner" />
          </Show>
        </button>
        <button class="vp-skip forward" aria-label="Forward 10 seconds" onClick={() => skip(SKIP_SECONDS)}>
          <Icon name="rewind" size={30} />
          <span>10</span>
        </button>
      </div>
      <div class="vp-bottom" classList={{ hidden: !shown() }}>
        <div class="vp-row">
          <span class="vp-time">
            {playerTime(dragging() !== null ? (dragging() as number) * length() : time())} / {playerTime(length())}
          </span>
          <button class="vp-speed" classList={{ changed: speed() !== 1 }} aria-label="Playback speed" onClick={() => { const next = nextSpeed(speed()); setSpeed(next); saveVideoSpeed(next); applyRate(); wake(); }}>
            {formatSpeed(speed())}
          </button>
          <div class="vp-volume">
            <button class="vp-icon" aria-label={muted() ? "Unmute" : "Mute"} title={muted() ? "Unmute" : "Mute"} onClick={toggleMute}>
              <Icon name={muted() ? "volumeOff" : "volume"} size={20} />
            </button>
            <input
              class="vp-volume-slider"
              type="range"
              min="0"
              max="1"
              step="0.01"
              aria-label="Volume"
              title={`Volume ${Math.round((muted() ? 0 : playback().volume) * 100)}%`}
              value={muted() ? 0 : playback().volume}
              style={{ "--level": `${(muted() ? 0 : playback().volume) * 100}%` }}
              onInput={(e) => {
                const volume = e.currentTarget.valueAsNumber;
                setPlayback({ volume, muted: volume === 0 });
                wake();
              }}
              onPointerDown={(e) => e.stopPropagation()}
            />
          </div>
          <button class="vp-icon" aria-label={full() ? "Exit full screen" : "Full screen"} onClick={toggleFull}>
            <Icon name={full() ? "exitFullscreen" : "fullscreen"} size={20} />
          </button>
        </div>
        <div class="vp-seek" role="slider" aria-label="Seek" aria-valuenow={Math.round(played() * 100)} onPointerDown={seekDown}>
          <Track thick={dragging() !== null} />
          <div class="vp-thumb" style={{ left: `${played() * 100}%` }} classList={{ big: dragging() !== null }} />
        </div>
      </div>
      <Show when={!shown() && length() > 0}>
        <div class="vp-line">
          <Track />
        </div>
      </Show>
    </div>
  );
}
