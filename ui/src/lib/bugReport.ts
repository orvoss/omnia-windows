// "Report a problem": the dialog's state, opened from the menu, Settings, the sign-in screen, or after a crash.

import { createSignal } from "solid-js";

/** The open report: `crash` is the last run's crash details when it reports one. */
export type ReportState = { crash: string | null };

const [report, setReport] = createSignal<ReportState | null>(null);
export { report };

export function openBugReport(crash: string | null = null) {
  setReport({ crash });
}

export function closeBugReport() {
  setReport(null);
}

/** The first line of a crash (the panic's message and place), for the offer to report it. */
export function crashSummary(details: string): string {
  const first = details.split("\n").find((l) => l.trim()) ?? "";
  return first.length > 200 ? `${first.slice(0, 199)}…` : first;
}
