import { expect, test } from "bun:test";
import { waitFor } from "@testing-library/dom";
import {
  AUTOMATIC,
  active,
  CODE,
  click,
  closed,
  correctionPath,
  dialog,
  dryer,
  end,
  enter,
  field,
  interrupted,
  json,
  local,
  openDryer,
  PLACES,
  session,
  start,
  status,
  submit,
  unassigned,
} from "./fixture";

test("a Guest monitors live measurements through interruption without write controls", async () => {
  const { screen, changed, routes, requests } = openDryer({ sessions: [{ ...active, watts: 0 }] }, "guest");
  await click(screen, "View session");
  const details = await dialog(screen, "Drying session");
  expect(details.getByText("0 W")).toBeTruthy();
  expect(details.getByText("48 W")).toBeTruthy();
  routes.set(`GET ${AUTOMATIC}`, json({ ...dryer, sessions: [interrupted] }));
  changed();
  await screen.findByRole("button", { name: "View details" });
  expect(details.queryByText("0 W")).toBeNull();
  expect(details.queryByRole("button", { name: /review|discard|save|correct/i })).toBeNull();
  expect(requests).toEqual([]);
});

test("review lists sessions individually and neither imputes nor saves an interrupted end", async () => {
  const { screen, requests, routes } = openDryer({ sessions: [interrupted, { ...unassigned, id: "second" }] });
  await click(screen, "Review");
  await click(await dialog(screen, "Sessions to review"), /Finish unknown/);
  const review = await dialog(screen, "Review drying session");
  expect(field(review, "Finished").value).toBe("");
  await click(review, "Save session");
  expect((await review.findByRole("alert")).getAttribute("data-error")).toBe("finish");
  await click(review, "Decide later");
  await click(screen, "Review");
  await click(await dialog(screen, "Sessions to review"), /Finish unknown/);
  const reopened = await dialog(screen, "Review drying session");
  const finished = "2026-01-03T15:40:21";
  enter(reopened, "Finished", finished);
  routes.set(`PUT ${correctionPath}`, () => {
    routes.set(`GET ${AUTOMATIC}`, json({ ...dryer, sessions: [session] }));
    return status(204);
  });
  await click(reopened, "Save session");
  await screen.findByRole("button", { name: "Correct session" });
  expect(requests).toEqual([
    {
      method: "PUT",
      path: correctionPath,
      body: {
        revision: session.revision,
        started_at: start,
        ended_at: local(finished),
        spools: [{ code: CODE, started_at: start, ended_at: local(finished) }],
      },
    },
  ]);
});

test("assigning an unassigned run preserves precise timestamps and does not move stock", async () => {
  const { screen, requests, routes } = openDryer({ sessions: [unassigned] });
  await click(screen, "Review");
  await click(await dialog(screen, "Review drying session"), "Add spools");
  const editor = await dialog(screen, "Correct session");
  await click(editor, "Save changes");
  expect((await editor.findByRole("alert")).getAttribute("data-error")).toBe("no_spools");
  await click(editor, "Add a spool");
  const picker = await dialog(screen, "Add a spool to this session");
  enter(picker, "Find a spool", CODE);
  await click(picker, /Aqua Blue/);
  const interval = await dialog(screen, `Aqua Blue · ${CODE}`);
  expect(field(interval, "In from").value).toEndWith(":15");
  expect(field(interval, "Out at").value).toEndWith(":17");
  submit(interval, "Save");
  await editor.findByRole("button", { name: /Whole session/ });
  routes.set(`PUT ${correctionPath}`, status(204));
  await click(editor, "Save changes");
  await closed(screen);
  expect(requests).toEqual([
    {
      method: "PUT",
      path: correctionPath,
      body: {
        revision: session.revision,
        started_at: start,
        ended_at: end,
        spools: session.spools,
      },
    },
  ]);
});

