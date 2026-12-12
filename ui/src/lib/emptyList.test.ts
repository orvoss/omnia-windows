import { describe, expect, it } from "vitest";
import type { View } from "./core";
import { emptyListText } from "./emptyList";

describe("empty lists", () => {
  it("explain how chats get to every view but the inbox", () => {
    const views: View[] = ["archive", "reminders", "sendLater", "requests", "lowPriority", "hidden", "codes"];
    for (const view of views) {
      const text = emptyListText(view, false);
      expect(text?.title, view).toBeTruthy();
      expect(text?.hint, view).toMatch(/\.$/);
    }
    expect(emptyListText("inbox", false)).toBeNull();
  });

  it("have their own text inside a folder", () => {
    expect(emptyListText("inbox", true)?.title).toBe("This folder is empty");
    expect(emptyListText("archive", true)?.title).toBe("This folder is empty");
  });
});
