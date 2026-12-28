import { describe, expect, it } from "vitest";
import type { NetworkHealth, ServerStatus } from "./core";
import { STALE_MS, alertText, linkHealth, overallHealth, serverHealth, serverText, stateText, statusAlerts, type StatusAlert } from "./status";

const now = 1_000_000_000;
const health = (state: NetworkHealth["state"], extra: Partial<NetworkHealth> = {}): NetworkHealth => ({
  state,
  message: null,
  account: null,
  since: 5,
  lastMessageAt: 7,
  usualGapMs: null,
  ...extra,
});
const status = (networks: ServerStatus["networks"], checkedAt: number | null = now - 1000): ServerStatus => ({ networks, checkedAt });

describe("overallHealth", () => {
  it("is good when everything logged in is connected", () => {
    expect(overallHealth(status({ whatsapp: health("connected"), signal: health("notLoggedIn") }), "running", now)).toBe("good");
  });
  it("warns about reconnecting or quiet networks", () => {
    expect(overallHealth(status({ whatsapp: health("quiet") }), "running", now)).toBe("warning");
    expect(overallHealth(status({ whatsapp: health("reconnecting") }), "running", now)).toBe("warning");
  });
  it("is a problem when a network needs the user, the report is stale or this PC is offline", () => {
    expect(overallHealth(status({ telegram: health("needsLogin") }), "running", now)).toBe("problem");
    expect(overallHealth(status({ telegram: health("bridgeDown") }), "running", now)).toBe("problem");
    expect(overallHealth(status({}, now - STALE_MS - 1), "running", now)).toBe("problem");
    expect(overallHealth(status({ whatsapp: health("connected") }), "offline", now)).toBe("problem");
  });
  it("is unknown before any status arrives", () => {
    expect(overallHealth(undefined, "running", now)).toBe("unknown");
    expect(overallHealth(status({}, null), "running", now)).toBe("unknown");
  });
});

const statusAlert = (...args: Parameters<typeof statusAlerts>): StatusAlert | null => statusAlerts(...args)[0] ?? null;

describe("statusAlerts", () => {
  it("picks the first network needing attention in omnia's order and skips dismissed ones", () => {
    const s = status({ telegram: health("needsLogin"), whatsapp: health("bridgeDown"), signal: health("connected") });
    const first = statusAlert(s, new Set())!;
    expect(first.network).toBe("whatsapp");
    expect(alertText(first)).toBe("WhatsApp isn't running on the server");
    const next = statusAlert(s, new Set([first.key]))!;
    expect(next.network).toBe("telegram");
    expect(alertText(next)).toBe("Telegram is logged out");
    expect(statusAlert(s, new Set([first.key, next.key]))).toBeNull();
  });
  it("a phone that needs the user soon is a warning with its own banner and the bridge's words", () => {
    const s = status({ whatsapp: health("phoneNeeded", { message: "Your phone hasn't been seen in over 12 days" }) });
    expect(overallHealth(s, "running", now)).toBe("warning");
    const alert = statusAlert(s, new Set())!;
    expect(alertText(alert)).toBe("WhatsApp needs your phone: open WhatsApp on it soon");
    expect(stateText(alert.health, String)).toBe("Your phone hasn't been seen in over 12 days");
    expect(stateText(health("phoneNeeded"), String)).toBe("Open it on your phone soon, or it stops working");
    expect(linkHealth("phoneNeeded")).toBe("warning");
  });
  it("brings a dismissed alert back when the state changes", () => {
    const quiet = status({ instagram: health("quiet", { lastMessageAt: 1 }) });
    const dismissed = new Set([statusAlert(quiet, new Set())!.key]);
    expect(statusAlert(quiet, dismissed)).toBeNull();
    expect(statusAlert(status({ instagram: health("quiet", { lastMessageAt: 2 }) }), dismissed)?.network).toBe("instagram");
  });
});

describe("serverText", () => {
  const time = (ms: number) => `t${ms}`;
  it("says what the server is doing", () => {
    expect(serverText(status({ whatsapp: health("connected") }), "running", now, time)).toBe("All services running");
    expect(serverText(status({ whatsapp: health("bridgeDown"), signal: health("bridgeDown") }), "running", now, time)).toBe("2 bridges not running");
    expect(serverText(status({}, 5), "running", now, time)).toBe("Not reporting since t5: the server may be down");
    expect(serverText(status({}), "offline", now, time)).toMatch(/Tailscale/);
  });
});

describe("serverHealth", () => {
  it("ignores the networks", () => {
    expect(serverHealth(status({ instagram: health("needsLogin") }), "running", now)).toBe("good");
    expect(serverHealth(status({}, now - STALE_MS - 1), "running", now)).toBe("problem");
    expect(serverHealth(undefined, "running", now)).toBe("unknown");
  });
});

describe("the order of the alerts", () => {
  it("puts a network that stopped before one that has only gone quiet", () => {
    const alerts = statusAlerts(status({ whatsapp: health("quiet"), telegram: health("needsLogin") }), new Set());
    expect(alerts.map((a) => a.network)).toEqual(["telegram", "whatsapp"]);
  });
});
