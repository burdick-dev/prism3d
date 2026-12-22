import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { render as admin } from "../../../__tests__/as-admin";
import { fakeApi } from "../../../__tests__/fake-api";
import { AccessContext } from "../../../access";
import { Settings } from "../../settings";

const destination = "/settings?category=printers&view=overlays";

test("the Admin settings link opens the overlay builder, including on a fresh visit", async () => {
  fakeApi({ "GET /api/printers": { body: [] } });
  window.history.replaceState(null, "", "/settings?category=printers");
  const settings = admin(<Settings />);
  const link = screen.getByRole("link", { name: "Open streaming overlays" });
  expect(link.getAttribute("href")).toBe(destination);
  settings.unmount();
  window.history.replaceState(null, "", destination);
  admin(<Settings />);
  expect(await screen.findByText("Add a printer to create an overlay.")).toBeTruthy();
  expect(screen.getByRole("tab", { name: "Overlay builder", selected: true })).toBeTruthy();
});

test("a Member opening an Admin link gets personal printer settings, not sharing controls", async () => {
  fakeApi({
    "GET /api/printers/display-preference": { body: { default_view: "cards", profile_scope: "bob" } },
  });
  window.history.replaceState(null, "", destination);
  render(
    <AccessContext value={{ role: "member", profile: "bob", version: 0, printer_ids: null }}>
      <Settings />
    </AccessContext>,
  );
  expect(await screen.findByRole("button", { name: "Default view: Cards" })).toBeTruthy();
  expect(screen.queryByRole("link", { name: "Open streaming overlays" })).toBeNull();
  expect(screen.queryByRole("heading", { name: "Streaming overlays" })).toBeNull();
});
