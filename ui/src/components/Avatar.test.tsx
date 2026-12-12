import { render, fireEvent } from "@solidjs/testing-library";
import { Show, createSignal } from "solid-js";
import { describe, expect, it } from "vitest";
import { Avatar } from "./Avatar";
import { handleCoreEvent } from "../lib/session";

describe("Avatar", () => {
  it("keeps the photo shown when the room row updates without changing its avatar", () => {
    const [row, setRow] = createSignal({ id: "!pam:x", name: "Pamela Du", avatar: "mxc://x/pam", unread: 1 });
    const { container } = render(() => (
      <Show when={row()}>{(r) => <Avatar id={r().id} name={r().name} avatar={r().avatar} />}</Show>
    ));

    const img = container.querySelector("img.avatar-photo") as HTMLImageElement;
    expect(img).not.toBeNull();
    expect(img.classList.contains("shown")).toBe(false);

    fireEvent.load(img);
    expect(img.classList.contains("shown")).toBe(true);
    expect(container.querySelector(".avatar")?.textContent).toBe("");

    // A new message or read receipt replaces the row object with the same avatar URL.
    setRow({ id: "!pam:x", name: "Pamela Du", avatar: "mxc://x/pam", unread: 0 });
    expect(container.querySelector("img.avatar-photo")).toBe(img);
    expect(img.classList.contains("shown")).toBe(true);
    expect(container.querySelector(".avatar")?.textContent).toBe("");
  });

  it("resets to initials until the new photo loads when the avatar URL changes", () => {
    const [avatar, setAvatar] = createSignal<string | null>("mxc://x/one");
    const { container } = render(() => <Avatar id="!a:x" name="Pamela Du" avatar={avatar()} />);

    const img = container.querySelector("img.avatar-photo") as HTMLImageElement;
    fireEvent.load(img);
    expect(img.classList.contains("shown")).toBe(true);

    setAvatar("mxc://x/two");
    const updated = container.querySelector("img.avatar-photo") as HTMLImageElement;
    expect(updated.classList.contains("shown")).toBe(false);
    expect(container.querySelector(".avatar")?.textContent).toBe("PD");

    fireEvent.load(updated);
    expect(updated.classList.contains("shown")).toBe(true);
  });

  it("retries a failed photo once sync comes back running", () => {
    handleCoreEvent({ type: "sync", state: "offline" });
    const { container } = render(() => <Avatar id="!a:x" name="Pamela Du" avatar="mxc://x/pam" />);

    const img = container.querySelector("img.avatar-photo") as HTMLImageElement;
    fireEvent.error(img);
    expect(container.querySelector("img.avatar-photo")).toBeNull();
    expect(container.querySelector(".avatar")?.textContent).toBe("PD");

    handleCoreEvent({ type: "sync", state: "running" });
    const retried = container.querySelector("img.avatar-photo") as HTMLImageElement;
    expect(retried).not.toBeNull();
    fireEvent.load(retried);
    expect(retried.classList.contains("shown")).toBe(true);
  });
});
