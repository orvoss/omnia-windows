// The networks' login window (core/src/omnia/bridge_login.rs): what it shows comes from the core as `networkLogin`
// events; what the user does goes back as `LoginEvent`s. One window at a time.

import { createSignal } from "solid-js";
import { NETWORKS } from "./networks";
import { core, errorText, type Network, type WebLoginEvent, type WebLoginKind } from "./core";
import { openRoom } from "./session";
import { askToConfirm, showError, showToast } from "./overlays";

export type LoginFlow = { id: string; name: string; description: string };
export type FieldType =
  | "username"
  | "password"
  | "phoneNumber"
  | "email"
  | "twoFactorCode"
  | "token"
  | "url"
  | "domain"
  | "select"
  | "captchaCode"
  | "other";
export type InputField = {
  type: FieldType;
  id: string;
  name: string;
  description: string;
  defaultValue: string;
  optional: boolean;
  pattern: string | null;
  options: string[];
};
export type LoginStep =
  | { type: "userInput"; loginId: string | null; stepId: string; instructions: string; fields: InputField[] }
  | {
      type: "displayAndWait";
      loginId: string | null;
      stepId: string;
      instructions: string;
      kind: "qr" | "emoji" | "code" | "nothing";
      data: string;
      imageUrl: string | null;
      canCancel: boolean;
    }
  | { type: "cookies"; loginId: string | null; stepId: string; instructions: string; url: string; hidden: boolean }
  | { type: "complete"; loginId: string | null; instructions: string }
  | { type: "unsupported"; loginId: string | null; kind: string };

export type LoginContent =
  | { kind: "loading" }
  | { kind: "flows"; flows: LoginFlow[]; recommended: string | null }
  | { kind: "input"; step: Extract<LoginStep, { type: "userInput" }>; submitting: boolean; error: string | null }
  | { kind: "display"; step: Extract<LoginStep, { type: "displayAndWait" }>; cancelling: boolean }
  /** `viaServer`: signed in on in omnia's login browser on the server, shown by `viewUrl` once it's open. */
  | {
      kind: "cookies";
      step: Extract<LoginStep, { type: "cookies" }>;
      submitting: boolean;
      error: string | null;
      viaServer: boolean;
      viewUrl: string | null;
    }
  | { kind: "complete"; instructions: string }
  | { kind: "error"; message: string | null; unsupported: boolean }
  | { kind: "discordChoice" }
  | { kind: "discordWeb"; submitting: boolean }
  | { kind: "discordToken"; submitting: boolean; error: string | null };

export type LoginEvent =
  | { type: "selectFlow"; flowId: string }
  | { type: "submitInput"; values: Record<string, string> }
  | { type: "submitCookies"; values: Record<string, string> }
  | { type: "cancelDisplay" }
  | { type: "tryAgain" }
  | { type: "discordWeb" }
  | { type: "discordPaste" }
  | { type: "discordToken"; token: string };

/** The open login window: its network and what it shows. */
const [login, setLogin] = createSignal<{ network: Network; content: LoginContent } | null>(null);
export { login };

/** The website sign-in window (`app/src/login_web.rs`): open, and whether a cookies step has all it needs (Done). */
const [web, setWeb] = createSignal<{ kind: WebLoginKind; open: boolean; ready: boolean } | null>(null);
export { web };

/** Google Messages' Google sign-in is under way (the server has no app login for it). */
const [googleSignIn, setGoogleSignIn] = createSignal(false);
export { googleSignIn };

/** The bridges the server has set up for app logins, fetched once a session (empty: it didn't answer). */
let available: Promise<string[]> | null = null;
export function loginNetworks(): Promise<string[]> {
  available ??= core.loginNetworks().then((list) => {
    if (list.length === 0) available = null; // Ask again next time: the server may be back.
    return list;
  });
  return available;
}

/** Clears cached bridge availability and re-queries the server. */
export function refreshLoginNetworks(): Promise<string[]> {
  available = core.refreshLoginNetworks().then((list) => {
    if (list.length === 0) available = null;
    return list;
  });
  return available;
}

/**
 * Logs in to a network: in omnia's login window if the server has its bridge set up for it, else through the bridge
 * bot's chat (sending it the login command), like the phone.
 */
export async function logIn(network: Network): Promise<void> {
  try {
    if ((await loginNetworks()).includes(network)) {
      setLogin({ network, content: { kind: "loading" } });
      await core.openNetworkLogin(network);
    } else if (network === "gmessages") {
      // Google Messages logs in with the Google account's cookies, got by signing in to Google in the app.
      await openGoogleSignIn();
    } else {
      await openBridgeChat(network, true);
    }
  } catch (e) {
    setLogin(null);
    showError(e);
  }
}

/** Logs out of a network after asking: the bridge stops bridging it until the next login; the chats stay. */
export function logOut(network: Network, onDone?: () => void): void {
  const name = NETWORKS[network].name;
  askToConfirm({
    title: `Log out of ${name}?`,
    text: `omnia stops getting your ${name} messages until you log in again. Your chats stay here.`,
    confirm: "Log out",
    danger: true,
    onConfirm: () => {
      showToast(`Logging out of ${name}…`);
      core.logOutOfNetwork(network).then(
        () => {
          showToast(`Logged out of ${name}`);
          onDone?.();
        },
        (e) => showError(`Couldn't log out of ${name}: ${errorText(e)}`),
      );
    },
  });
}

