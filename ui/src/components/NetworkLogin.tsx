import { onEscape } from "../lib/overlays";
import { For, Match, Show, Switch, createResource, createSignal, onCleanup } from "solid-js";
import { core, onLoginWebEvent } from "../lib/core";
import { NETWORKS } from "../lib/networks";
import {
  cancelGoogleSignIn,
  closeLogin,
  googleSignIn,
  handleWebEvent,
  login,
  openWeb,
  sendLoginEvent,
  useBotInstead,
  web,
  webDone,
  type InputField,
  type LoginContent,
} from "../lib/networkLogin";
import { NetworkBadge } from "./NetworkBadge";
import "./Recovery.css"; // the dialog's look
import "./NetworkLogin.css";

/** The login window for a network (the phone's `OmniaNetworkLoginWindow`), driven by the core's login steps. */
export function NetworkLogin() {
  const listening = onLoginWebEvent(handleWebEvent);
  onCleanup(() => void listening.then((unlisten) => unlisten()));
  return (
    <>
      <GoogleSignIn />
      <Show when={login()}>
        {(open) => {
          const name = () => NETWORKS[open().network].name;
          const content = () => open().content;
          const onKeyDown = onEscape(closeLogin);
          return (
            <div class="dialog-backdrop" onMouseDown={(e) => e.target === e.currentTarget && closeLogin()}>
              <div class="dialog network-login" role="dialog" aria-label={`Log in to ${name()}`} onKeyDown={onKeyDown}>
                <div class="network-login-title">
                  <NetworkBadge network={open().network} size={28} outline={false} />
                  <h2>Log in to {name()}</h2>
                </div>
                <LoginBody content={content()} name={name()} />
              </div>
            </div>
          );
        }}
      </Show>
    </>
  );
}

/** Google Messages' Google sign-in, while its window is open (the phone's `OmniaGoogleSignInDialog`). */
function GoogleSignIn() {
  return (
    <Show when={googleSignIn()}>
      <div class="dialog-backdrop">
        <div class="dialog network-login" role="dialog" aria-label="Sign in to Google Messages" onKeyDown={onEscape(cancelGoogleSignIn)}>
          <div class="network-login-title">
            <NetworkBadge network="gmessages" size={28} outline={false} />
            <h2>Sign in to Google Messages</h2>
          </div>
          <p>
            Sign in, in the window that opened, with the Google account your Messages app uses. omnia then sends the sign-in to the
            Google Messages bridge; tap the matching emoji in Messages when it asks.
          </p>
          <div class="network-login-waiting">
            <span class="spinner small" /> Waiting for you to sign in…
          </div>
          <div class="dialog-buttons">
            <button class="button quiet" autofocus onClick={cancelGoogleSignIn}>
              Cancel
            </button>
          </div>
        </div>
      </div>
    </Show>
  );
}

/** A login step on the network's website: its window, Done once it has all it needs, and opening it again. */
function WebStep(props: { name: string; submitting: boolean; error: string | null; hidden: boolean; kind: "cookies" | "browser" | "discord"; opening?: boolean }) {
  const open = () => web()?.kind === props.kind && web()!.open;
  const ready = () => props.kind === "cookies" && web()?.kind === "cookies" && web()!.ready;
  return (
    <>
      <Show
        when={!props.hidden && !props.submitting && !props.opening}
        fallback={
          <div class="network-login-wait">
            <span class="spinner" />
          </div>
        }
      >
        <p>
          {props.kind === "discord"
            ? "Log in to Discord in the window that opened. omnia takes your login from Discord's own requests."
            : props.kind === "browser"
              ? `You're signing in to ${props.name} in a browser on your omnia server, the machine your messages come through. Nothing is kept on this computer. The login carries on by itself once you're signed in.`
              : `Sign in to ${props.name} in the window that opened. omnia takes what it needs from the page; nothing is kept in the app.`}
        </p>
        <Show when={!open()}>
          <p class="network-login-hint">The sign-in window is closed.</p>
        </Show>
      </Show>
      <Show when={props.error}>
        <p class="error" role="alert">
          {props.error}
        </p>
      </Show>
      <div class="dialog-buttons">
        <button class="button quiet" onClick={useBotInstead}>
          Use the bot chat instead
        </button>
        <button class="button quiet" onClick={closeLogin}>
          Cancel
        </button>
        <Show when={!props.submitting}>
          <Show
            when={ready()}
            fallback={
              <button class="button" disabled={open()} onClick={() => openWeb(props.kind)}>
                {open() ? "Waiting…" : "Open the sign-in window"}
              </button>
            }
          >
            <button class="button" onClick={webDone}>
              Done
            </button>
          </Show>
        </Show>
      </div>
    </>
  );
}

