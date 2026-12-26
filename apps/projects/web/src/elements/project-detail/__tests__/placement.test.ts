import { afterEach, expect, test } from "bun:test";
import { fireEvent, waitFor } from "@testing-library/dom";
import { cleanupProjectsFixture } from "../../../screen/__tests__/fixture";
import type { Assessment, Policy, Status } from "../placement/api";
import { detail, fixture, project } from "./fixture";

afterEach(cleanupProjectsFixture);

const path = `${detail}/placement`;
const read = `GET ${path}`;
const write = `POST ${path}`;
const current = { id: "workshop", revision: "a", name: "Workshop Library", available: true };
const destination = { ...current, id: "archive", name: "Archive" };
const rule: Policy = {
  id: "first",
  name: "Local first",
  revision: "third",
  transition: { destination, trigger: "age_ns", value: "2592000000000000" },
};
const offline: Policy = {
  id: "second",
  name: "Space saver",
  revision: "latest",
  transition: {
    destination: { ...destination, available: false },
    trigger: "available_bytes_at_most",
    value: "1073741824",
  },
};
const empty: Status = { current, policies: [rule, offline], location_revision: "one", assignment: null, receipt: null };
const chosen = { location_revision: "one", previous: null, policy_id: "first", policy_revision: "third" };
const assessment: Assessment = {
  current,
  rule,
  latest_save: "2026-03-20T00:00:00Z",
  review: "whole-selection",
  impact: { kind: "would_move", versions: 12, charge_bytes: "3435973837" },
};
const assignment = { operation: "abc", policy_id: "first", policy_revision: "third" };
const receipt = {
  assignment,
  policy_name: "Local first",
  destination: null,
  blocked_step: null,
  switched: false,
  stale: false,
};
const approved: Status = { ...empty, assignment, receipt };

async function open(status: Status = empty) {
  const api = fixture({ routes: { [read]: { body: status }, [write]: { body: assessment } } });
  const click = async (name: RegExp | string) => fireEvent.click(await api.ui.findByRole("button", { name }));
  const state = (kind: string) => waitFor(() => expect(api.ui.getByRole("region").dataset["placement"]).toBe(kind));
  await click("Placement");
  return { ...api, click, state };
}

test("Library readers get neither a manual move nor access to the placement picker", async () => {
  const { ui } = fixture({ record: { ...project, can_move: false } });
  await ui.findByRole("heading", { name: project.title });
  expect(ui.queryByRole("button", { name: "Placement" })).toBeNull();
  expect(ui.queryByRole("button", { name: "Move project" })).toBeNull();
});

test("a writer downgraded on return to the project loses both placement and manual move actions", async () => {
  const { click, route, ui } = await open();
  route(`GET ${detail}`, { body: { ...project, can_move: false, title: "Read only fixture" } });
  await click("Back to project");
  await ui.findByRole("heading", { name: "Read only fixture" });
  expect(ui.queryByRole("button", { name: "Placement" })).toBeNull();
  expect(ui.queryByRole("button", { name: "Move project" })).toBeNull();
});

test("a lost withdrawal acknowledgement checks for a replacement without retrying it", async () => {
  const { state, click, route, sent, ui } = await open(approved);
  route(write, { status: 503 });
  await click("Withdraw approval");
  await click("Confirm withdrawal");
  await state("unconfirmed");
  const next = { ...assignment, operation: "different" };
  route(read, {
    body: { ...approved, assignment: next, receipt: { ...receipt, assignment: next, blocked_step: "preview" } },
  });
  await click("Check status");
  await state("blocked");
  expect(ui.getByRole("alert").dataset["error"]).toBe("preview");
  expect(ui.getByText("different").hidden).toBe(false);
  expect(ui.queryByRole("button", { name: "Retry withdrawal" })).toBeNull();
  expect(sent("POST", path).map((r) => r.body)).toEqual([{ action: "withdraw", operation: "abc" }]);
});

test("a no-transition rule offers stay, but another rule's response cannot enable approval", async () => {
  const local = { ...rule, transition: null };
  const { click, state, ui, route } = await open({ ...empty, policies: [local] });
  await click("Choose policy");
  route(write, { body: { ...assessment, rule: local, impact: { kind: "stay" } } });
  await click(/Local first/);
  await state("stay");
  await click("Cancel");
  await click("Choose policy");
  route(write, { body: { ...assessment, rule: offline } });
  await click(/Local first/);
  await state("failed");
  expect(ui.queryByRole("button", { name: "Approve placement" })).toBeNull();
});

test("a writer reviews the entire estimate and approves only the server's reviewed selection", async () => {
  const { click, state, ui, route, sent } = await open();
  await click("Choose policy");
  expect(ui.getByRole("button", { name: /Space saver/ }).hasAttribute("disabled")).toBe(true);
  await click(/Local first/);
  await state("would_move");
  const estimate = ui.getByRole("status");
  expect(estimate.dataset["versions"]).toBe("12");
  expect(estimate.dataset["bytes"]).toBe("3435973837");
  expect(sent("POST", path).map((r) => r.body)).toEqual([{ action: "preview", choice: chosen }]);
  route(read, { body: approved });
  route(write, { status: 204 });
  await click("Approve placement");
  await state("approved");
  expect(sent("POST", path).at(-1)?.body).toEqual({ action: "approve", choice: chosen, review: "whole-selection" });
  await click("Back to project");
  expect((await ui.findByRole("button", { name: "Move project" })).hasAttribute("disabled")).toBe(false);
});

