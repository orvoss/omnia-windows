import { describe, expect, it } from "vitest";
import type { Network } from "./core";
import { LOGOS, NETWORKS, badgeBackground, cssColor } from "./networks";

describe("networks", () => {
  it("turns Android colours into CSS", () => {
    expect(cssColor("#FF25D366")).toBe("#25D366");
    expect(cssColor("#25D366")).toBe("#25D366");
  });

  it("has a logo for every network", () => {
    for (const look of Object.values(NETWORKS)) expect(LOGOS[look.icon].d.length).toBeGreaterThan(50);
  });

  it("uses a gradient for Instagram and Messenger only", () => {
    const gradients = (Object.keys(NETWORKS) as Network[]).filter((n) => NETWORKS[n].gradient);
    expect(gradients).toEqual(["instagram", "meta"]);
    expect(badgeBackground(NETWORKS.instagram)).toMatch(/^linear-gradient\(to top right, #FEDA75/);
    expect(badgeBackground(NETWORKS.signal)).toBe("#3A76F0");
  });
});
