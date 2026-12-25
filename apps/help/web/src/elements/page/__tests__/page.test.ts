import { expect, test } from "bun:test";
import { within } from "@testing-library/dom";
import { element } from "../page";

customElements.define("help-page", element);

test("an empty Help home explains the absence of pages without reporting an error", async () => {
  const home = new element();
  document.body.append(home);
  await home.updateComplete;
  const view = within(home);
  expect(view.getByRole("heading", { level: 1 }).textContent?.trim().length).toBeGreaterThan(0);
  expect(view.getByRole("status").textContent?.trim().length).toBeGreaterThan(0);
  expect(view.queryByRole("alert")).toBeNull();
  expect(view.queryByRole("link")).toBeNull();
});
