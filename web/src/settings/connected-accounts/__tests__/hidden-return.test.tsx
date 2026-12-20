import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import { useSettingsLocation } from "../../location";
import { ConnectedAccounts } from "../section";
import { callback, garage, open, path, saved, target } from "./fixtures";

// Drive the visit boundary directly: happy-dom has no background tabs.
function AccountsPage({ visit }: { visit: number | null }) {
  useSettingsLocation();
  return <ConnectedAccounts visit={visit} />;
}

function hiddenPage(location: string) {
  const { api } = open({ body: saved }, location);
  const { rerender } = render(<AccountsPage visit={null} />);
  expect(window.location.search + window.location.hash).toBe("?category=general#connected-accounts");
  expect(window.history.state).toBeNull();
  expect(sessionStorage.length).toBe(0);
  expect(screen.queryByRole("group", { name: "MyMiniFactory" })).toBeNull();
  expect(screen.queryByText(garage.name)).toBeNull();
  expect(api.sent("GET", path)).toEqual([]);
  return { api, visit: (value: number) => rerender(<AccountsPage visit={value} />) };
}

test("a hidden Prusa return waits for the first visible visit and never replays", async () => {
  const { api, visit } = hiddenPage(callback);
  const printers = `${path}/printers`;
  api.route(`POST ${printers}`, { body: { printers: [], truncated: false } });
  visit(1);
  expect(await screen.findByText(/no printers found/i)).toBeTruthy();
  expect(api.sent("POST", printers).map(({ body }) => body)).toEqual([target]);
  visit(2);
  await screen.findByRole("group", { name: garage.name });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(api.sent("POST", printers)).toHaveLength(1);
});

test("a hidden community return explains the outcome and focuses the provider only on the first visit", async () => {
  const { visit } = hiddenPage("?category=projects&community=cancelled#community-accounts");
  visit(1);
  expect(await screen.findByText("MyMiniFactory sign-in was cancelled.")).toBeTruthy();
  expect(document.activeElement).toBe(screen.getByText("MyMiniFactory"));
  visit(2);
  const account = within(screen.getByRole("group", { name: "MyMiniFactory" }));
  await account.findByText("Not available yet");
  expect(screen.queryByText(/cancelled/i)).toBeNull();
  expect(document.activeElement).not.toBe(screen.getByText("MyMiniFactory"));
});