test("repeated visits may be disjoint, but never overlap or exceed the session", async () => {
  const { screen, requests, routes } = openDryer({ sessions: [session] });
  await click(screen, "Correct session");
  const edit = await dialog(screen, "Correct session");
  enter(edit, "Finished", "2026-01-05T18:02:22");
  await click(edit, /Whole session/);
  const first = await dialog(screen, `Aqua Blue · ${CODE}`);
  enter(first, "Out at", "2026-01-06T17:00");
  submit(first, "Save");
  expect((await first.findByRole("alert")).getAttribute("data-error")).toBe("outside_session");
  enter(first, "Out at", "2026-01-03T17:00");
  submit(first, "Save");
  await click(edit, "Add a spool");
  await click(await dialog(screen, "Add a spool to this session"), /Aqua Blue/);
  const second = await dialog(screen, `Aqua Blue · ${CODE}`);
  submit(second, "Save");
  expect((await second.findByRole("alert")).getAttribute("data-error")).toBe("overlap");
  enter(second, "In from", "2026-01-04T12:00");
  submit(second, "Save");
  await waitFor(() => expect(edit.getAllByRole("button", { name: /Part of the session/ })).toHaveLength(2));
  routes.set(`PUT ${correctionPath}`, json({ error: "Check the times" }, 422));
  await click(edit, "Save changes");
  expect((await edit.findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  expect(requests.at(-1)?.body).toMatchObject({
    spools: [
      { code: CODE, started_at: start, ended_at: local("2026-01-03T17:00") },
      { code: CODE, started_at: local("2026-01-04T12:00"), ended_at: local("2026-01-05T18:02:22") },
    ],
  });
  const firstVisit = edit.getAllByRole("button", { name: /Part of the session/ })[0];
  if (!firstVisit) throw new Error("The two visits were not displayed");
  firstVisit.click();
  await click(await dialog(screen, `Aqua Blue · ${CODE}`), "Remove from session");
  await waitFor(() => expect(edit.getAllByRole("button", { name: /Part of the session/ })).toHaveLength(1));
});

test("discard submits the original revision even when a stream delivers a new one", async () => {
  const { screen, requests, routes, changed } = openDryer({ sessions: [session] });
  await click(screen, "Correct session");
  await click(await dialog(screen, "Correct session"), "Discard session");
  const confirm = await dialog(screen, "Discard session?");
  routes.set(`GET ${AUTOMATIC}`, json({ ...dryer, sessions: [{ ...session, revision: "new" }] }));
  routes.set(`DELETE ${correctionPath}`, status(409));
  changed();
  await click(confirm, "Discard session");
  expect((await confirm.findByRole("alert")).getAttribute("data-error")).toBe("conflict");
  expect(confirm.getByRole("button", { name: "Discard session" })).toHaveProperty("disabled", true);
  expect(requests).toEqual([{ method: "DELETE", path: `${correctionPath}?revision=${session.revision}`, body: null }]);
  await click(confirm, "Cancel");
  await click(await dialog(screen, "Correct session"), "Cancel");
  await click(screen, "Correct session");
  await click(await dialog(screen, "Correct session"), "Discard session");
  routes.set(`DELETE ${correctionPath}`, () => {
    routes.set(`GET ${AUTOMATIC}`, json(dryer));
    return status(204);
  });
  await click(await dialog(screen, "Discard session?"), "Discard session");
  await closed(screen);
  expect(requests.at(-1)?.path).toBe(`${correctionPath}?revision=new`);
});

test("a stale refresh preserves the original session while blocking writes, then retries", async () => {
  const { screen, changed, routes, requests } = openDryer({ sessions: [session] });
  await click(screen, "Correct session");
  await click(await dialog(screen, "Correct session"), "Discard session");
  const confirm = await dialog(screen, "Discard session?");
  routes.set(`GET ${AUTOMATIC}`, status(503));
  changed();
  expect((await confirm.findByRole("alert")).getAttribute("data-error")).toBe("out_of_date");
  expect(confirm.getByRole("button", { name: "Discard session" })).toHaveProperty("disabled", true);
  await click(confirm, "Cancel");
  const editor = await dialog(screen, "Correct session");
  expect(editor.getByRole("button", { name: "Save changes" })).toHaveProperty("disabled", true);
  await click(editor, "Cancel");
  expect(screen.getByRole("button", { name: "Correct session" })).toHaveProperty("disabled", true);
  routes.set(`GET ${AUTOMATIC}`, json({ ...dryer, sessions: [interrupted] }));
  await click(screen, "Try again");
  await screen.findByRole("button", { name: "Review" });
  expect(screen.queryByRole("alert")).toBeNull();
  expect(requests).toEqual([]);
});

test("an interrupted session can correct existing participation even when stock cannot be read", async () => {
  const { screen, routes, requests } = openDryer({ sessions: [interrupted] });
  routes.set(`GET ${PLACES}`, status(503));
  await click(screen, "Review");
  await click(await dialog(screen, "Review drying session"), "Edit times and spools");
  const editor = await dialog(screen, "Correct session");
  expect((await editor.findByRole("alert")).getAttribute("data-error")).toBe("unread_stock");
  expect(editor.getByRole("button", { name: "Add a spool" })).toHaveProperty("disabled", true);
  enter(editor, "Started", "2026-01-03T12:00:01");
  enter(editor, "Finished", "2026-01-03T12:00:10");
  routes.set(`PUT ${correctionPath}`, status(204));
  await click(editor, "Save changes");
  await closed(screen);
  expect(requests.at(-1)?.body).toMatchObject({
    spools: [{ code: CODE, started_at: local("2026-01-03T12:00:01"), ended_at: local("2026-01-03T12:00:10") }],
  });
});

test("shrinking the session allows invalid visits to be repaired one at a time", async () => {
  const started_at = "2026-01-02T00:00:00Z";
  const ended_at = "2026-01-06T00:00:00Z";
  const spools = [CODE, "B3XR9"].map((code) => ({ code, started_at: "2026-01-03T10:00:00Z", ended_at }));
  const { screen } = openDryer({ sessions: [{ ...session, started_at, ended_at, spools }] });
  await click(screen, "Correct session");
  const editor = await dialog(screen, "Correct session");
  enter(editor, "Finished", "2026-01-05T00:00");
  for (const { code } of spools) {
    await click(editor, new RegExp(code));
    const name = code === CODE ? `Aqua Blue · ${code}` : `Black · ${code}`;
    const visit = await dialog(screen, name);
    enter(visit, "Out at", "2026-01-04T12:00");
    submit(visit, "Save");
    await closed(screen, name);
  }
});

test("changing dryer while a read is in flight never opens the earlier dryer's session", async () => {
  const pending = Promise.withResolvers<ReturnType<typeof json>>();
  const { screen, shown, routes } = openDryer();
  routes.set(`GET ${AUTOMATIC}`, () => pending.promise);
  await shown.updateComplete;
  const other = "DR6";
  routes.set(`GET /api/filament/automatic-drying/${other}`, json(dryer));
  shown.code = other;
  shown.name = "Second dryer";
  await screen.findByRole("button", { name: "Plan a session" });
  pending.resolve(json({ ...dryer, sessions: [active] }));
  await click(screen, "Plan a session");
  await screen.findByRole("dialog", { name: "Plan a drying session", description: "Second dryer" });
  expect(screen.queryAllByRole("button", { name: "View session" })).toHaveLength(0);
});

test("losing access closes an open correction and drops the old detector's data", async () => {
  const { screen, runtime, requests } = openDryer({ sessions: [session] });
  await click(screen, "Correct session");
  await dialog(screen, "Correct session");
  runtime.setSession(null);
  await closed(screen);
  expect(screen.queryAllByRole("region", { name: "Drying sessions" })).toHaveLength(0);
  expect(requests).toEqual([]);
});