test("an interrupted withdrawal can release the matching holds but cannot authorize another move", async () => {
  const { state, click, route, ui, sent } = await open({ ...empty, receipt });
  await state("interrupted");
  expect(ui.queryByRole("button", { name: "Choose policy" })).toBeNull();
  await click("Retry withdrawal");
  await click("Cancel");
  await click("Retry withdrawal");
  route(write, { status: 204 });
  route(read, { body: empty });
  await click("Confirm withdrawal");
  await state("none");
  expect(sent("POST", path).map((r) => r.body)).toEqual([{ action: "withdraw", operation: "abc" }]);
});

test("a lost approval reply reconciles the receipt and does not withdraw a replaced operation", async () => {
  const { state, click, route, sent } = await open();
  await click("Choose policy");
  await click(/Local first/);
  route(write, () => {
    throw new Error("connection lost");
  });
  await click("Approve placement");
  await state("unconfirmed");
  route(read, { body: { ...approved, receipt: { ...receipt, assignment: { ...assignment, operation: "old" } } } });
  await click("Check status");
  await click("Review again");
  route(write, { body: { ...assessment, impact: { kind: "stay" } } });
  await click(/Local first/);
  await state("stay");
  expect(sent("POST", path).at(-1)?.body).toEqual({ action: "preview", choice: { ...chosen, previous: "abc" } });
  await click("Cancel");
  await click("Withdraw approval");
  route(write, { status: 409 });
  await click("Confirm withdrawal");
  await state("changed");
  expect(sent("POST", path).at(-1)?.body).toEqual({ action: "withdraw", operation: "abc" });
});

test("an admitted or blocked operation is not a switch, and a post-switch outage is never a retry", async () => {
  const admitted = { ...receipt, destination };
  const { state, click, route, ui } = await open({ ...approved, receipt: admitted });
  await state("admitted");
  route(read, { body: { ...approved, receipt: { ...admitted, blocked_step: "copy" } } });
  await click("Check status");
  await state("incomplete");
  expect(ui.getByRole("alert").dataset["error"]).toBe("copy");
  const moved = { ...approved, current: destination, receipt: { ...admitted, switched: true } };
  route(read, { body: { ...moved, current: { ...destination, available: false } } });
  await click("Check status");
  await state("outage");
  expect(ui.queryByRole("button", { name: "Withdraw approval" })).toBeNull();
  expect(ui.queryByRole("button", { name: "Choose policy" })).toBeNull();
  route(read, { body: moved });
  await click("Check status");
  await state("switched");
});

test("a changed selection and a blocked preview require fresh review, never an approval retry", async () => {
  const { state, click, route, ui } = await open({ ...approved, receipt: { ...receipt, stale: true } });
  await state("stale");
  await click("Review again");
  route(write, {
    body: { ...assessment, review: null, impact: { kind: "blocked", location_id: "archive", reason: "capacity" } },
  });
  await click(/Local first/);
  expect((await ui.findByRole("alert")).dataset["error"]).toBe("capacity");
  expect(ui.queryByRole("button", { name: "Approve placement" })).toBeNull();
  await click("Back to placement");
  await click("Review again");
  route(write, { body: { ...assessment, review: null } });
  await click(/Local first/);
  await state("failed");
  expect(ui.queryByRole("button", { name: "Approve placement" })).toBeNull();
});

test("when access is lost the status and private project details disappear", async () => {
  const { state, click, route, ui } = await open();
  await click("Choose policy");
  await click(/Local first/);
  route(write, { status: 404 });
  await click("Approve placement");
  await state("denied");
  expect(ui.queryByText(project.title)).toBeNull();
  expect(ui.queryByRole("button")).toBeNull();
});

test("an invalid switch receipt cannot replace a failed read with apparent success", async () => {
  const { state, click, route, ui } = await open({ ...empty, policies: [] });
  await click("Choose policy");
  expect(ui.getAllByRole("button")).toHaveLength(1);
  route(read, { body: { ...approved, receipt: { ...receipt, switched: true } } });
  await click("Cancel");
  await state("failed");
  route(read, { status: 403 });
  await click("Check status");
  await state("denied");
  expect(ui.queryByText(project.title)).toBeNull();
});

test("cancelling a pending preview prevents its late response from opening approval", async () => {
  const { state, click, route, root, ui } = await open();
  const held = Promise.withResolvers<{ body: Assessment }>();
  route(write, () => held.promise);
  await click("Choose policy");
  await click(/Local first/);
  await state("pending");
  fireEvent.keyDown(ui.getByRole("button", { name: "Cancel" }), { key: "Escape" });
  held.resolve({ body: assessment });
  await root.updateComplete;
  expect(ui.queryByRole("button", { name: "Approve placement" })).toBeNull();
  expect((await ui.findByRole("button", { name: "Placement" })).getAttribute("type")).toBe("button");
});
