import { cleanup, fireEvent, render } from "@solidjs/testing-library";
import { createSignal } from "solid-js";
import { afterEach, describe, expect, it, vi } from "vitest";
import { Notices, type Notice } from "./Notices";

afterEach(cleanup);

const notice = (key: string, extra: Partial<Notice> = {}): Notice => ({ key, text: `About ${key}`, tone: "info", ...extra });
const texts = (box: HTMLElement) => [...box.querySelectorAll(".notice-text")].map((n) => n.textContent);

describe("the chat list's notices", () => {
  it("takes no room without any", () => {
    const { container } = render(() => <Notices notices={[]} />);
    expect(container.querySelector(".notices")).toBeNull();
  });

  it("shows the first, and the rest once opened", () => {
    const { container, getByText } = render(() => <Notices notices={[notice("a"), notice("b"), notice("c")]} />);
    expect(texts(container)).toEqual(["About a"]);
    fireEvent.click(getByText("+2"));
    expect(texts(container)).toEqual(["About a", "About b", "About c"]);
    fireEvent.click(getByText("Less"));
    expect(texts(container)).toEqual(["About a"]);
  });

  it("runs a notice's action, and shows the next when it's dismissed", () => {
    const onSelect = vi.fn();
    const [list, setList] = createSignal<Notice[]>([]);
    setList([notice("a", { action: { label: "Fix", onSelect }, onDismiss: () => setList(list().slice(1)) }), notice("b")]);
    const { container, getByText, getByLabelText, queryByText } = render(() => <Notices notices={list()} />);
    fireEvent.click(getByText("Fix"));
    expect(onSelect).toHaveBeenCalledOnce();
    fireEvent.click(getByLabelText("Dismiss"));
    expect(texts(container)).toEqual(["About b"]);
    expect(queryByText("+1")).toBeNull();
  });
});