function LoginBody(props: { content: LoginContent; name: string }) {
  const c = () => props.content;
  /** The content if it's of `kind` (narrowed), for `<Match>`. */
  const is = <K extends LoginContent["kind"]>(kind: K) => (c().kind === kind ? (c() as Extract<LoginContent, { kind: K }>) : false);
  return (
    <Switch>
      <Match when={c().kind === "loading"}>
        <div class="network-login-wait">
          <span class="spinner" />
        </div>
        <Buttons close="Cancel" />
      </Match>
      <Match when={is("flows")}>{(flows) => <Flows flows={flows()} />}</Match>
      <Match when={is("input")}>{(input) => <InputForm input={input()} />}</Match>
      <Match when={is("display")}>{(display) => <Display display={display()} name={props.name} />}</Match>
      <Match when={is("cookies")}>
        {(cookies) => (
          <WebStep
            kind={cookies().viaServer ? "browser" : "cookies"}
            name={props.name}
            submitting={cookies().submitting}
            error={cookies().error}
            hidden={cookies().step.hidden}
            opening={cookies().viaServer && !cookies().viewUrl}
          />
        )}
      </Match>
      <Match when={is("discordWeb")}>
        {(discord) => <WebStep kind="discord" name={props.name} submitting={discord().submitting} error={null} hidden={false} />}
      </Match>
      <Match when={is("complete")}>
        {(done) => (
          <>
            <h3 class="network-login-done">Logged in to {props.name}</h3>
            <p>{done().instructions || `omnia can now bring in your ${props.name} chats.`}</p>
            <div class="dialog-buttons">
              <button class="button" autofocus onClick={closeLogin}>
                Done
              </button>
            </div>
          </>
        )}
      </Match>
      <Match when={is("error")}>
        {(error) => (
          <>
            <h3 class="network-login-error">Couldn't log in</h3>
            <p>{error().unsupported ? "This login needs something the app can't do yet." : error().message || "Something went wrong."}</p>
            <div class="dialog-buttons">
              <button class="button quiet" onClick={useBotInstead}>
                Use the bot chat instead
              </button>
              <Show when={!error().unsupported}>
                <button class="button" onClick={() => sendLoginEvent({ type: "tryAgain" })}>
                  Try again
                </button>
              </Show>
            </div>
          </>
        )}
      </Match>
      <Match when={c().kind === "discordChoice"}>
        <p>Discord logs in with your account's token: log in on Discord's website and omnia takes it, or paste it.</p>
        <div class="dialog-buttons">
          <button class="button quiet" onClick={useBotInstead}>
            Use the bot chat instead
          </button>
          <button class="button quiet" onClick={() => sendLoginEvent({ type: "discordPaste" })}>
            Paste a token
          </button>
          <button class="button" autofocus onClick={() => sendLoginEvent({ type: "discordWeb" })}>
            Log in on Discord
          </button>
        </div>
      </Match>
      <Match when={is("discordToken")}>{(token) => <DiscordToken content={token()} />}</Match>
    </Switch>
  );
}

function Buttons(props: { close: string; bot?: boolean }) {
  return (
    <div class="dialog-buttons">
      <Show when={props.bot}>
        <button class="button quiet" onClick={useBotInstead}>
          Use the bot chat instead
        </button>
      </Show>
      <button class="button quiet" onClick={closeLogin}>
        {props.close}
      </button>
    </div>
  );
}

function Flows(props: { flows: Extract<LoginContent, { kind: "flows" }> }) {
  const [picked, setPicked] = createSignal(props.flows.recommended ?? props.flows.flows[0]?.id ?? "");
  return (
    <form
      class="network-login-form"
      onSubmit={(e) => {
        e.preventDefault();
        if (picked()) sendLoginEvent({ type: "selectFlow", flowId: picked() });
      }}
    >
      <p>How do you want to log in?</p>
      <div class="network-login-flows">
        <For each={props.flows.flows}>
          {(flow) => (
            <label class="network-login-flow" classList={{ picked: picked() === flow.id }}>
              <input type="radio" name="flow" checked={picked() === flow.id} onChange={() => setPicked(flow.id)} />
              <span>
                <span class="network-login-flow-name">
                  {flow.name}
                  <Show when={flow.id === props.flows.recommended}>
                    <span class="network-login-recommended">Recommended</span>
                  </Show>
                </span>
                <Show when={flow.description}>
                  <span class="network-login-flow-description">{flow.description}</span>
                </Show>
              </span>
            </label>
          )}
        </For>
      </div>
      <div class="dialog-buttons">
        <button type="button" class="button quiet" onClick={closeLogin}>
          Cancel
        </button>
        <button class="button" type="submit" disabled={!picked()}>
          Continue
        </button>
      </div>
    </form>
  );
}

const INPUT_TYPES: Partial<Record<InputField["type"], string>> = {
  password: "password",
  phoneNumber: "tel",
  email: "email",
  url: "url",
};

/** Why a field's value can't be sent, or null. */
export function fieldProblem(field: InputField, value: string): string | null {
  if (!value.trim()) return field.optional ? null : "Required";
  if (field.pattern) {
    try {
      if (!new RegExp(field.pattern).test(value)) return "That doesn't look right";
    } catch {
      // A pattern JavaScript can't read is left to the bridge.
    }
  }
  return null;
}