/** Logs out of one specific account on a network after asking. */
export function logOutAccount(network: Network, loginId: string, accountName: string, onDone?: () => void): void {
  const networkName = NETWORKS[network].name;
  const label = accountName.trim() || networkName;
  askToConfirm({
    title: `Log out of ${label}?`,
    text: `omnia stops getting messages for ${label} on ${networkName} until you log in again. Your chats stay here.`,
    confirm: "Log out",
    danger: true,
    onConfirm: () => {
      showToast(`Logging out of ${label}…`);
      core.logOutOfAccount(network, loginId).then(
        () => {
          showToast(`Logged out of ${label}`);
          onDone?.();
        },
        (e) => showError(`Couldn't log out of ${label}: ${errorText(e)}`),
      );
    },
  });
}

/** Opens the chat with a network's bridge bot (made if there's none), sending it the login command if `login`. */
export async function openBridgeChat(network: Network, login: boolean): Promise<void> {
  try {
    await openRoom(await core.openBridgeChat(network, login));
  } catch (e) {
    showError(e);
  }
}

export function sendLoginEvent(event: LoginEvent): void {
  core.networkLoginEvent(event).catch(showError);
}

/** Closes the window; a login that isn't finished is cancelled on the server. */
export function closeLogin(): void {
  setLogin(null);
  closeWeb();
  core.closeNetworkLogin().catch(() => {});
}

/** Opens (or opens again) the website sign-in window. */
export function openWeb(kind: WebLoginKind): void {
  setWeb({ kind, open: true, ready: false });
  core.openLoginWeb(kind).catch((e) => {
    setWeb(null);
    showError(e);
  });
}

function closeWeb(): void {
  if (!web()) return;
  setWeb(null);
  core.closeLoginWeb().catch(() => {});
}

/** Sends what the website sign-in collected. */
export function webDone(): void {
  setWeb(null);
  core.loginWebDone().catch(showError);
}

async function openGoogleSignIn(): Promise<void> {
  setGoogleSignIn(true);
  try {
    await core.openLoginWeb("google");
    setWeb({ kind: "google", open: true, ready: false });
  } catch (e) {
    setGoogleSignIn(false);
    throw e;
  }
}

export function cancelGoogleSignIn(): void {
  setGoogleSignIn(false);
  closeWeb();
}

/**
 * The website sign-in window a login step needs: a cookies step opens one for its page (again after a refused
 * submit only when asked), Discord's website its login page. Null when the step needs none.
 */
export function webFor(content: LoginContent, before: LoginContent | null): WebLoginKind | null {
  if (content.kind === "cookies" && content.viaServer) {
    // The server's login browser, once its page is known (the core waits for the sign-in and submits it itself).
    const same = before?.kind === "cookies" && before.viaServer && before.viewUrl === content.viewUrl;
    return content.viewUrl && !content.submitting && !same ? "browser" : null;
  }
  if (content.kind === "cookies") {
    const same = before?.kind === "cookies" && before.step.stepId === content.step.stepId;
    return !content.submitting && !content.error && !same ? "cookies" : null;
  }
  if (content.kind === "discordWeb") return !content.submitting && before?.kind !== "discordWeb" ? "discord" : null;
  return null;
}

export function handleWebEvent(event: WebLoginEvent): void {
  const current = web();
  switch (event.state) {
    case "open":
      if (current?.kind === event.kind) setWeb({ kind: event.kind, open: true, ready: event.ready });
      break;
    case "closed":
      if (current?.kind === event.kind) setWeb({ ...current, open: false, ready: false });
      if (event.kind === "google") setGoogleSignIn(false);
      break;
    case "googleSent":
      setWeb(null);
      setGoogleSignIn(false);
      void openRoom(event.roomId);
      break;
    case "failed":
      if (current?.kind === event.kind) setWeb({ ...current, open: false, ready: false });
      if (event.kind === "google") setGoogleSignIn(false);
      showError(event.message);
      break;
  }
}

/** Closes the window and logs in through the bot's chat instead. */
export function useBotInstead(): void {
  const current = login();
  closeLogin();
  if (current) void openBridgeChat(current.network, true);
}

export function handleLoginEvent(event: { type: "networkLogin"; network: Network; content: LoginContent } | { type: "networkLoginClosed"; network: Network }) {
  const current = login();
  // Events of a window that was closed (or replaced) are dropped.
  if (!current || current.network !== event.network) return;
  if (event.type === "networkLoginClosed") {
    setLogin(null);
    closeWeb();
    return;
  }
  setLogin({ network: event.network, content: event.content });
  const kind = webFor(event.content, current.content);
  if (kind) openWeb(kind);
  else if (event.content.kind === "cookies" && event.content.viaServer) {
    // Nothing to close while the server's browser opens; once the sign-in is submitted (or refused) the window goes.
    if (event.content.submitting || event.content.error) closeWeb();
  } else if (event.content.kind !== "cookies" && event.content.kind !== "discordWeb") closeWeb();
}

/** Forgets the session's answers (after signing out). */
export function resetLogins() {
  available = null;
  setLogin(null);
  if (web()) core.closeLoginWeb().catch(() => {});
  setWeb(null);
  setGoogleSignIn(false);
}
