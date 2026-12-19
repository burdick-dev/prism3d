import { expect, test } from "bun:test";
import { render, screen, waitForElementToBeRemoved, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { Settings } from "../settings";

const path = "/api/printers/display-preference";

test("only a changed choice in the Default view dialog saves the starting layout", async () => {
  const api = fakeApi({
    [`GET ${path}`]: { body: { default_view: "cards" } },
    [`PUT ${path}`]: { status: 204 },
  });
  window.history.replaceState(null, "", "/settings?category=printers");
  const user = userEvent.setup();
  render(<Settings />);
  const choose = await screen.findByRole("button", { name: "Default view: Cards" });
  expect(screen.getByRole("link", { name: "Printers", current: "page" })).toBeTruthy();

  await user.click(choose);
  let dialog = await screen.findByRole("dialog", { name: "Default view" });
  await user.click(within(dialog).getByRole("button", { name: "Cancel" }));
  expect(api.sent("PUT", path)).toHaveLength(0);
  expect(document.activeElement === choose).toBe(true);

  await user.click(choose);
  dialog = await screen.findByRole("dialog", { name: "Default view" });
  await user.click(within(dialog).getByRole("button", { name: "Compact" }));
  expect(await screen.findByRole("button", { name: "Default view: Compact" })).toBeTruthy();
  expect(api.sent("PUT", path).map(({ body }) => body)).toEqual([{ default_view: "compact" }]);
});

test("a signed-out visitor opening the Printers settings deep link can still use General", async () => {
  fakeApi({ [`GET ${path}`]: { status: 401 } });
  window.history.replaceState(null, "", "/settings?category=printers");
  render(<Settings />);
  await waitForElementToBeRemoved(screen.getByRole("link", { name: "Printers" }));
  expect(screen.getByRole("link", { name: "General", current: "page" })).toBeTruthy();
});
