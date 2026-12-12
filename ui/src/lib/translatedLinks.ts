// A translated message keeps its links (the phone's `omniaLinksIn` and `omniaLinkedTranslation`): URLs in the
// translation are linked, an original link whose label survives the translation is linked there, and the rest are
// listed under it.

import { linkify } from "./messages";

export type OriginalLink = { url: string; text: string };

/** One piece of a translation: plain text, or text linking to `url`. */
export type TranslationPart = { text: string; url?: string };

/** The links of a message (or caption): its formatted text's, else the URLs in its plain text. */
export function linksIn(html: string | null | undefined, plain: string): OriginalLink[] {
  const found: OriginalLink[] = [];
  if (html) {
    const doc = new DOMParser().parseFromString(html, "text/html");
    doc.querySelectorAll("a[href]").forEach((a) => found.push({ url: a.getAttribute("href") ?? "", text: a.textContent ?? "" }));
  } else {
    for (const part of linkify(plain)) if (part.url) found.push({ url: part.url, text: part.text });
  }
  const seen = new Set<string>();
  return found.filter((link) => link.url !== "" && !seen.has(link.url) && !!seen.add(link.url));
}

/**
 * The translation with links, and the original's links it couldn't place (a hidden link whose label was translated).
 */
export function linkedTranslation(translation: string, links: readonly OriginalLink[]): { parts: TranslationPart[]; leftover: OriginalLink[] } {
  const placed: { start: number; end: number; url: string }[] = [];
  let at = 0;
  for (const part of linkify(translation)) {
    if (part.url) placed.push({ start: at, end: at + part.text.length, url: part.url });
    at += part.text.length;
  }
  const leftover: OriginalLink[] = [];
  const lower = translation.toLowerCase();
  for (const link of links) {
    if (translation.includes(link.url) || placed.some((p) => p.url === link.url)) continue;
    const label = link.text.trim();
    const wanted = label.toLowerCase();
    const overlaps = (start: number) => placed.some((p) => start < p.end && start + label.length > p.start);
    let found = label.length >= 2 ? lower.indexOf(wanted) : -1;
    while (found >= 0 && overlaps(found)) found = lower.indexOf(wanted, found + 1);
    if (found >= 0) placed.push({ start: found, end: found + label.length, url: link.url });
    else leftover.push(link);
  }
  placed.sort((a, b) => a.start - b.start);
  const parts: TranslationPart[] = [];
  let last = 0;
  for (const p of placed) {
    if (p.start > last) parts.push({ text: translation.slice(last, p.start) });
    parts.push({ text: translation.slice(p.start, p.end), url: p.url });
    last = p.end;
  }
  if (last < translation.length) parts.push({ text: translation.slice(last) });
  return { parts, leftover };
}

/** What a leftover link is listed as: its label, or the URL when it has none (or the label is the URL). */
export function leftoverLabel(link: OriginalLink): string {
  const label = link.text.trim();
  return label !== "" && label !== link.url ? label : link.url;
}
