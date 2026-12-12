import { For, Match, Show, Switch, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { openUrl } from "@tauri-apps/plugin-opener";
import { save } from "@tauri-apps/plugin-dialog";
import { invoke } from "@tauri-apps/api/core";
import { core, type CallLog, type Content, type EventEntry, type MediaRef } from "../lib/core";
import { openLink } from "../lib/openLink";
import { isResolving, openReel, reelShown } from "../lib/reels";
import { LinkPreviewCard } from "./LinkPreview";
import { audioUrl, fileUrl } from "../lib/media";
import { isGifMedia } from "../lib/gifs";
import { STICKER_MAX, duration, fileSize, linkify, mapLink, mediaBox, waveformBars, geoPoint, mapTiles } from "../lib/messages";
import { attempt, showError } from "../lib/overlays";
import { session, setViewing } from "../lib/session";
import { Album } from "./Album";
import { Icon } from "./Icon";
import { Translatable } from "./Translated";
import { nsfwMode } from "../lib/nsfw";
import { codeTheme } from "../lib/themes";
import { highlightBlocks } from "../lib/highlight";
import { applyPlayback, playback } from "../lib/playback";
import { formatSpeed, loadAudioSpeed, nextAudioSpeed, saveAudioSpeed } from "../lib/video";
import "./MessageContent.css";

export { openLink };

/** A Messenger or Instagram call, drawn like Messenger's card (as on the phone): its icon, title ("Missed audio call")
 * and subtitle ("46 secs"), and Call back (Call again on your own calls), which opens the chat on the network in the browser. */
function CallCard(props: { call: CallLog }) {
  return (
    <div class="call-card" classList={{ missed: props.call.missed }}>
      <div class="call-card-head">
        <span class="call-card-icon">
          <Icon name={props.call.video ? "videoCall" : props.call.missed ? "phoneMissed" : "phone"} size={20} />
        </span>
        <span class="call-card-text">
          <span class="call-card-title">{props.call.title}</span>
          <Show when={props.call.subtitle.trim()}>
            <span class="call-card-subtitle">{props.call.subtitle}</span>
          </Show>
        </span>
      </div>
      <Show when={!props.call.ongoing}>
        <button type="button" class="call-card-back" onClick={() => attempt(openUrl(props.call.callBack))}>
          {props.call.own ? "Call again" : "Call back"}
        </button>
      </Show>
    </div>
  );
}

/** A message's text: the core's sanitised HTML if any, else the plain body with its links. */
export function RichText(props: { body: string; html: string | null }) {
  return (
    <Show when={props.html} fallback={<PlainText text={props.body} />}>
      {(html) => <RichHtml html={html()} />}
    </Show>
  );
}

/** Sanitised HTML; its code blocks highlighted with the selected VS Code theme (lib/highlight.ts). */
function RichHtml(props: { html: string }) {
  let el!: HTMLSpanElement;
  createEffect(() => {
    const theme = codeTheme();
    if (props.html.includes("<pre")) highlightBlocks(el, theme);
  });
  return <span ref={el} class="rich-text" innerHTML={props.html} onClick={openLink} />;
}

function PlainText(props: { text: string }) {
  return (
    <span class="plain-text" onClick={openLink}>
      <For each={linkify(props.text)}>{(part) => (part.url ? <a href={part.url}>{part.text}</a> : part.text)}</For>
    </span>
  );
}

/** Saves a message's file where the user picks. */
export async function saveFile(media: MediaRef, filename: string) {
  try {
    const path = await save({ defaultPath: filename });
    if (path) await invoke("save_media", { key: media.key, path });
  } catch (e) {
    showError(e);
  }
}

export function MessageContent(props: { entry: EventEntry }) {
  const c = () => props.entry.content;
  return (
    <Switch fallback={<span class="message-unsupported">{props.entry.summary}</span>}>
      <Match when={props.entry.call}>{(call) => <CallCard call={call()} />}</Match>
      <Match when={(c().type === "text" || c().type === "notice") && (c() as Extract<Content, { body: string; html: string | null }>)}>
        {(t) => (
          <>
            <Translatable text={t().body} own={props.entry.own} html={t().html}>
              <RichText body={t().body} html={t().html} />
            </Translatable>
            <Show when={c().type === "text" && !props.entry.deleted && (props.entry.linkPreviews || props.entry.linkPreviewUrl)}>
              <LinkPreviewCard url={props.entry.linkPreviewUrl ?? null} bridge={props.entry.linkPreviews} />
            </Show>
          </>
        )}
      </Match>
      <Match when={c().type === "emote" && (c() as Extract<Content, { body: string; html: string | null }>)}>
        {(t) => (
          <>
            <span class="emote-name">* {props.entry.senderName} </span>
            <Translatable text={t().body} own={props.entry.own} html={t().html}>
              <RichText body={t().body} html={t().html} />
            </Translatable>
          </>
        )}
      </Match>
      <Match when={c().type === "image" && (c() as Extract<Content, { type: "image" }>)}>
        {(img) => {
          const animated = () => isGifMedia(img().media.mime, img().filename);
          return (
            <>
              <Picture
                media={animated() ? img().media : (img().thumbnail ?? img().media)}
                width={img().width}
                height={img().height}
                alt={img().caption ?? img().filename}
                animated={animated()}
                onOpen={() => (props.entry.reel ? openReel(props.entry) : setViewing(props.entry.id))}
                reel={props.entry.reel ? { resolving: isResolving(props.entry), onShown: () => reelShown(props.entry) } : undefined}
              />
              <Caption text={props.entry.reel?.hideCaption ? null : img().caption} html={img().captionHtml} own={props.entry.own} />
            </>
          );
        }}
      </Match>
      <Match when={c().type === "video" && (c() as Extract<Content, { type: "video" }>)}>
        {(v) => (
          <>
            <Picture
              media={v().thumbnail}
              width={v().width}
              height={v().height}
              alt={v().caption ?? v().filename}
              onOpen={() => setViewing(props.entry.id)}
              video={duration(v().durationMs)}
              reel={props.entry.reel ? { resolving: false } : undefined}
            />
            <Caption text={props.entry.reel?.hideCaption ? null : v().caption} html={v().captionHtml} own={props.entry.own} />
          </>
        )}
      </Match>
      <Match when={c().type === "album" && (c() as Extract<Content, { type: "album" }>)}>
        {(a) => (
          <>
            <Album items={a().items} />
            <Caption text={a().caption} html={a().captionHtml} own={props.entry.own} />
          </>
        )}
      </Match>
      <Match when={c().type === "sticker" && (c() as Extract<Content, { type: "sticker" }>)}>
        {(s) => <Picture media={s().media} width={s().width} height={s().height} alt={s().body} max={STICKER_MAX} sticker />}
      </Match>
      <Match when={c().type === "audio" && (c() as Extract<Content, { type: "audio" }>)}>
        {(a) => (
          <>
            <AudioPlayer media={a().media} durationMs={a().durationMs} waveform={a().waveform} voice={a().voice} filename={a().filename} />
            <Show when={!a().voice}>
              <div class="file-name">{a().filename}</div>
            </Show>
            <Caption text={a().caption} html={null} own={props.entry.own} />
          </>
        )}
      </Match>
      <Match when={c().type === "file" && (c() as Extract<Content, { type: "file" }>)}>
        {(f) => (
          <>
            <button class="file-card" onClick={() => saveFile(f().media, f().filename)} title="Save">
              <span class="file-icon">
                <Icon name="file" size={22} />
              </span>
              <span class="file-text">
                <span class="file-name">{f().filename}</span>
                <span class="file-size">{fileSize(f().media.size)}</span>
              </span>
              <Icon name="download" size={18} />
            </button>
            <Caption text={f().caption} html={f().captionHtml} own={props.entry.own} />
          </>
        )}
      </Match>
      <Match when={c().type === "location" && (c() as Extract<Content, { type: "location" }>)}>
        {(l) => (
          <a
            class="location-card"
            href={mapLink(l().geoUri) ?? "#"}
            onClick={openLink}
          >
            <LocationMap geoUri={l().geoUri} />
            <span class="location-text">
              <Icon name="locationPin" size={18} />
              <span>{l().body.replace(/^Location: /, "") || "Location"}</span>
            </span>
          </a>
        )}
      </Match>
      <Match when={c().type === "poll" && (c() as Extract<Content, { type: "poll" }>)}>
        {(p) => <Poll entry={props.entry} poll={p()} />}
      </Match>
      <Match when={c().type === "deleted"}>
        <span class="message-deleted">Message deleted</span>
      </Match>
      <Match when={c().type === "undecryptable"}>
        <span class="message-deleted">Waiting for this message</span>
      </Match>
    </Switch>
  );
}

const MAP = { width: 280, height: 150, zoom: 15 };

/** The map around a location: OpenStreetMap's tiles with a pin in the middle (the card opens the full map). */
function LocationMap(props: { geoUri: string }) {
  const point = () => geoPoint(props.geoUri);
  return (
    <Show when={point()}>
      {(p) => (
        <span class="location-map" style={{ width: `${MAP.width}px`, height: `${MAP.height}px` }}>
          <For each={mapTiles(p().lat, p().lon, MAP.zoom, MAP.width, MAP.height)}>
            {(t) => <img src={t.url} alt="" draggable={false} loading="lazy" style={{ left: `${t.left}px`, top: `${t.top}px` }} />}
          </For>
          <span class="location-pin">
            <Icon name="locationPin" size={28} />
          </span>
          <span class="location-credit">© OpenStreetMap</span>
        </span>
      )}
    </Show>
  );
}

function Caption(props: { text: string | null; html: string | null; own: boolean }) {
  return (
    <Show when={props.text}>
      {(text) => (
        <div class="caption">
          <Translatable text={text()} own={props.own} html={props.html}>
            <RichText body={text()} html={props.html} />
          </Translatable>
        </div>
      )}
    </Show>
  );
}

function Picture(props: {
  media: MediaRef | null;
  width: number | null;
  height: number | null;
  alt: string;
  max?: { width: number; height: number };
  onOpen?: () => void;
  /** A video's duration: shows the play mark. */
  video?: string;
  /** Animated image (GIF): load full bytes rather than a static server thumbnail. */
  animated?: boolean;
  sticker?: boolean;
  /** A shared reel: the play mark (a spinner while the bridge fetches it) and the "Reel" tag. */
  reel?: { resolving: boolean; onShown?: () => void };
}) {
  const box = () => mediaBox(props.width, props.height, props.max);
  // An unresolved reel is asked for once it's on screen, like the phone.
  let button!: HTMLButtonElement;
  onMount(() => {
    if (!props.reel?.onShown) return;
    const observer = new IntersectionObserver((entries) => {
      if (entries.some((e) => e.isIntersecting)) {
        observer.disconnect();
        props.reel?.onShown?.();
      }
    });
    observer.observe(button);
    onCleanup(() => observer.disconnect());
  });
  const [failed, setFailed] = createSignal(false);
  const src = () => fileUrl(props.media, props.animated ? undefined : Math.max(box().width, box().height));
  // NSFW mode blurs every photo, video and sticker, the user's own too, until it's tapped.
  const [revealed, setRevealed] = createSignal(false);
  const hidden = () => nsfwMode() && !revealed();
  return (
    <button
      ref={button}
      class="picture"
      classList={{ sticker: !!props.sticker, blurred: hidden() }}
      style={{ width: `${box().width}px`, height: `${box().height}px` }}
      onClick={() => (hidden() ? setRevealed(true) : props.onOpen?.())}
      disabled={!props.onOpen && !hidden()}
      aria-label={hidden() ? "Show hidden media" : props.alt}
    >
      <Show when={src() && !failed()} fallback={<span class="picture-missing">{props.video !== undefined ? "Video" : "Photo"}</span>}>
        <img src={src()!} alt={props.alt} loading="lazy" draggable={false} onError={() => setFailed(true)} />
      </Show>
      <Show when={hidden()}>
        <span class="show-media">Show</span>
      </Show>
      <Show when={props.reel && !hidden()}>
        <span class="reel-tag">Reel</span>
        <Show when={props.video === undefined}>
          <span class="play-mark" classList={{ busy: props.reel!.resolving }}>
            <Show when={props.reel!.resolving} fallback={<Icon name="play" size={22} />}>
              <span class="reel-spinner" aria-label="Fetching the reel" />
            </Show>
          </span>
        </Show>
      </Show>
      <Show when={props.video !== undefined && !hidden()}>
        <span class="play-mark">
          <Icon name="play" size={22} />
        </span>
        <Show when={props.video}>
          <span class="video-length">{props.video}</span>
        </Show>
      </Show>
    </button>
  );
}

/** Voice messages and audio files: play/pause, the waveform (click or drag to seek) and the time. */
function AudioPlayer(props: { media: MediaRef; durationMs: number | null; waveform: number[]; voice: boolean; filename?: string }) {
  let audio: HTMLAudioElement | undefined;
  // Set when the file can't be decoded or played: the player then offers to open it in another app.
  const [failed, setFailed] = createSignal(false);
  const [speed, setSpeed] = createSignal(loadAudioSpeed());
  const [playing, setPlaying] = createSignal(false);
  const [position, setPosition] = createSignal(0);
  const [length, setLength] = createSignal((props.durationMs ?? 0) / 1000);
  const bars = () => waveformBars(props.waveform, props.voice ? 40 : 32);
  const progress = () => (length() > 0 ? position() / length() : 0);

  function element(): HTMLAudioElement | null {
    if (audio) return audio;
    const url = audioUrl(props.media);
    if (!url) return null;
    audio = new Audio(url);
    // The synced level (the video player's slider sets it); mute is the videos' own, so a voice message never
    // plays silently.
    applyPlayback(audio, { volume: playback().volume, muted: false });
    audio.playbackRate = speed();
    audio.addEventListener("error", () => {
      setPlaying(false);
      setFailed(true);
    });
    audio.addEventListener("timeupdate", () => setPosition(audio!.currentTime));
    audio.addEventListener("loadedmetadata", () => Number.isFinite(audio!.duration) && setLength(audio!.duration));
    audio.addEventListener("ended", () => {
      setPlaying(false);
      setPosition(0);
    });
    audio.addEventListener("pause", () => setPlaying(false));
    audio.addEventListener("play", () => setPlaying(true));
    return audio;
  }
  onCleanup(() => audio?.pause());

  function toggle() {
    const a = element();
    if (!a) return;
    applyPlayback(a, { volume: playback().volume, muted: false });
    if (a.paused) {
      a.playbackRate = speed();
      a.play().catch(() => {
        setPlaying(false);
        setFailed(true);
      });
    } else a.pause();
  }

  function cycleSpeed() {
    const next = nextAudioSpeed(speed());
    setSpeed(next);
    saveAudioSpeed(next);
    if (audio) audio.playbackRate = next;
  }

  /** Opens the file in the system's default app, for audio this player can't decode. */
  async function openExternally() {
    try {
      await core.openMediaWith(props.media.key, props.filename || (props.voice ? "voice-message.ogg" : "audio"));
    } catch (e) {
      showError(e);
    }
  }

  function seek(e: PointerEvent) {
    const bar = e.currentTarget as HTMLElement;
    const at = (x: number) => {
      const box = bar.getBoundingClientRect();
      const fraction = Math.max(0, Math.min(1, (x - box.left) / box.width));
      const a = element();
      if (a && length() > 0) {
        a.currentTime = fraction * length();
        setPosition(a.currentTime);
      }
    };
    at(e.clientX);
    bar.setPointerCapture(e.pointerId);
    const move = (m: PointerEvent) => at(m.clientX);
    const up = () => {
      bar.removeEventListener("pointermove", move);
      bar.removeEventListener("pointerup", up);
    };
    bar.addEventListener("pointermove", move);
    bar.addEventListener("pointerup", up);
  }

  return (
    <Show
      when={!failed()}
      fallback={
        <div class="audio-player audio-failed" role="alert">
          <span class="audio-failed-text">Couldn't play</span>
          <button class="audio-open" onClick={openExternally}>
            Open externally
          </button>
        </div>
      }
    >
      <div class="audio-player">
        <button class="audio-toggle" aria-label={playing() ? "Pause" : "Play"} onClick={toggle}>
          <Icon name={playing() ? "pause" : "play"} size={18} />
        </button>
        <div class="waveform" onPointerDown={seek} role="slider" aria-valuenow={Math.round(progress() * 100)} aria-label="Position">
          <For each={bars()}>
            {(h, i) => <span class="wave-bar" classList={{ played: i() / bars().length < progress() }} style={{ height: `${Math.round(h * 100)}%` }} />}
          </For>
        </div>
        <span class="audio-time">{duration((playing() || position() > 0 ? position() : length()) * 1000)}</span>
        <button class="audio-speed" aria-label={`Playback speed ${formatSpeed(speed())}`} title="Playback speed" onClick={cycleSpeed}>
          {formatSpeed(speed())}
        </button>
      </div>
    </Show>
  );
}

function Poll(props: { entry: EventEntry; poll: Extract<Content, { type: "poll" }> }) {
  const voted = () => props.poll.answers.some((a) => a.own);
  const showVotes = () => props.poll.ended || (props.poll.disclosed && voted());
  function vote(id: string) {
    const gen = session.generation();
    if (gen === null || props.poll.ended) return;
    const current = props.poll.answers.filter((a) => a.own).map((a) => a.id);
    let answers: string[];
    if (props.poll.maxSelections <= 1) answers = [id];
    else if (current.includes(id)) answers = current.filter((a) => a !== id);
    else answers = [...current, id].slice(-props.poll.maxSelections);
    attempt(core.vote(gen, props.entry.id, answers));
  }
  return (
    <div class="poll">
      <div class="poll-question">{props.poll.question}</div>
      <For each={props.poll.answers}>
        {(a) => (
          <button class="poll-answer" classList={{ own: a.own }} disabled={props.poll.ended} onClick={() => vote(a.id)}>
            <span class="poll-answer-text">{a.text}</span>
            <Show when={showVotes()}>
              <span class="poll-votes">{a.votes}</span>
              <span class="poll-bar" style={{ width: `${props.poll.totalVotes ? (a.votes / props.poll.totalVotes) * 100 : 0}%` }} />
            </Show>
          </button>
        )}
      </For>
      <div class="poll-footer">
        {props.poll.ended ? "Final results · " : ""}
        {props.poll.totalVotes} {props.poll.totalVotes === 1 ? "vote" : "votes"}
      </div>
    </div>
  );
}
