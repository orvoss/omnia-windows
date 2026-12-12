// The text length warning: port of omnia-android's OmniaTextLengthWarning.

/** How long a message is as the core counts it (characters of the trimmed text, not UTF-16 units). */
export function textLength(text: string): number {
  return [...text.trim()].length;
}

/** "12 characters over the limit for WhatsApp" once `text` is longer than the network's `max`; null before. */
export function lengthWarning(text: string, max: number | null | undefined, networkName: string | null | undefined): string | null {
  if (!max) return null;
  const over = textLength(text) - max;
  if (over <= 0) return null;
  return `${over.toLocaleString("en")} ${over === 1 ? "character" : "characters"} over the limit for ${networkName ?? "this network"}`;
}
