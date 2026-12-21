import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "solid-js/web";
import { ContextMenu } from "./ContextMenu";
import { openContextMenu, overlays, type MenuItem } from "../lib/overlays";

const picked: string[] = [];
const pick = (label: string): MenuItem => ({ kind: "item", label, onSelect: () => picked.push(label) });
const items = (): MenuItem[] => [
  pick("Pin"),
  { kind: "submenu", label: "Mute", items: [pick("For 1 hour"), pick("Always")] },
  { kind: "submenu", label: "Snooze", hint: "Ctrl+Shift+S", items: [pick("In 1 hour"), { kind: "submenu", label: "More", items: [pick("Deep")] }] },
  { kind: "item", label: "Archive", onSelect: () => picked.push("Archive"), hint: "Ctrl+Shift+A" },
];

let dispose: () => void;
beforeEach(() => {
  vi.useFakeTimers();
  picked.length = 0;
  const menu = { x: 10, y: 10, items: items() };
  openContextMenu(menu);
  dispose = render(() => <ContextMenu menu={menu} />, document.body);
});
afterEach(() => {
  dispose();
  vi.useRealTimers();
  document.body.innerHTML = "";
});

const panels = () => [...document.querySelectorAll<HTMLElement>(".context-menu")];
const button = (label: string) => [...document.querySelectorAll<HTMLButtonElement>(".context-menu button")].find((b) => b.textContent?.startsWith(label))!;
const key = (k: string) => window.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true }));
const labelsIn = (panel: HTMLElement) => [...panel.querySelectorAll("button")].map((b) => b.textContent);

