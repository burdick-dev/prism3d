import { expect, test } from "bun:test";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { printer } from "../../../workshop/__tests__/fixtures";
import { OverlayTokens } from "../tokens";

const path = "/api/printers/overlay-tokens";

function token() {
  return {
    id: "one",
    printer_id: "1",
    label: "Studio broadcast",
    fields: ["name"],
    video: true,
    expires_at: Math.floor(Date.now() / 1000) + 86400,
    revoked: false,
  };
}

test("tokens are read-only metadata; expired and revoked links cannot be revoked", async () => {
  const current = token();
  const tokens = [
    current,
    { ...current, id: "two", label: "Last week", expires_at: 1 },
    { ...current, id: "three", printer_id: "missing", label: "Stopped", revoked: true },
  ];
  fakeApi({ [`GET ${path}`]: { body: { tokens } } });
  render(<OverlayTokens printers={[printer()]} />);

  expect(await screen.findByText("U1 · 24 hours left")).toBeTruthy();
  expect(screen.getByText("U1 · Expired")).toBeTruthy();
  expect(screen.getByText("Unknown printer · Revoked")).toBeTruthy();
  expect(screen.getAllByRole("button").map((button) => button.textContent)).toEqual(["Revoke"]);
  expect(screen.queryByRole("link")).toBeNull();
});

test("a failed read offers a retry, including when no tokens have been made", async () => {
  const user = userEvent.setup();
  const api = fakeApi({ [`GET ${path}`]: { status: 500 } });
  render(<OverlayTokens printers={[]} />);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
  api.route(`GET ${path}`, { body: { tokens: [] } });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByText("No overlay tokens yet.")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("revocation needs confirmation, keeps the dialog on failure and refreshes on success", async () => {
  const user = userEvent.setup();
  const item = token();
  const other = { ...item, id: "two", label: "Backup broadcast" };
  const api = fakeApi({
    [`GET ${path}`]: () => ({ body: { tokens: [item, other] } }),
    [`DELETE ${path}/one`]: { status: 503 },
  });
  render(<OverlayTokens printers={[printer()]} />);
  const revoke = await screen.findByRole("button", { name: "Revoke Studio broadcast" });
  const confirmation = () =>
    within(
      screen.getByRole("alertdialog", {
        name: "Revoke overlay token?",
        description: "Stop sharing U1 through “Studio broadcast”? Existing viewers will lose access.",
      }),
    );
  await user.click(revoke);
  expect(api.sent("DELETE", `${path}/one`)).toEqual([]);
  await user.click(confirmation().getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(api.sent("DELETE", `${path}/one`)).toEqual([]);

  await user.click(revoke);
  const confirm = confirmation();
  await user.click(confirm.getByRole("button", { name: "Revoke link" }));
  expect((await confirm.findByRole("alert")).getAttribute("data-error")).toBe("revoke_failed");
  api.route(`DELETE ${path}/one`, () => {
    item.revoked = true;
    return { status: 204 };
  });
  await user.click(confirm.getByRole("button", { name: "Revoke link" }));
  expect(await screen.findByText("U1 · Revoked")).toBeTruthy();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(screen.queryByRole("button", { name: "Revoke Studio broadcast" })).toBeNull();
  expect(screen.getByRole("button", { name: "Revoke Backup broadcast" })).toBeTruthy();
  expect(api.sent("DELETE", `${path}/two`)).toEqual([]);
});
