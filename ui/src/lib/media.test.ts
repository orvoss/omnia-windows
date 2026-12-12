import { describe, expect, it } from "vitest";
import { audioUrl, commentAvatarUrl, streamUrl, telegramCommentFileUrl, thumbnailUrl } from "./media";

describe("comment avatars", () => {
  it("are Telegram profiles from the server, or Matrix pictures in a bridged group's comments", () => {
    expect(commentAvatarUrl("user:12", 32, false)).toBe("omnia-media://localhost/tg-avatar/user%3A12");
    expect(commentAvatarUrl("mxc:mxc://s.example/AbC_1", 32, false)).toBe(thumbnailUrl("mxc://s.example/AbC_1", 32, undefined, false));
    expect(commentAvatarUrl("mxc:mxc://s.example/AbC_1", 32, true)).toContain("/thumbnail/s.example/AbC_1?size=");
    // Anyone else (a Matrix user id, no picture) shows their initial.
    expect(commentAvatarUrl("@telegram_1:s.example", 32, false)).toBeNull();
    expect(commentAvatarUrl("mxc:not-an-mxc", 32, false)).toBeNull();
    expect(commentAvatarUrl(null)).toBeNull();
  });
});

describe("thumbnailUrl", () => {
  it("serves mxc pictures through the omnia-media protocol", () => {
    expect(thumbnailUrl("mxc://example.com/AbC_1-2", 46, 1, false)).toBe("omnia-media://localhost/thumbnail/example.com/AbC_1-2?size=46");
    expect(thumbnailUrl("mxc://example.org:8448/x", 46, 2, true)).toBe("http://omnia-media.localhost/thumbnail/example.org:8448/x?size=92");
  });
  it("ignores anything else", () => {
    expect(thumbnailUrl(null, 46)).toBeNull();
    expect(thumbnailUrl("https://example.org/a.png", 46)).toBeNull();
    expect(thumbnailUrl("mxc://example.org/../x", 46)).toBeNull();
  });
});

describe("streamUrl", () => {
  it("plays videos through the omnia-stream protocol", () => {
    expect(streamUrl({ key: "example.com/AbC_1-2" }, false, undefined)).toBe("omnia-stream://localhost/example.com/AbC_1-2");
    expect(streamUrl({ key: "example.org:8448/x" }, true)).toBe("http://omnia-stream.localhost/example.org:8448/x");
  });
  it("plays from the local video server on Linux, where WebKitGTK won't play a custom scheme", () => {
    const base = "http://127.0.0.1:41234/abc123";
    expect(streamUrl({ key: "example.com/AbC_1-2" }, false, base)).toBe(`${base}/example.com/AbC_1-2`);
    expect(streamUrl({ key: "example.org:8448/x" }, true, base)).toBe("http://omnia-stream.localhost/example.org:8448/x");
    expect(streamUrl({ key: "../x" }, false, base)).toBeNull();
  });
  it("ignores anything that could leave the path", () => {
    expect(streamUrl(null)).toBeNull();
    expect(streamUrl({ key: "a/b/c" })).toBeNull();
    expect(streamUrl({ key: "../x" })).toBeNull();
  });
});

describe("audio and comment files", () => {
  const base = "http://127.0.0.1:41234/abc123";
  it("play from the local server on Linux", () => {
    expect(audioUrl({ key: "example.com/AbC_1-2", encrypted: true }, false, base)).toBe(`${base}/.media/file/example.com/AbC_1-2`);
    expect(telegramCommentFileUrl("!r:x", "$e", 3, false, base)).toBe(`${base}/.media/tg-comment-file/!r%3Ax/%24e/3`);
  });
  it("use the omnia-media protocol elsewhere, or with no server", () => {
    expect(audioUrl({ key: "example.com/AbC_1-2", encrypted: false }, true, base)).toBe("http://omnia-media.localhost/file/example.com/AbC_1-2");
    expect(audioUrl({ key: "example.com/AbC_1-2", encrypted: false }, false, undefined)).toBe("omnia-media://localhost/file/example.com/AbC_1-2");
    expect(audioUrl({ key: "../x", encrypted: false }, false, base)).toBeNull();
  });
});
