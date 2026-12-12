import { For, Match, Switch } from "solid-js";
import { core, type VerifyState } from "../lib/core";
import { setDeviceVerification } from "../lib/session";
import { onEscape, showError } from "../lib/overlays";
import "./Recovery.css";

/** Whether the verification is still going (closing the dialog then cancels it). */
export function isUnderway(state: VerifyState): boolean {
  return state.type !== "done" && state.type !== "cancelled";
}

/**
 * Verifying this session with another of the user's devices by comparing emoji, like the phone's "Verify with another
 * device": asked from here (the recovery key dialog) or by the other session, which this accepts.
 */
export function DeviceVerification(props: { state: VerifyState }) {
  function close() {
    if (isUnderway(props.state)) core.cancelDeviceVerification().catch(() => {});
    setDeviceVerification(null);
  }
  const act = (command: Promise<void>) => command.catch(showError);

  return (
    <div class="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div class="dialog verify-dialog" role="dialog" aria-label="Verify this session" tabIndex={-1} onKeyDown={onEscape(close)}>
        <Switch>
          <Match when={props.state.type === "incoming" && props.state}>
            {(s) => (
              <>
                <h2>Verify this session?</h2>
                <p>
                  {s().device} wants to verify this computer. Accept only if you started it there: you'll compare emoji
                  on both.
                </p>
                <div class="dialog-buttons">
                  <button class="button quiet" onClick={close}>
                    Decline
                  </button>
                  <button class="button" onClick={() => act(core.acceptDeviceVerification())}>
                    Accept
                  </button>
                </div>
              </>
            )}
          </Match>
          <Match when={props.state.type === "waiting"}>
            <h2>Verify with another device</h2>
            <p>Open omnia on your phone (or another verified session) and accept the request there.</p>
            <div class="dialog-buttons">
              <button class="button quiet" onClick={close}>
                Cancel
              </button>
            </div>
          </Match>
          <Match when={props.state.type === "starting"}>
            <h2>Verify with another device</h2>
            <p>Getting the emoji…</p>
            <div class="dialog-buttons">
              <button class="button quiet" onClick={close}>
                Cancel
              </button>
            </div>
          </Match>
          <Match when={props.state.type === "emojis" && props.state}>
            {(s) => (
              <>
                <h2>Compare the emoji</h2>
                <p>Check that the other session shows these, in this order.</p>
                <div class="verify-emojis">
                  <For each={s().emojis}>
                    {([emoji, name]) => (
                      <div class="verify-emoji">
                        <span class="verify-symbol">{emoji}</span>
                        <span class="verify-name">{name}</span>
                      </div>
                    )}
                  </For>
                </div>
                <div class="dialog-buttons">
                  <button class="button quiet" onClick={() => act(core.confirmEmojis(false))}>
                    They don't match
                  </button>
                  <button class="button" onClick={() => act(core.confirmEmojis(true))}>
                    They match
                  </button>
                </div>
              </>
            )}
          </Match>
          <Match when={props.state.type === "confirmed"}>
            <h2>Compare the emoji</h2>
            <p>Waiting for the other session to confirm…</p>
          </Match>
          <Match when={props.state.type === "done"}>
            <h2>Verified</h2>
            <p>This computer is verified. Your encrypted messages will read here.</p>
            <div class="dialog-buttons">
              <button class="button" onClick={close}>
                Done
              </button>
            </div>
          </Match>
          <Match when={props.state.type === "cancelled" && props.state}>
            {(s) => (
              <>
                <h2>Not verified</h2>
                <p>{s().reason}</p>
                <div class="dialog-buttons">
                  <button class="button" onClick={close}>
                    Close
                  </button>
                </div>
              </>
            )}
          </Match>
        </Switch>
      </div>
    </div>
  );
}
