import { Show } from "solid-js";
import { askForGeminiKeyDialog, showError } from "../lib/overlays";
import { session } from "../lib/session";
import {
  barShows,
  changeTranslation,
  chatTranslation,
  isRoomTranslated,
  languageName,
  outgoingLanguage,
  toggleChatTranslation,
  translationInfo,
} from "../lib/translation";
import { Icon } from "./Icon";
import "./TranslateBar.css";

/** Asks for the Gemini key (Google AI Studio's free tier); an empty one removes it. */
export function askForGeminiKey() {
  askForGeminiKeyDialog({
    hasKey: translationInfo()?.hasGeminiKey ?? false,
    // The core cleans a pasted key (spaces, line breaks, quotes); an empty one removes it.
    onSave: (key) => changeTranslation({ type: "geminiKey", key: key.trim() || null }).catch(showError),
  });
}

/**
 * The bar at the top of a chat (the phone's `OmniaTranslateBar`): "Translate to English" while only offered (a card
 * floating over the chat, like Telegram's, when its messages are in another language), "Show original" with how far
 * it got once on, and "Translate my messages into …".
 */
export function TranslateBar() {
  const room = () => session.openRoomId();
  const on = () => isRoomTranslated(room());
  const outgoing = () => outgoingLanguage(room());
  const target = () => translationInfo()?.targetLanguage ?? "en";
  const offer = () => !on() && outgoing() === null;

  const detail = () => {
    const s = chatTranslation;
    if (on() && s.problem && s.translated < s.asked) return `Couldn't translate: ${s.problem}`;
    if (on() && s.asked > 0 && s.translated === 0) return `None of ${s.asked} came back translated yet`;
    if (on() && s.asked > 0) return `${s.translated} of ${s.asked} translated ${s.engine === "gemini" ? "by Gemini" : "by Telegram"}`;
    if (s.chatLanguage) return `This chat is in ${languageName(s.chatLanguage)}`;
    return null;
  };

  function toggleOutgoing() {
    const r = room();
    if (!r) return;
    const language = outgoing() ? null : chatTranslation.chatLanguage;
    changeTranslation({ type: "outgoing", room: r, language }).catch(showError);
  }

  return (
    <Show when={barShows(room())}>
      <div class="translate-bar" classList={{ offer: offer() }}>
        <Icon name="translate" size={20} />
        <div class="translate-bar-text">
          <button class="translate-bar-main" onClick={() => room() && toggleChatTranslation(room()!).catch(showError)}>
            {on() ? "Show original" : `Translate to ${languageName(target())}`}
          </button>
          <Show when={detail()}>
            <span class="translate-bar-detail">{detail()}</span>
          </Show>
          <Show when={(on() || outgoing()) && chatTranslation.chatLanguage}>
            <label class="translate-bar-outgoing">
              <input type="checkbox" checked={outgoing() !== null} onChange={toggleOutgoing} />
              Translate my messages into {languageName(chatTranslation.chatLanguage)}
            </label>
          </Show>
        </div>
        <button class="icon-button" aria-label="Gemini key" title="Gemini key" onClick={askForGeminiKey}>
          <Icon name="settings" size={18} />
        </button>
        <button
          class="icon-button"
          aria-label="Hide"
          title="Hide"
          onClick={() => room() && changeTranslation({ type: "dismissOffer", room: room()! }).catch(showError)}
        >
          ✕
        </button>
      </div>
    </Show>
  );
}
