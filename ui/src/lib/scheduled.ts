// The scheduled (send later) messages of every chat, as the core last sent them (`sendLater` events).

import { createSignal } from "solid-js";
import type { ScheduledMessage } from "./sendLater";

const [scheduled, setScheduled] = createSignal<ScheduledMessage[]>([]);

export { scheduled, setScheduled };