describe("the context menu's submenus", () => {
  it("shows hints at the right and an arrow on a submenu item", () => {
    expect(button("Archive").querySelector(".context-hint")?.textContent).toBe("Ctrl+Shift+A");
    expect(button("Snooze").querySelector(".context-arrow")).not.toBeNull();
    expect(button("Pin").querySelector(".context-arrow")).toBeNull();
  });

  it("opens on hover after a short delay, not at once", () => {
    button("Mute").dispatchEvent(new MouseEvent("mouseenter"));
    expect(panels()).toHaveLength(1);
    vi.advanceTimersByTime(300);
    expect(panels()).toHaveLength(2);
    expect(labelsIn(panels()[1])).toEqual(["For 1 hour", "Always"]);
  });

  it("closes when the pointer moves to another plain item (nothing heading for it)", () => {
    button("Mute").dispatchEvent(new MouseEvent("mouseenter"));
    vi.advanceTimersByTime(300);
    button("Pin").dispatchEvent(new MouseEvent("mouseenter"));
    expect(panels()).toHaveLength(1);
  });

  it("switches to another submenu after the delay", () => {
    button("Mute").dispatchEvent(new MouseEvent("mouseenter"));
    vi.advanceTimersByTime(300);
    button("Snooze").dispatchEvent(new MouseEvent("mouseenter"));
    vi.advanceTimersByTime(300);
    expect(labelsIn(panels()[1])).toEqual(["In 1 hour", "More"]);
  });

  it("opens with Right arrow, focusing its first item, and Left closes just it", () => {
    button("Mute").focus();
    key("ArrowRight");
    vi.advanceTimersByTime(0);
    return Promise.resolve().then(() => {
      expect(panels()).toHaveLength(2);
      expect(document.activeElement).toBe(button("For 1 hour"));
      key("ArrowLeft");
      expect(panels()).toHaveLength(1);
      expect(document.activeElement).toBe(button("Mute"));
      expect(overlays.contextMenu()).not.toBeNull();
    });
  });

  it("opens with Enter and picks an item of the submenu with Enter", async () => {
    button("Mute").focus();
    key("Enter");
    await Promise.resolve();
    key("ArrowDown");
    expect(document.activeElement).toBe(button("Always"));
    // Enter on a plain item is the browser's click.
    button("Always").click();
    expect(picked).toEqual(["Always"]);
    expect(overlays.contextMenu()).toBeNull();
  });

  it("Esc closes the submenu first, then the menu", async () => {
    button("Snooze").focus();
    key("ArrowRight");
    await Promise.resolve();
    button("More").focus();
    key("ArrowRight");
    await Promise.resolve();
    expect(panels()).toHaveLength(3);
    key("Escape");
    expect(panels()).toHaveLength(2);
    key("Escape");
    expect(panels()).toHaveLength(1);
    expect(overlays.contextMenu()).not.toBeNull();
    key("Escape");
    expect(overlays.contextMenu()).toBeNull();
  });

  it("moves with Up and Down inside the menu that has focus, going round", () => {
    expect(document.activeElement).toBe(button("Pin"));
    key("ArrowUp");
    expect(document.activeElement).toBe(button("Archive"));
    key("ArrowDown");
    expect(document.activeElement).toBe(button("Pin"));
  });

  it("Right arrow on a plain item does nothing", () => {
    button("Pin").focus();
    key("ArrowRight");
    expect(panels()).toHaveLength(1);
  });

  it("scrolls with the wheel over the menu, and closes with it anywhere else", () => {
    const wheel = (on: Element) => on.dispatchEvent(new WheelEvent("wheel", { deltaY: 100, bubbles: true }));
    wheel(button("Archive"));
    wheel(panels()[0]);
    expect(overlays.contextMenu()).not.toBeNull();
    wheel(document.querySelector(".menu-backdrop")!);
    expect(overlays.contextMenu()).toBeNull();
  });

  it("closes an open submenu when its menu scrolls", () => {
    button("Mute").click();
    expect(panels()).toHaveLength(2);
    panels()[0].dispatchEvent(new Event("scroll"));
    expect(panels()).toHaveLength(1);
    expect(overlays.contextMenu()).not.toBeNull();
  });

  it("is placed by its full size, not the size it has while opening", () => {
    dispose();
    // The opening animation's scale(0.98), which getBoundingClientRect includes and offsetHeight doesn't.
    const full = { width: 240, height: 500 };
    const spies = [
      vi.spyOn(HTMLElement.prototype, "offsetWidth", "get").mockReturnValue(full.width),
      vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockReturnValue(full.height),
      vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue(new DOMRect(0, 0, full.width * 0.98, full.height * 0.98)),
    ];
    const menu = { x: 10, y: window.innerHeight - 20, items: items() };
    openContextMenu(menu);
    dispose = render(() => <ContextMenu menu={menu} />, document.body);
    expect(panels()[0].style.top).toBe(`${window.innerHeight - full.height - 4}px`);
    spies.forEach((spy) => spy.mockRestore());
  });

  it("renders trailing toggle switches and aligns icons across items in a panel", () => {
    dispose();
    const menu = {
      x: 320,
      y: 40,
      align: "right" as const,
      items: [
        { kind: "item" as const, label: "Settings", icon: "settings" as const, hint: "Ctrl+,", onSelect: () => {} },
        { kind: "item" as const, label: "NSFW mode", icon: "imageOff" as const, checked: true, onSelect: () => {} },
        { kind: "item" as const, label: "Plain", onSelect: () => {} },
      ],
    };
    openContextMenu(menu);
    dispose = render(() => <ContextMenu menu={menu} />, document.body);
    expect(panels()[0].classList.contains("align-right")).toBe(true);
    // Every item gets an icon slot so labels stay aligned when any item has an icon.
    expect(panels()[0].querySelectorAll(".context-icon")).toHaveLength(3);
    const nsfw = button("NSFW mode");
    expect(nsfw.getAttribute("role")).toBe("menuitemcheckbox");
    expect(nsfw.getAttribute("aria-checked")).toBe("true");
    expect(nsfw.querySelector(".context-switch.on")).not.toBeNull();
  });
});
