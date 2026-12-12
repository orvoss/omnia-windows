// Send later, the pure parts: the quick times (the phone's `OmniaQuickTimes`) and how a chat's scheduled messages are
// listed. The dialog and the list are in components/SendLater.tsx.

/** A message waiting to be sent (core/src/omnia/send_later.rs `Scheduled`). Without a `delayId` the app sends it. */
export type ScheduledMessage = {
  id: string;
  roomId: string;
  body: string;
  /** When it is sent, ms since the epoch. */
  at: number;
  replyTo: string | null;
  delayId: string | null;
};

export type QuickTime = { label: string; at: number };

/** The times the dialog offers: in 1 hour, in 3 hours, tomorrow at 9:00 and next Monday at 9:00. */
export function quickTimes(now: number): QuickTime[] {
  const hour = 60 * 60 * 1000;
  const start = new Date(now);
  const nineOn = (daysAhead: number) => new Date(start.getFullYear(), start.getMonth(), start.getDate() + daysAhead, 9, 0, 0, 0).getTime();
  // Monday is 1; never today, so a Monday gets the next one.
  const untilMonday = ((1 - start.getDay() + 7) % 7) || 7;
  return [
    { label: "In 1 hour", at: now + hour },
    { label: "In 3 hours", at: now + 3 * hour },
    { label: "Tomorrow at 9:00", at: nineOn(1) },
    { label: "Next Monday at 9:00", at: nineOn(untilMonday) },
  ];
}

/** The scheduled messages of the chat made of `roomIds` (a merged chat has several), soonest first. */
export function scheduledFor(all: readonly ScheduledMessage[], roomIds: readonly string[]): ScheduledMessage[] {
  return all.filter((m) => roomIds.includes(m.roomId)).sort((a, b) => a.at - b.at);
}

/** "1 scheduled message" / "3 scheduled messages". */
export function scheduledCountText(count: number): string {
  return `${count} scheduled ${count === 1 ? "message" : "messages"}`;
}

/** Whether the app has to be running to send any of these (the server doesn't hold them). */
export function needsThisPc(messages: readonly ScheduledMessage[]): boolean {
  return messages.some((m) => m.delayId === null);
}

/** When a scheduled message goes: "Today, 3:30 pm", "Tomorrow, 9:00 am", else the date and the clock. */
export function scheduledTime(ms: number, now = Date.now()): string {
  const clock = new Date(ms).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const day = (t: number) => {
    const d = new Date(t);
    return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  };
  const days = Math.round((day(ms) - day(now)) / (24 * 60 * 60 * 1000));
  if (days === 0) return `Today, ${clock}`;
  if (days === 1) return `Tomorrow, ${clock}`;
  const date = new Date(ms).toLocaleDateString([], { weekday: "short", day: "numeric", month: "short", year: new Date(ms).getFullYear() === new Date(now).getFullYear() ? undefined : "numeric" });
  return `${date}, ${clock}`;
}
