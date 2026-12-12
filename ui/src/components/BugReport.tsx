import { Show, createSignal, onMount } from "solid-js";
import { core, errorText } from "../lib/core";
import { closeBugReport, crashSummary, type ReportState } from "../lib/bugReport";
import { onEscape, showToast } from "../lib/overlays";
import { copy } from "./Message";
import "./Recovery.css"; // the dialog's look
import "./Overlays.css";

/**
 * "Report a problem": what went wrong, sent with the recent logs (unless unticked) to omnia's own server, never
 * Element's. After a crash it says what crashed and sends the details with it. Like the phone's bug report screen and
 * crash offer.
 */
export function BugReport(props: { state: ReportState }) {
  const [text, setText] = createSignal("");
  const [logs, setLogs] = createSignal(true);
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal<string | null>(null);
  let area!: HTMLTextAreaElement;
  onMount(() => area.focus());

  async function send() {
    setBusy(true);
    setError(null);
    try {
      await core.sendBugReport(text(), logs(), props.state.crash);
      closeBugReport();
      showToast("Report sent. Thanks!");
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div class="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && closeBugReport()}>
      <form
        class="dialog bug-report"
        role="dialog"
        aria-label="Report a problem"
        onKeyDown={onEscape(closeBugReport)}
        onSubmit={(e) => {
          e.preventDefault();
          send();
        }}
      >
        <h2>{props.state.crash ? "omnia closed unexpectedly" : "Report a problem"}</h2>
        <Show when={props.state.crash}>
          {(crash) => (
            <div class="bug-crash">
              <code class="selectable">{crashSummary(crash())}</code>
              <button type="button" class="button quiet" onClick={() => copy(crash())}>
                Copy details
              </button>
            </div>
          )}
        </Show>
        <p>{props.state.crash ? "Say what you were doing, if you remember, and send the details to omnia's server." : "What happened, and what did you expect? It goes to omnia's server."}</p>
        <textarea
          ref={area}
          class="field bug-text"
          rows={5}
          placeholder="Describe the problem"
          aria-label="Describe the problem"
          value={text()}
          onInput={(e) => setText(e.currentTarget.value)}
        />
        <label class="bug-logs">
          <input type="checkbox" checked={logs()} onChange={(e) => setLogs(e.currentTarget.checked)} />
          Send omnia's recent logs (they help find the cause; they hold chat names but not messages)
        </label>
        <Show when={error()}>
          <p class="error">{error()}</p>
        </Show>
        <div class="dialog-buttons">
          <button type="button" class="button quiet" onClick={closeBugReport}>
            {props.state.crash ? "Don't send" : "Cancel"}
          </button>
          <button class="button" type="submit" disabled={busy() || (!props.state.crash && !text().trim())}>
            {busy() ? "Sending…" : "Send"}
          </button>
        </div>
      </form>
    </div>
  );
}
