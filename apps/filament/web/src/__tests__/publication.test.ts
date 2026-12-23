import { expect, test } from "bun:test";
import { render } from "lit";
import { publication } from "../publication";
import { screen } from "./fixture";

test("an unavailable child publication reports a local failure instead of an empty screen", async () => {
  const outlet = document.createElement("div");
  document.body.append(outlet);
  render(
    publication("filament-unpublished-test", () => {}),
    outlet,
  );
  expect((await screen.findByRole("alert")).tagName).toBe("P");
});
