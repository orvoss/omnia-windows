import { fireEvent, render, waitFor } from "@solidjs/testing-library";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { core } from "../lib/core";
import { handleCoreEvent } from "../lib/session";
import { AdBlockingSettings, reasonText } from "./AdBlockingSettings";

describe("ad blocking", () => {
  beforeEach(() => {
    vi.restoreAllMocks();
    handleCoreEvent({
      type: "accountData",
      name: "reported_ads",
      value: {
        hideMarked: true,
        notAds: [],
        reported: [
          { at: 1000, text: "Buy cheap crypto now spam", links: ["t.me/spam1"] },
          { at: 2000, text: "VIP casino bonus spam", links: [] },
        ],
      },
    });
    vi.spyOn(core, "recentlyHiddenAds").mockResolvedValue([
      {
        eventId: "$ev1",
        sender: "Channel A",
        text: "Sponsored VPN promo",
        reason: { type: "marked", marker: "#ad" },
        hiddenAt: 3000,
      },
    ]);
  });

  it("says why each ad was hidden, like the phone", () => {
    expect(reasonText({ type: "marked", marker: "реклама + инн" })).toBe('Marked "реклама + инн"');
    expect(reasonText({ type: "reported" })).toBe("You reported it");
    expect(reasonText({ type: "likeReported" })).toBe("Like an ad you reported");
    expect(reasonText({ type: "reportedLink", link: "t.me/coolvpnbot" })).toBe("Links to t.me/coolvpnbot");
  });

  it("hides ad lists on the overview page until the user clicks into a menu", async () => {
    const { container, queryByText, getByText } = render(() => <AdBlockingSettings onError={() => {}} />);

    // Overview shows the toggle and clickable menu rows, never the raw spam text.
    expect(container.querySelector("#setting-ads-hide")).not.toBeNull();
    expect(container.querySelector("#setting-ads-recent")).not.toBeNull();
    expect(container.querySelector("#setting-ads-reported")).not.toBeNull();
    expect(queryByText("Buy cheap crypto now spam")).toBeNull();
    expect(queryByText("VIP casino bonus spam")).toBeNull();
    expect(queryByText("Sponsored VPN promo")).toBeNull();

    // Clicking "Ads You Reported" reveals the reported ads list.
    fireEvent.click(container.querySelector("#setting-ads-reported")!);
    expect(getByText("VIP casino bonus spam")).not.toBeNull();
    expect(getByText("Buy cheap crypto now spam")).not.toBeNull();

    // Clicking back returns to the overview and hides the ads again.
    fireEvent.click(container.querySelector("[data-settings-subpage-back]")!);
    expect(queryByText("VIP casino bonus spam")).toBeNull();
    expect(container.querySelector("#setting-ads-reported")).not.toBeNull();

    // Clicking "Recently Hidden" reveals recently hidden ads.
    fireEvent.click(container.querySelector("#setting-ads-recent")!);
    await waitFor(() => {
      expect(getByText("Sponsored VPN promo")).not.toBeNull();
    });
  });
});
