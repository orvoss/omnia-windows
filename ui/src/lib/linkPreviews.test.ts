import { beforeEach, describe, expect, it, vi } from "vitest";

const linkPreview = vi.hoisted(() => vi.fn());
vi.mock("./core", () => ({
  core: { linkPreview, desktopSettings: () => Promise.resolve({ linkPreviews: true }) },
}));

import { LruCache, MAX_PREVIEWS, linkPreviewsOn, previewIfOn, previewImage, previewOf, setLinkPreviewsOn, siteOf } from "./linkPreviews";

const card = (url: string) => ({ url, siteName: null, title: url, description: null, image: null, imageMedia: null });

beforeEach(() => {
  linkPreview.mockReset();
  linkPreview.mockImplementation((url: string) => Promise.resolve(card(url)));
  setLinkPreviewsOn(true);
});

describe("link previews", () => {
  it("name the site", () => {
    expect(siteOf("https://www.example.org/a")).toBe("example.org");
    expect(siteOf("not a url")).toBe("not a url");
  });

  it("load a bridge's picture (maybe encrypted) as a file, a server's as a thumbnail", () => {
    const media = { key: "example.org/abc", encrypted: true, mime: null, size: null };
    expect(previewImage({ image: null, imageMedia: media }, 384, )).toContain("/file/example.org/abc");
    expect(previewImage({ image: "mxc://example.org/abc", imageMedia: null }, 384)).toContain("/thumbnail/example.org/abc");
    expect(previewImage({ image: null, imageMedia: null }, 384)).toBeNull();
  });
});

describe("the link preview cache", () => {
  it("keeps at most 300 entries, dropping the oldest", () => {
    const cache = new LruCache<number, number>(MAX_PREVIEWS);
    for (let i = 0; i < MAX_PREVIEWS + 1; i++) cache.set(i, i);
    expect(MAX_PREVIEWS).toBe(300);
    expect(cache.size).toBe(300);
    expect(cache.peek(0)).toBeUndefined();
    expect(cache.peek(1)).toBe(1);
    expect(cache.peek(300)).toBe(300);
  });

  it("makes an entry that is read the newest", () => {
    const cache = new LruCache<string, number>(3);
    cache.set("a", 1);
    cache.set("b", 2);
    cache.set("c", 3);
    expect(cache.get("a")).toBe(1);
    cache.set("d", 4);
    expect(cache.keys()).toEqual(["c", "a", "d"]);
    expect(cache.get("b")).toBeUndefined();
  });

  it("asks for a link once, and again after it was evicted", async () => {
    await previewOf("https://example.org/first");
    await previewOf("https://example.org/first");
    expect(linkPreview).toHaveBeenCalledTimes(1);
    for (let i = 0; i < MAX_PREVIEWS; i++) await previewOf(`https://example.org/${i}`);
    await previewOf("https://example.org/first");
    expect(linkPreview).toHaveBeenCalledTimes(MAX_PREVIEWS + 2);
  });

  it("keeps a link that keeps being read", async () => {
    await previewOf("https://example.org/popular");
    for (let i = 0; i < MAX_PREVIEWS * 2; i++) {
      await previewOf(`https://example.org/${i}`);
      await previewOf("https://example.org/popular");
    }
    expect(linkPreview.mock.calls.filter(([u]) => u === "https://example.org/popular")).toHaveLength(1);
  });
});

describe("link previews on or off", () => {
  it("are on by default", () => {
    expect(linkPreviewsOn()).toBe(true);
  });

  it("ask nothing while off", async () => {
    setLinkPreviewsOn(false);
    expect(linkPreviewsOn()).toBe(false);
    expect(await previewIfOn("https://example.org/off")).toBeNull();
    expect(linkPreview).not.toHaveBeenCalled();
    setLinkPreviewsOn(true);
    expect((await previewIfOn("https://example.org/off"))?.url).toBe("https://example.org/off");
    expect(linkPreview).toHaveBeenCalledTimes(1);
  });
});
