// Generates src/lib/emojiData.json, the emoji picker's data, from `emojibase-data` (MIT; names and keywords from
// Unicode's CLDR). Run it after updating that package: `node scripts/gen-emoji.mjs`.
//
// Shape: { groups: [{ name, icon, items: [[emoji, name, keywords, skins?]] }] }, in Unicode's order. `keywords` is
// the tags joined with spaces; `skins` are the five skin tones (light to dark) of an emoji that has them.
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const data = JSON.parse(readFileSync(require.resolve("emojibase-data/en/data.json"), "utf8"));
const messages = JSON.parse(readFileSync(require.resolve("emojibase-data/en/messages.json"), "utf8"));

// The bundled Noto Color Emoji covers the emoji up to this Unicode version.
const MAX_VERSION = 17;

const names = {
  "smileys-emotion": ["Smileys & emotion", "😀"],
  "people-body": ["People & body", "👋"],
  "animals-nature": ["Animals & nature", "🐻"],
  "food-drink": ["Food & drink", "🍔"],
  "travel-places": ["Travel & places", "🚗"],
  activities: ["Activities", "⚽"],
  objects: ["Objects", "💡"],
  symbols: ["Symbols", "❤️"],
  flags: ["Flags", "🏁"],
};

const groups = messages.groups
  .filter((g) => names[g.key])
  .sort((a, b) => a.order - b.order)
  .map((g) => ({ order: g.order, name: names[g.key][0], icon: names[g.key][1], items: [] }));
const byOrder = new Map(groups.map((g) => [g.order, g]));

const uniform = (skin) => (Array.isArray(skin.tone) ? skin.tone.every((t) => t === skin.tone[0]) : true);
for (const e of data.filter((e) => e.group !== undefined && e.version <= MAX_VERSION).sort((a, b) => a.order - b.order)) {
  const group = byOrder.get(e.group);
  if (!group) continue;
  const item = [e.emoji, e.label, (e.tags ?? []).join(" ")];
  const skins = (e.skins ?? []).filter((s) => s.version <= MAX_VERSION && uniform(s));
  const byTone = [1, 2, 3, 4, 5].map((t) => skins.find((s) => (Array.isArray(s.tone) ? s.tone[0] : s.tone) === t)?.emoji);
  if (byTone.every(Boolean)) item.push(byTone);
  group.items.push(item);
}

writeFileSync(
  new URL("../src/lib/emojiData.json", import.meta.url),
  JSON.stringify({ groups: groups.map(({ name, icon, items }) => ({ name, icon, items })) }),
);
console.log(groups.map((g) => `${g.name}: ${g.items.length}`).join("\n"));
