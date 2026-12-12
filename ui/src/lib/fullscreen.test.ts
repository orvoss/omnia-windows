import { describe, expect, it, vi } from "vitest";
import { exitFullscreen, fullscreenElement, onFullscreenChange, requestFullscreen } from "./fullscreen";

function fakeDoc(extra: Record<string, unknown>): Document {
  const target = new EventTarget();
  return Object.assign(target, extra) as unknown as Document;
}

describe("fullscreen with WebKit's prefixed names", () => {
  it("reads the standard element, then WebKit's", () => {
    const el = {} as Element;
    expect(fullscreenElement(fakeDoc({ fullscreenElement: el }))).toBe(el);
    expect(fullscreenElement(fakeDoc({ fullscreenElement: null, webkitFullscreenElement: el }))).toBe(el);
    expect(fullscreenElement(fakeDoc({}))).toBeNull();
  });

  it("requests full screen with whichever the element has", async () => {
    const standard = { requestFullscreen: vi.fn(async () => {}) } as unknown as Element;
    await requestFullscreen(standard);
    expect(standard.requestFullscreen).toHaveBeenCalled();
    const webkit = { webkitRequestFullscreen: vi.fn() };
    await requestFullscreen(webkit as unknown as Element);
    expect(webkit.webkitRequestFullscreen).toHaveBeenCalled();
    await expect(requestFullscreen({ requestFullscreen: () => Promise.reject(new Error("no")) } as unknown as Element)).resolves.toBeUndefined();
  });

  it("exits with whichever the document has", async () => {
    const standard = { exitFullscreen: vi.fn(async () => {}), fullscreenElement: {} };
    await exitFullscreen(fakeDoc(standard));
    expect(standard.exitFullscreen).toHaveBeenCalled();
    const webkit = { webkitExitFullscreen: vi.fn() };
    await exitFullscreen(fakeDoc(webkit));
    expect(webkit.webkitExitFullscreen).toHaveBeenCalled();
  });

  it("hears both change events", () => {
    const doc = fakeDoc({});
    const handler = vi.fn();
    const stop = onFullscreenChange(handler, doc);
    doc.dispatchEvent(new Event("fullscreenchange"));
    doc.dispatchEvent(new Event("webkitfullscreenchange"));
    expect(handler).toHaveBeenCalledTimes(2);
    stop();
    doc.dispatchEvent(new Event("fullscreenchange"));
    expect(handler).toHaveBeenCalledTimes(2);
  });
});
