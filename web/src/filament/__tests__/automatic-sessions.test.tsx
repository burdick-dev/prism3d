import { expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { nth } from "../../__tests__/items";
import {
  active,
  base,
  button,
  config,
  dryer,
  end,
  field,
  findButton,
  interrupted,
  openDryer,
  path,
  session,
  start,
  unassigned,
} from "./automatic-fixtures";

test("a Guest monitors live readings and sees interruption without inferred finish or controls", async () => {
  const { api, user, changed } = openDryer({ config, sessions: [{ ...active, watts: 0 }] }, "guest");
  await screen.findByText(/Drying now · detected .* · 0 W/);
  expect(screen.queryByRole("button", { name: /Manage|Record drying|Review|Correct/ })).toBeNull();
  await user.click(button("View session"));
  const dialog = screen.getByRole("dialog", { name: "Drying session" });
  expect(within(dialog).getByText("Power now")).toBeTruthy();
  expect(within(dialog).getByText("48 W")).toBeTruthy();
  const entered = new Date(start).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  expect(within(dialog).getByText(`Unknown color · K7Q2M · since ${entered}`)).toBeTruthy();
  expect(within(dialog).queryByText("Energy so far")).toBeNull();
  api.route(`GET ${base}`, { body: { ...dryer, config, sessions: [interrupted] } });
  await changed();
  await screen.findByText(/1 session needs review · finish unknown/);
  expect(screen.queryByText("Power now")).toBeNull();
  expect(screen.queryByRole("button", { name: /Review|Discard|Save/ })).toBeNull();
  await user.click(button("Close"));
});

test("review multiple sessions individually; interrupted has no guessed end and can be deferred or confirmed", async () => {
  const sessions = [interrupted, { ...unassigned, id: "second" }];
  const { api, user } = openDryer({ sessions });
  await screen.findByText("2 sessions need review");
  await user.click(button("Review"));
  expect(screen.getByRole("dialog", { name: "Sessions to review" })).toBeTruthy();
  await user.click(button(/Finish unknown/));
  expect(screen.getByText("Last reading")).toBeTruthy();
  expect(field("Finished").value).toBe("");
  await user.click(button("Save session"));
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("finish");
  await user.click(button("Decide later"));
  await user.click(button("Review"));
  await user.click(button(/Finish unknown/));
  fireEvent.change(field("Finished"), { target: { value: "2026-01-03T15:40:21" } });
  const finished = new Date("2026-01-03T15:40:21").toISOString();
  api.route(`PUT ${path}`, () => {
    api.route(`GET ${base}`, { body: { ...dryer, sessions: [session] } });
    return { status: 204 };
  });
  await user.click(button("Save session"));
  await findButton("Correct session");
  expect(api.sent("PUT", path)[0]?.body).toEqual({
    revision: session.revision,
    started_at: start,
    ended_at: finished,
    spools: [{ code: "K7Q2M", started_at: start, ended_at: finished }],
  });
});

test("unassigned session picker adds participation without moving a spool or rounding a short run", async () => {
  const { api, user } = openDryer({ sessions: [unassigned] });
  await user.click(await findButton("Review"));
  expect(
    within(screen.getByRole("dialog", { name: "Review drying session" })).getByText("Session peak 48 W · 0.21 kWh"),
  ).toBeTruthy();
  await user.click(button("Add spools"));
  await user.click(button("Save changes"));
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("no_spools");
  await user.click(button("Add a spool"));
  const query = await screen.findByRole("searchbox", { name: "Find a spool" });
  await user.type(query, "No match");
  expect(screen.getByText("No matching spools.")).toBeTruthy();
  await user.clear(query);
  await user.type(query, "K7Q2M");
  await user.click(button(/Aqua Blue · K7Q2M/));
  expect(field("In from").value).toEndWith(":15");
  expect(field("Out at").value).toEndWith(":17");
  await user.click(button("Save"));
  expect(button(/Whole session/)).toBeTruthy();
  api.route(`PUT ${path}`, () => {
    api.route(`GET ${base}`, { body: { ...dryer, sessions: [{ ...session, corrected: true }] } });
    return { status: 204 };
  });
  await user.click(button("Save changes"));
  await screen.findByText(/Last run .* · 2 s · times corrected/);
  expect(api.sent("PUT", path)[0]?.body).toEqual({
    revision: session.revision,
    started_at: start,
    ended_at: end,
    spools: session.spools,
  });
  expect(api.sent("PUT", "/api/filament/spools/K7Q2M/place")).toHaveLength(0);
});

test("a corrected session allows repeated disjoint visits, not overlaps or out-of-range visits", async () => {
  const { api, user } = openDryer({ sessions: [session] });
  await user.click(await findButton("Correct session"));
  fireEvent.change(field("Finished"), { target: { value: "2026-01-05T18:02:22" } });
  await user.click(button(/Whole session/));
  fireEvent.change(field("Out at"), { target: { value: "2026-01-06T17:00" } });
  await user.click(button("Save"));
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("outside_session");
  fireEvent.change(field("Out at"), { target: { value: "2026-01-03T17:00" } });
  await user.click(button("Save"));
  await user.click(button("Add a spool"));
  const picker = within(screen.getByRole("dialog", { name: "Add a spool to this session" }));
  await user.click(picker.getByRole("button", { name: /Aqua Blue · K7Q2M/ }));
  await user.click(button("Save"));
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("overlap");
  fireEvent.change(field("In from"), { target: { value: "2026-01-04T12:00" } });
  await user.click(button("Save"));
  expect(screen.getAllByRole("button", { name: /Part of the session/ })).toHaveLength(2);
  api.route(`PUT ${path}`, { status: 422, body: { error: "Check the times." } });
  await user.click(button("Save changes"));
  await screen.findByText("Check the times.");
  expect(api.sent("PUT", path)[0]?.body).toMatchObject({
    spools: [
      { code: "K7Q2M", started_at: start, ended_at: new Date("2026-01-03T17:00").toISOString() },
      {
        code: "K7Q2M",
        started_at: new Date("2026-01-04T12:00").toISOString(),
        ended_at: new Date("2026-01-05T18:02:22").toISOString(),
      },
    ],
  });
  await user.click(nth(screen.getAllByRole("button", { name: /Part of the session/ }), 0));
  await user.click(button("Remove from session"));
  expect(screen.getAllByRole("button", { name: /Part of the session/ })).toHaveLength(1);
  await user.click(button("Cancel"));
});

test("discard uses the revision the user saw, not a revision delivered while confirming", async () => {
  const { api, user, changed } = openDryer({ sessions: [session] });
  await user.click(await findButton("Correct session"));
  await user.click(button("Discard session"));
  await user.click(button("Cancel"));
  expect(api.sent("DELETE", path)).toHaveLength(0);
  await user.click(button("Discard session"));
  api.route(`GET ${base}`, { body: { ...dryer, sessions: [{ ...session, corrected: true, revision: "new" }] } });
  await changed();
  api.route(`DELETE ${path}`, { status: 409 });
  await user.click(button("Discard session"));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("conflict");
  expect(button("Discard session")).toHaveProperty("disabled", true);
  expect(api.sent("DELETE", path)[0]?.query).toBe(`?revision=${session.revision}`);
  await user.click(button("Cancel"));
  await user.click(button("Cancel"));
  await user.click(button("Correct session"));
  await user.click(button("Discard session"));
  api.route(`DELETE ${path}`, () => {
    api.route(`GET ${base}`, { body: dryer });
    return { status: 204 };
  });
  await user.click(button("Discard session"));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(screen.queryByRole("button", { name: "Correct session" })).toBeNull();
  expect(api.sent("DELETE", path)[1]?.query).toBe("?revision=new");
});
