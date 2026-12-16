import { fireEvent, render, waitFor } from "@solidjs/testing-library";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_APPEARANCE, setAppearance } from "../lib/appearance";
import { core } from "../lib/core";
import { AppearanceSettings } from "./AppearanceSettings";
import { formatDownloads } from "./ThemeMarketplaceDialog";

describe("AppearanceSettings", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    setAppearance({ ...DEFAULT_APPEARANCE });
    vi.spyOn(core, "setAppearance").mockResolvedValue();
    vi.spyOn(core, "searchMarketplaceThemes").mockResolvedValue({
      themes: [
        {
          id: "Catppuccin.catppuccin-vsc",
          namespace: "Catppuccin",
          name: "catppuccin-vsc",
          displayName: "Catppuccin for VSCode",
          description: "Soothing pastel theme for VSCode",
          version: "3.16.0",
          downloads: 1_250_000,
          verified: true,
          iconUrl: null,
          downloadUrl: "https://open-vsx.org/api/Catppuccin/catppuccin-vsc/3.16.0/file/catppuccin.vsix",
          pageUrl: "https://open-vsx.org/extension/Catppuccin/catppuccin-vsc",
        },
      ],
      total: 1,
      nextOffset: 1,
      hasMore: false,
    });
  });

  it("keeps colour swatch drawers collapsed until a colour row is clicked", () => {
    const { container } = render(() => <AppearanceSettings theme="dark" onTheme={() => {}} onError={() => {}} />);

    // No wall of swatches rendered upfront.
    expect(container.querySelectorAll(".appearance-color-drawer").length).toBe(0);
    expect(container.querySelectorAll(".appearance-color-row").length).toBe(5);

    // Clicking Accent opens its inline picker drawer; clicking another row switches to it.
    const accentTrigger = container.querySelector("#setting-appearance-accent .appearance-color-trigger")!;
    fireEvent.click(accentTrigger);
    expect(container.querySelectorAll(".appearance-color-drawer").length).toBe(1);
    expect(container.querySelector("#setting-appearance-accent .appearance-color-drawer")).not.toBeNull();

    const bubbleTrigger = container.querySelector("#setting-appearance-myBubble .appearance-color-trigger")!;
    fireEvent.click(bubbleTrigger);
    expect(container.querySelectorAll(".appearance-color-drawer").length).toBe(1);
    expect(container.querySelector("#setting-appearance-myBubble .appearance-color-drawer")).not.toBeNull();
  });

  it("opens the in-app Theme Marketplace and lists themes from Open VSX", async () => {
    const { container, getByText } = render(() => <AppearanceSettings theme="dark" onTheme={() => {}} onError={() => {}} />);

    fireEvent.click(container.querySelector("#setting-appearance-marketplace")!);
    await waitFor(() => {
      expect(getByText("Theme Marketplace")).not.toBeNull();
      expect(getByText("Catppuccin for VSCode")).not.toBeNull();
    });
  });

  it("formats marketplace download counts compactly", () => {
    expect(formatDownloads(450)).toBe("450");
    expect(formatDownloads(12_400)).toBe("12.4k");
    expect(formatDownloads(350_000)).toBe("350k");
    expect(formatDownloads(1_250_000)).toBe("1.3M");
    expect(formatDownloads(2_000_000)).toBe("2M");
  });
});