function InputForm(props: { input: Extract<LoginContent, { kind: "input" }> }) {
  const step = () => props.input.step;
  const [values, setValues] = createSignal<Record<string, string>>(Object.fromEntries(step().fields.map((f) => [f.id, f.defaultValue])));
  const [shown, setShown] = createSignal(false);
  const problems = () => Object.fromEntries(step().fields.map((f) => [f.id, fieldProblem(f, values()[f.id] ?? "")]));
  const set = (id: string, value: string) => setValues({ ...values(), [id]: value });
  return (
    <form
      class="network-login-form"
      onSubmit={(e) => {
        e.preventDefault();
        setShown(true);
        if (Object.values(problems()).some(Boolean) || props.input.submitting) return;
        sendLoginEvent({ type: "submitInput", values: values() });
      }}
    >
      <Show when={step().instructions}>
        <p class="selectable">{step().instructions}</p>
      </Show>
      <For each={step().fields}>
        {(field, i) => (
          <label class="network-login-field">
            <span>{field.name}</span>
            <Show
              when={field.type === "select"}
              fallback={
                <input
                  class="field"
                  type={INPUT_TYPES[field.type] ?? "text"}
                  inputMode={field.type === "twoFactorCode" || field.type === "captchaCode" ? "numeric" : undefined}
                  autocomplete={field.type === "password" ? "current-password" : field.type === "twoFactorCode" ? "one-time-code" : "off"}
                  spellcheck={false}
                  autofocus={i() === 0}
                  value={values()[field.id] ?? ""}
                  onInput={(e) => set(field.id, e.currentTarget.value)}
                />
              }
            >
              <select class="field" value={values()[field.id] ?? ""} onChange={(e) => set(field.id, e.currentTarget.value)}>
                <For each={field.options}>{(option) => <option value={option}>{option}</option>}</For>
              </select>
            </Show>
            <Show when={shown() && problems()[field.id]} fallback={<Show when={field.description}><small>{field.description}</small></Show>}>
              <small class="error">{problems()[field.id]}</small>
            </Show>
          </label>
        )}
      </For>
      <Show when={props.input.error}>
        <p class="error" role="alert">
          {props.input.error}
        </p>
      </Show>
      <div class="dialog-buttons">
        <button type="button" class="button quiet" onClick={closeLogin}>
          Cancel
        </button>
        <button class="button" type="submit" disabled={props.input.submitting}>
          {props.input.submitting ? "Sending…" : "Continue"}
        </button>
      </div>
    </form>
  );
}

function Display(props: { display: Extract<LoginContent, { kind: "display" }>; name: string }) {
  const step = () => props.display.step;
  const [qr] = createResource(
    () => (step().kind === "qr" ? step().data : null),
    (data) => core.qrSvg(data),
  );
  const [copied, setCopied] = createSignal(false);
  async function copy() {
    await navigator.clipboard.writeText(step().data);
    setCopied(true);
  }
  return (
    <>
      <Show when={step().instructions}>
        <p class="selectable">{step().instructions}</p>
      </Show>
      <Switch>
        <Match when={step().kind === "qr"}>
          <div class="network-login-qr" innerHTML={qr() ?? ""} aria-label="QR code" />
          <p class="network-login-hint">Scan this with the {props.name} app on your phone.</p>
        </Match>
        <Match when={step().kind === "emoji"}>
          <div class="network-login-emoji">{step().data}</div>
        </Match>
        <Match when={step().kind === "code"}>
          <div class="network-login-code selectable">{step().data}</div>
          <button class="button quiet" onClick={copy}>
            {copied() ? "Copied" : "Copy"}
          </button>
        </Match>
      </Switch>
      <div class="network-login-waiting">
        <span class="spinner small" /> Waiting…
      </div>
      <div class="dialog-buttons">
        <Show
          when={step().canCancel}
          fallback={
            <button class="button quiet" onClick={closeLogin}>
              Cancel
            </button>
          }
        >
          <button class="button quiet" disabled={props.display.cancelling} onClick={() => sendLoginEvent({ type: "cancelDisplay" })}>
            Back
          </button>
        </Show>
      </div>
    </>
  );
}

function DiscordToken(props: { content: Extract<LoginContent, { kind: "discordToken" }> }) {
  const [token, setToken] = createSignal("");
  return (
    <form
      class="network-login-form"
      onSubmit={(e) => {
        e.preventDefault();
        if (token().trim() && !props.content.submitting) sendLoginEvent({ type: "discordToken", token: token() });
      }}
    >
      <label class="network-login-field">
        <span>Discord token</span>
        <input class="field" type="password" autofocus spellcheck={false} value={token()} onInput={(e) => setToken(e.currentTarget.value)} />
        <small>Paste your Discord account token.</small>
      </label>
      <Show when={props.content.error}>
        <p class="error" role="alert">
          {props.content.error}
        </p>
      </Show>
      <div class="dialog-buttons">
        <button type="button" class="button quiet" onClick={closeLogin}>
          Cancel
        </button>
        <button class="button" type="submit" disabled={!token().trim() || props.content.submitting}>
          {props.content.submitting ? "Logging in…" : "Log in"}
        </button>
      </div>
    </form>
  );
}
