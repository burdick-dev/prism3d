import { expect, test } from "bun:test";
import { fireEvent, screen, within } from "@testing-library/react";
import type { GlobalWindow } from "happy-dom";
import {
  active,
  base,
  button,
  config,
  dryer,
  field,
  findButton,
  interrupted,
  openDryer,
  path,
  session,
} from "./automatic-fixtures";

test("a phone lets a Member correct by keyboard, but not configure; failed writes keep the original revision", async () => {
  const { happyDOM, innerWidth } = window as unknown as GlobalWindow;
  happyDOM.setViewport({ width: 390 });
  try {
    const { api, user } = openDryer({ config, sessions: [session] });
    const correct = await findButton("Correct session");
    expect(screen.queryByRole("button", { name: "Manage" })).toBeNull();
    correct.focus();
    await user.keyboard("{Enter}");
    field("Started").focus();
    await user.tab();
    expect(document.activeElement).toBe(field("Finished"));
    api.route(`PUT ${path}`, () => {
      throw new Error("offline");
    });
    await user.click(button("Save changes"));
    await screen.findByText(/change could not be saved/i);
    api.route(`PUT ${path}`, { status: 409 });
    await user.click(button("Save changes"));
    await screen.findByText(/reopen/i);
    expect(button("Save changes")).toHaveProperty("disabled", true);
    await user.click(button("Cancel"));
    expect(document.activeElement).toBe(correct);
  } finally {
    happyDOM.setViewport({ width: innerWidth });
  }
});

test("a stale reread warns above the old session, prevents writes and recovers on retry", async () => {
  const { api, user, changed } = openDryer({ sessions: [session] });
  await user.click(await findButton("Correct session"));
  api.route(`GET ${base}`, { status: 500 });
  await changed();
  await screen.findByText(/Session details may be out of date/);
  expect(button("Save changes")).toHaveProperty("disabled", true);
  await user.click(button("Cancel"));
  expect(button("Correct session")).toHaveProperty("disabled", true);
  api.route(`GET ${base}`, { body: { ...dryer, sessions: [interrupted] } });
  await user.click(button("Try again"));
  expect(await findButton("Review")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a failed refresh during discard blocks confirmation while preserving the record", async () => {
  const { api, user, changed } = openDryer({ sessions: [interrupted] });
  await user.click(await findButton("Review"));
  await user.click(button("Discard session"));
  api.route(`GET ${base}`, { status: 503 });
  await changed();
  const confirm = within(screen.getByRole("dialog", { name: "Discard session?" }));
  await confirm.findByText(/Session details may be out of date/);
  expect(confirm.getByRole("button", { name: "Discard session" })).toHaveProperty("disabled", true);
  await user.click(button("Cancel"));
  await user.click(button("Decide later"));
  expect(screen.getByText(/1 session needs review/)).toBeTruthy();
});

test("the live dialog updates measurements and remains read-only through completion or discard", async () => {
  const { api, user, changed } = openDryer({ sessions: [{ ...active, energy_kwh: 0.00009999999999 }] });
  await user.click(await findButton("View session"));
  const dialog = screen.getByRole("dialog");
  expect(within(dialog).getByText("Energy so far")).toBeTruthy();
  expect(within(dialog).getByText("0.0001 kWh")).toBeTruthy();
  expect(within(dialog).queryByRole("button", { name: /Correct|Discard/ })).toBeNull();
  api.route(`GET ${base}`, { body: { ...dryer, sessions: [session] } });
  await changed();
  await within(dialog).findByText("Finished");
  expect(within(dialog).getByText("0.21 kWh")).toBeTruthy();
  api.route(`GET ${base}`, { body: dryer });
  await changed();
  await screen.findByText("This session is no longer available.");
  await user.click(button("Close"));
});

test("an interrupted session can correct its start even if the inventory cannot be reloaded", async () => {
  const { api, user } = openDryer({ sessions: [interrupted] });
  await user.click(await findButton("Review"));
  api.route("GET /api/filament/places", { status: 503 });
  await user.click(button("Edit times and spools"));
  await screen.findByText(/Spools could not be read/);
  expect(button("Add a spool")).toHaveProperty("disabled", true);
  fireEvent.change(field("Started"), { target: { value: "2026-01-03T12:00:01" } });
  fireEvent.change(field("Finished"), { target: { value: "2026-01-03T12:00:10" } });
  api.route(`PUT ${path}`, { status: 204 });
  await user.click(button("Save changes"));
  await screen.findByRole("button", { name: "Review" });
  expect(api.sent("PUT", path)[0]?.body).toMatchObject({
    spools: [
      {
        code: "K7Q2M",
        started_at: new Date("2026-01-03T12:00:01").toISOString(),
        ended_at: new Date("2026-01-03T12:00:10").toISOString(),
      },
    ],
  });
});

test("after shrinking a session two visits can be fixed one at a time", async () => {
  const started_at = "2026-01-02T00:00:00Z";
  const ended_at = "2026-01-06T00:00:00Z";
  const spools = ["K7Q2M", "B3XR9"].map((code) => ({ code, started_at: "2026-01-03T10:00:00Z", ended_at }));
  const { user } = openDryer({ sessions: [{ ...session, started_at, ended_at, spools }] });
  await user.click(await findButton("Correct session"));
  fireEvent.change(field("Finished"), { target: { value: "2026-01-05T00:00" } });
  for (const { code } of spools) {
    await user.click(button(new RegExp(code)));
    fireEvent.change(field("Out at"), { target: { value: "2026-01-04T12:00" } });
    await user.click(button("Save"));
    expect(screen.queryByRole("alert")?.textContent).toBeUndefined();
  }
});
