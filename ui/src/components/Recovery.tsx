import { onEscape } from "../lib/overlays";
import { Show, createSignal } from "solid-js";
import { core, errorText } from "../lib/core";
import "./Recovery.css";

/** Asks for the recovery key, which unlocks the key backup so encrypted messages read. */
export function Recovery(props: { onClose: () => void }) {
  const [key, setKey] = createSignal("");
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    try {
      await core.recover(key());
      props.onClose();
    } catch (err) {
      setError(errorText(err));
    } finally {
      setBusy(false);
    }
  }

  async function verifyWithDevice() {
    setError(null);
    try {
      await core.startDeviceVerification();
      props.onClose();
    } catch (err) {
      setError(errorText(err));
    }
  }

  return (
    <div class="dialog-backdrop" onClick={(e) => e.target === e.currentTarget && props.onClose()}>
      <form class="dialog" onSubmit={submit} onKeyDown={onEscape(props.onClose)}>
        <h2>Recovery key</h2>
        <p>Enter the recovery key you saved when you set up omnia. It lets this computer read your encrypted messages. omnia remembers it on this computer until you sign out.</p>
        <input
          class="field"
          autofocus
          spellcheck={false}
          autocomplete="off"
          placeholder="EsT1 2345 …"
          value={key()}
          onInput={(e) => setKey(e.currentTarget.value)}
        />
        <Show when={error()}>
          <p class="error">{error()}</p>
        </Show>
        <div class="dialog-buttons">
          <button type="button" class="button quiet recovery-other" onClick={verifyWithDevice}>
            Use another device instead
          </button>
          <button type="button" class="button quiet" onClick={props.onClose}>
            Cancel
          </button>
          <button class="button" type="submit" disabled={busy() || !key().trim()}>
            {busy() ? "Checking…" : "Continue"}
          </button>
        </div>
      </form>
    </div>
  );
}
