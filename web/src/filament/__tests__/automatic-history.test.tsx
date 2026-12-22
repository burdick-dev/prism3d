import { expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentApp } from "../app";
import { base, button, dryer, findButton, path, session } from "./automatic-fixtures";
import { dryingCard, openSpool, run, SPOOL_PATH } from "./drying-fixtures";
import { spool12 } from "./spool-fixtures";

const visit = run("older", {
  automatic_session_id: session.id,
  temperature_celsius: null,
  hours: 2,
  session_peak_watts: 52,
  session_energy_kwh: 0.0000999999999999,
});
const spool = { ...spool12, drying: [visit] };
const correct = "Correct session, Dec 8, Sunlu dryer";
const earlier = { ...session, spools: [...session.spools, { ...session.spools[0], code: "B3XR9" }] };
const answer = { ...dryer, sessions: [{ ...session, id: "latest" }, earlier] };

test("from history the Member corrects the selected older session for every spool, not just this visit", async () => {
  const { api, user } = await openSpool(spool, { [`GET ${base}`]: { body: answer } });
  expect(within(dryingCard()).getByText("Session peak 52 W · 0.0001 kWh")).toBeTruthy();
  await user.click(button(correct));
  const edit = within(await screen.findByRole("dialog", { name: "Correct session" }));
  expect(edit.getAllByRole("button", { name: /Whole session/ })).toHaveLength(2);
  await user.click(edit.getByRole("button", { name: "Cancel" }));
  expect(document.activeElement).toBe(button(correct));
  await user.click(button(correct));
  api.route(`PUT ${path}`, () => {
    api.route(`GET ${SPOOL_PATH}`, { body: { ...spool12, drying: [{ ...visit, corrected: true }] } });
    return { status: 204 };
  });
  await user.click(await findButton("Save changes"));
  await screen.findByText("Detected automatically · times corrected");
  expect(api.sent("PUT", path)[0]?.body).toMatchObject({ revision: earlier.revision, spools: earlier.spools });
});

test("discarding from history clears the cached visit without moving away from the spool", async () => {
  const { api, user } = await openSpool(spool, { [`GET ${base}`]: { body: answer } });
  await user.click(button(correct));
  await user.click(await findButton("Discard session"));
  api.route(`DELETE ${path}`, () => {
    api.route(`GET ${SPOOL_PATH}`, { body: spool12 });
    api.route(`GET ${base}`, { body: dryer });
    return { status: 204 };
  });
  await user.click(button("Discard session"));
  await waitFor(() => expect(screen.queryByText("Detected automatically")).toBeNull());
  expect(within(dryingCard()).getByRole("button", { name: "Record drying" })).toBeTruthy();
});

test("missing or unreadable sessions never open an editor based only on the spool visit", async () => {
  const { api, user } = await openSpool(spool);
  await user.click(button(correct));
  await screen.findByText(/session could not be read/i);
  api.route(`GET ${base}`, { body: dryer });
  await user.click(button("Try again"));
  await screen.findByText(/session is no longer available/i);
  expect(screen.queryByRole("button", { name: "Save changes" })).toBeNull();
  await user.click(button("Close"));
  expect(document.activeElement).toBe(button(correct));
});

test("Guests can see automatic spool measurements but not corrections", async () => {
  window.history.replaceState(null, "", "/filament/spools/K7Q2M");
  fakeApi({ [`GET ${SPOOL_PATH}`]: { body: spool } });
  render(<FilamentApp />);
  await screen.findByText("Detected automatically");
  expect(within(dryingCard()).queryByRole("button")).toBeNull();
});
