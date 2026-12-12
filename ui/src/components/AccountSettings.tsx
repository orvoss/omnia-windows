import { For, Show, createResource } from "solid-js";
import { core, errorText, type Session } from "../lib/core";
import { listTime } from "../lib/format";
import { askForName, askToConfirm, showToast } from "../lib/overlays";

/** "Last online 3:04 pm from 100.64.0.2", or what's known of it. */
export function lastSeenText(s: Pick<Session, "current" | "lastSeenAt" | "lastSeenIp">, now = Date.now()): string {
  if (s.current) return "This computer";
  const when = s.lastSeenAt ? `Last online ${listTime(s.lastSeenAt, now)}` : "Not seen lately";
  return s.lastSeenIp ? `${when} from ${s.lastSeenIp}` : when;
}

/** Settings' Sessions: the account's devices, this one first; others can be renamed or signed out (with the password). */
export function SessionsSettings(props: { onError: (text: string) => void }) {
  const [sessions, { refetch }] = createResource(() => core.sessions());
  const fail = (e: unknown) => props.onError(errorText(e));

  function rename(s: Session) {
    askForName({
      title: "Rename session",
      label: "Name",
      initial: s.name ?? "",
      confirm: "Rename",
      onSubmit: (name) => core.renameSession(s.deviceId, name).then(refetch, fail),
    });
  }

  function signOut(s: Session) {
    askToConfirm({
      title: `Sign out ${s.name ?? s.deviceId}?`,
      text: "It stops getting your messages. Signing in there again needs your password, and it may need verifying.",
      confirm: "Sign out",
      danger: true,
      onConfirm: () =>
        askForName({
          title: "Your password",
          label: "omnia password",
          initial: "",
          confirm: "Sign out",
          secret: true,
          onSubmit: (password) =>
            core.signOutSession(s.deviceId, password).then(() => {
              showToast("Signed out");
              refetch();
            }, fail),
        }),
    });
  }

  return (
    <section id="setting-account-sessions">
      <h3>Sessions</h3>
      <Show when={sessions.error}>
        <p class="settings-note">{errorText(sessions.error)}</p>
      </Show>
      <div class="settings-group">
        <For each={sessions()}>
          {(s) => (
            <div class="settings-ad">
              <span class="settings-switch-text">
                <span class="settings-ad-text">
                  {s.name ?? s.deviceId}
                  <Show when={s.verified === false}>
                    <span class="settings-tag">Not verified</span>
                  </Show>
                </span>
                <small>
                  {lastSeenText(s)} · {s.deviceId}
                </small>
              </span>
              <span class="settings-buttons">
                <button class="button secondary" onClick={() => rename(s)}>
                  Rename
                </button>
                <Show when={!s.current}>
                  <button class="button secondary danger-text" onClick={() => signOut(s)}>
                    Sign out
                  </button>
                </Show>
              </span>
            </div>
          )}
        </For>
      </div>
    </section>
  );
}

/** Settings' Blocked people: whose messages and invites don't show, on every device. */
export function BlockedSettings(props: { onError: (text: string) => void }) {
  const [blocked, { refetch }] = createResource(() => core.blockedUsers());
  return (
    <section id="setting-account-blocked">
      <h3>Blocked People</h3>
      <Show
        when={(blocked() ?? []).length > 0}
        fallback={<p class="settings-note">{blocked.error ? errorText(blocked.error) : "Nobody. Block someone from their profile in a chat's members."}</p>}
      >
        <div class="settings-group">
          <For each={blocked()}>
            {(u) => (
              <div class="settings-ad">
                <span class="settings-switch-text">
                  <span class="settings-ad-text">{u.name ?? u.userId}</span>
                  <Show when={u.name}>
                    <small class="selectable">{u.userId}</small>
                  </Show>
                </span>
                <button class="button secondary" onClick={() => core.setBlocked(u.userId, false).then(refetch, (e) => props.onError(errorText(e)))}>
                  Unblock
                </button>
              </div>
            )}
          </For>
        </div>
      </Show>
    </section>
  );
}
