import { describe, expect, it } from "vitest";
import { HEADER_PANELS } from "../lib/headerPanels";
import { chatMenuItems } from "../lib/headerMenu";
import { moreItems } from "./Rail";

const labels = (items: { kind: string; label?: string }[]) => items.filter((i) => i.kind === "item").map((i) => i.label);

describe("what leaves the rail and the chat's header is still in a menu", () => {
  it("lists the views that aren't on the rail in More, but not Hidden", () => {
    expect(labels(moreItems())).toEqual(["Send later", "Requests", "Low priority", "Codes", "People", "Show names"]);
  });

  it("has every button a narrow chat hides in the chat's menu", () => {
    const menu = labels(chatMenuItems({ roomId: "!a:x", name: "A", isDm: true }));
    for (const panel of HEADER_PANELS.filter((p) => p.wideOnly)) expect(menu).toContain(panel.label);
    expect(menu).toContain("Top messages");
  });
});
