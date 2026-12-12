/// <reference types="vitest/config" />
import { defineConfig, type Plugin } from "vite";
import solid from "vite-plugin-solid";

/**
 * Whether the build ships its own Noto Color Emoji (theme/emoji-font.css's 11 woff2 slices, about 2 MB). The Tauri CLI sets
 * TAURI_ENV_PLATFORM (linux, windows, darwin) for the frontend build, from the target when cross-building too. Windows and
 * macOS have a colour emoji font of their own, so only Linux (and a build outside Tauri, where the platform is unknown)
 * bundles it. OMNIA_BUNDLE_EMOJI_FONT=1 or 0 overrides.
 */
// (No @types/node here: the config only needs the environment.)
declare const process: { env: Record<string, string | undefined> };

export function bundlesEmojiFont(env: Record<string, string | undefined> = process.env): boolean {
  const forced = env.OMNIA_BUNDLE_EMOJI_FONT;
  if (forced === "1" || forced === "0") return forced === "1";
  const platform = (env.TAURI_ENV_PLATFORM ?? "").toLowerCase();
  return platform !== "windows" && platform !== "darwin" && platform !== "macos";
}

/**
 * Without the bundled font, keep emoji-font.css's slices (their unicode-ranges say which characters the emoji font takes,
 * so text digits, #, * and symbols keep the text font) but point them at the system's own colour emoji font through local():
 * no .woff2 file is emitted or requested. Where the engine has no COLRv1 (WKWebView), the file's @supports gate skips them
 * and the font stack falls back to Apple Color Emoji as before.
 */
function nativeEmojiFont(): Plugin {
  return {
    name: "omnia-native-emoji-font",
    enforce: "pre",
    transform(code, id) {
      if (bundlesEmojiFont() || !/theme[\\/]emoji-font\.css(\?|$)/.test(id)) return null;
      const out = code.replace(/src:\s*url\([^)]*\.woff2\)\s*format\("woff2"\);/g, 'src: local("Segoe UI Emoji"), local("Apple Color Emoji");');
      if (/\.woff2/.test(out.replace(/\/\*[\s\S]*?\*\//g, ""))) throw new Error("emoji-font.css still refers to a woff2 file");
      return { code: out, map: null };
    },
  };
}

// Tauri serves the dev build from this fixed port (app/tauri.conf.json's devUrl).
export default defineConfig({
  plugins: [nativeEmojiFont(), solid()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/app/**", "**/core/**", "**/target/**"] } },
  build: { target: ["es2022", "chrome110", "safari16"], outDir: "dist" },
  // material-color-utilities' ES modules import each other without file extensions, which Vite resolves and Node does not.
  test: { environment: "jsdom", include: ["src/**/*.test.{ts,tsx}"], server: { deps: { inline: [/@material\/material-color-utilities/] } } },
  resolve: { conditions: ["development", "browser"] },
});
