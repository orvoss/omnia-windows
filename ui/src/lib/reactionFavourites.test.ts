import { describe, expect, it } from "vitest";
import { movedFavourite, toggledFavourite } from "./reactionFavourites";

describe("toggledFavourite", () => {
  it("adds a new one at the end and takes out one already there", () => {
    expect(toggledFavourite(["👍", "❤️"], "🔥")).toEqual(["👍", "❤️", "🔥"]);
    expect(toggledFavourite(["👍", "❤️", "🔥"], "❤️")).toEqual(["👍", "🔥"]);
  });
});

describe("movedFavourite", () => {
  const list = ["👍", "❤️", "😂", "😮"];
  it("moving forward puts the reaction where the target was", () => {
    expect(movedFavourite(list, "👍", "😂")).toEqual(["❤️", "😂", "👍", "😮"]);
  });
  it("moving back puts the reaction before the target", () => {
    expect(movedFavourite(list, "😮", "❤️")).toEqual(["👍", "😮", "❤️", "😂"]);
  });
  it("unknown reactions leave the list as it is", () => {
    expect(movedFavourite(list, "🎉", "❤️")).toEqual(list);
    expect(movedFavourite(list, "👍", "🎉")).toEqual(list);
    expect(movedFavourite(list, "👍", "👍")).toEqual(list);
  });
});
