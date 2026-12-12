// Updates (app/src/updates.rs, through omnia-server's `updates` service): Settings → About checks on request, and a
// quiet check after sign-in and every few hours shows a banner over the chat list when a newer build is out.

import { createSignal } from "solid-js";
import { core, errorText, type UpdateInfo } from "./core";

export type UpdateState =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "upToDate"; at: number }
  | { kind: "available"; update: UpdateInfo }
  | { kind: "installing"; update: UpdateInfo }
  | { kind: "failed"; message: string };

/** How often the quiet check runs while omnia is open. */
const CHECK_EVERY_MS = 6 * 60 * 60 * 1000;
/** The first quiet check waits this long, so it doesn't slow the start. */
const FIRST_CHECK_AFTER_MS = 30 * 1000;

const [state, setState] = createSignal<UpdateState>({ kind: "idle" });
/** The banner was closed for this version. */
const [dismissed, setDismissed] = createSignal<string | null>(null);

export const updateState = state;

/** The update the banner offers, unless closed. */
export function offeredUpdate(): UpdateInfo | null {
  const s = state();
  return s.kind === "available" && dismissed() !== s.update.version ? s.update : null;
}

export const dismissUpdate = () => {
  const s = state();
  if (s.kind === "available") setDismissed(s.update.version);
};

/** Looks for a newer build. `quiet`: a failure leaves the state as it was (the banner check). */
export async function checkForUpdate(quiet = false) {
  const before = state();
  if (before.kind === "checking" || before.kind === "installing") return;
  if (!quiet) setState({ kind: "checking" });
  try {
    const update = await core.checkForUpdate();
    setState(update ? { kind: "available", update } : { kind: "upToDate", at: Date.now() });
  } catch (e) {
    if (quiet) setState(before);
    else setState({ kind: "failed", message: errorText(e) });
  }
}

/** Downloads and installs the update found, then omnia restarts. */
export async function installUpdate() {
  const s = state();
  if (s.kind !== "available") return;
  setState({ kind: "installing", update: s.update });
  try {
    await core.installUpdate();
  } catch (e) {
    setState({ kind: "failed", message: errorText(e) });
  }
}

let started = false;
/** Starts the quiet checks (once). */
export function startUpdateChecks() {
  if (started) return;
  started = true;
  window.setTimeout(() => {
    void checkForUpdate(true);
    window.setInterval(() => void checkForUpdate(true), CHECK_EVERY_MS);
  }, FIRST_CHECK_AFTER_MS);
}
