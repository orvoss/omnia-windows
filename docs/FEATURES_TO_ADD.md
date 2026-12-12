# Features to be added

Features left out of omnia for Windows for now, on purpose. Each says why it waits and what doing it would take. When
one is done, move it into `docs/PLAN.md` (its phase's progress) and take it off here.

## On-device translation fallback

From phase 7. The phone falls back to ML Kit's on-device models when neither Telegram's translation nor a Gemini key
is available. On the desktop, a text then stays untranslated and the translation bar says why.

- Doing it: Firefox's Bergamot models (`bergamot-translator` / `translateLocally`), run through a WASM runtime or
  natively from the core.
- Why it waits: about 20-40 MB of models per language pair, downloaded on first use, plus the runtime. Telegram and
  Gemini cover the owner's use.

## Custom title bar (Beeper's)

From phase 7. The window keeps Windows' own title bar (which follows omnia's theme, with Mica behind the rail of
views on Windows 11).

- Doing it: draw the title bar in the page (window controls, drag region), e.g. with `tauri-plugin-decorum`, which
  keeps Windows 11's snap layouts on the maximise button.
- Why it waits: it has to be tried on Windows first. Snap layouts, double-click to maximise, the resize border and
  dragging must all keep working, and none of that can be checked headlessly on Linux.
