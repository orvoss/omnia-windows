import { describe, expect, it } from "vitest";
import type { BridgeContact } from "./core";
import { canMessage, contactDetail, contactName, dmIdentifier, fieldHint, typedRowLabel } from "./newChat";

const contact = (over: Partial<BridgeContact> = {}): BridgeContact => ({
  id: null,
  name: null,
  avatarUrl: null,
  identifiers: [],
  mxid: null,
  dmRoomMxid: null,
  ...over,
});

describe("new chat on a network", () => {
  it("messages someone by their first identifier, else their id", () => {
    expect(dmIdentifier(contact({ id: "7", identifiers: ["", "tel:+61400", "ann"] }))).toBe("tel:+61400");
    expect(dmIdentifier(contact({ id: "7" }))).toBe("7");
    expect(dmIdentifier(contact())).toBeNull();
  });

  it("shows the bridge's name, else an identifier, with the number under a name", () => {
    expect(contactName(contact({ name: "Ann", identifiers: ["+61400"] }))).toBe("Ann");
    expect(contactDetail(contact({ name: "Ann", identifiers: ["+61400"] }))).toBe("+61400");
    expect(contactName(contact({ id: "7" }))).toBe("7");
    expect(contactDetail(contact({ id: "7" }))).toBeNull();
  });

  it("can message someone with a chat or an identifier", () => {
    expect(canMessage(contact({ dmRoomMxid: "!r:s" }))).toBe(true);
    expect(canMessage(contact({ identifiers: ["b"] }))).toBe(true);
    expect(canMessage(contact({ name: "Nobody" }))).toBe(false);
  });

  it("hints a number on phone networks and a username on the rest", () => {
    expect(fieldHint({ network: "whatsapp", phone: true })).toBe("Phone number, with country code");
    expect(fieldHint({ network: "telegram", phone: false })).toBe("Username or name");
    expect(typedRowLabel(" +61 400 ")).toBe("Message +61 400");
  });
});
