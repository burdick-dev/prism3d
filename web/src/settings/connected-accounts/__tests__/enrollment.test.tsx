import { expect, test } from "bun:test";
import { act, screen, within } from "@testing-library/react";
import { nth } from "../../../__tests__/items";
import { callback, home, open, path, read, saved, target } from "./fixtures";

const personal = { id: "1", organization_id: null };
const org = { id: "1", organization_id: "42" };
const personalPass = { ...personal, status: "passed", proof: "desk-review" };
const orgPass = { ...org, status: "passed", proof: "lab-review" };
const local = { local_id: "15a66a03-93da-47e1-a546-33cb52f554bf", local_name: "Shared XL" };
const desk = { ...personal, name: "Desk", model: "XL", online: true, state: null };
const lab = { ...desk, ...org, name: "Lab" };
const added = { ...desk, name: "Garage", id: "2", already_added: true };
const check = `${path}/test-printers`;
const enroll = `${path}/enroll`;
const button = (name: string | RegExp) => screen.getByRole("button", { name });

async function review() {
  const { api, show, user } = open({ body: saved }, callback);
  api.route(`POST ${path}/printers`, { body: { printers: [desk, lab, added], truncated: false } });
  show();
  await user.click(await screen.findByRole("button", { name: "Review printers" }));
  return { api, user };
}

test("only passing printers go to a separate confirmation, with trimmed edits scoped to the organization", async () => {
  const { api, user } = await review();
  expect(screen.getByText(/Already added/)).toBeTruthy();
  expect(screen.queryByRole("checkbox", { name: /Garage/ })).toBeNull();
  expect(button("Test selected")).toHaveProperty("disabled", true);
  await user.click(button("Select all available"));
  api.route(`POST ${check}`, {
    body: {
      results: [{ ...personal, status: "offline" }, orgPass],
    },
  });
  await user.click(button("Test selected"));
  expect(await screen.findByText(/1 of 2 printers passed/)).toBeTruthy();
  expect(nth(api.sent("POST", check), 0).body).toEqual({ ...target, printers: [personal, org] });
  await user.click(button("Continue with 1 printer"));
  const group = within(screen.getByRole("group", { name: /Lab.*42/ }));
  const name = group.getByRole("textbox", { name: "Printer name" });
  const location = group.getByRole("textbox", { name: /Location/ });
  expect(name).toHaveProperty("maxLength", 256);
  expect(location).toHaveProperty("maxLength", 80);
  await user.clear(name);
  await user.type(name, "  ");
  expect(button("Review")).toHaveProperty("disabled", true);
  await user.type(name, "Studio ");
  await user.type(location, "  Loft ");
  await user.click(button("Review"));
  expect(screen.getByText("Studio")).toBeTruthy();
  expect(screen.getByText(/Loft.*Garage Prusa.*42/)).toBeTruthy();
  expect(screen.getByText("Not added")).toBeTruthy();
  expect(screen.getByText("Desk")).toBeTruthy();
  await user.click(button("Back"));
  expect(screen.getByRole<HTMLInputElement>("textbox", { name: "Printer name" }).value.trim()).toBe("Studio");
  await user.click(button("Review"));
  expect(api.sent("POST", enroll)).toHaveLength(0);
  api.route(`POST ${enroll}`, { status: 204 });
  await user.click(button("Add 1 printer"));
  expect(await screen.findByText(/1 printer added for your profile/)).toBeTruthy();
  expect(nth(api.sent("POST", enroll), 0).body).toEqual({
    ...target,
    printers: [{ ...org, name: "Studio", location: "Loft", proof: orgPass.proof }],
  });
  expect(screen.getByRole("link", { name: "Done" }).getAttribute("href")).toBe("/");
  expect(screen.queryByRole("button", { name: "Add 1 printer" })).toBeNull();
});

test("retry targets only failed checks and retains passes, even across a transport failure", async () => {
  const { api, user } = await review();
  await user.click(button("Select all available"));
  api.route(`POST ${check}`, {
    body: {
      results: [personalPass, { ...org, status: "unavailable" }],
    },
  });
  await user.click(button("Test selected"));
  expect(await screen.findByText(/Failed.*unavailable/i)).toBeTruthy();
  api.route(`POST ${check}`, { status: 429 });
  await user.click(button("Retry failed check"));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("limited");
  api.route(`POST ${check}`, { body: { results: [orgPass] } });
  await user.click(button("Retry failed check"));
  await user.click(await screen.findByRole("button", { name: "Continue with 2 printers" }));
  expect(api.sent("POST", check).at(-1)?.body).toEqual({ ...target, printers: [org] });
  await user.click(button("Review"));
  api.route(`POST ${enroll}`, { status: 204 });
  await user.click(button("Add 2 printers"));
  expect(await screen.findByText(/2 printers added for your profile/)).toBeTruthy();
  expect(nth(api.sent("POST", enroll), 0).body).toEqual({
    ...target,
    printers: [
      { ...personal, name: "Desk", location: null, proof: personalPass.proof },
      { ...org, name: "Lab", location: null, proof: orgPass.proof },
    ],
  });
});

test("a duplicate discovered on test is neither retryable nor selectable on Back", async () => {
  const { api, user } = await review();
  await user.click(screen.getByRole("checkbox", { name: /Lab/ }));
  api.route(`POST ${check}`, { body: { results: [{ ...org, status: "already_added" }] } });
  await user.click(button("Test selected"));
  expect(await screen.findByText(/0 of 1 printer passed/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Retry|Continue/ })).toBeNull();
  await user.click(button("Back"));
  expect(screen.queryByRole("checkbox", { name: /Lab/ })).toBeNull();
  expect(button("Test selected")).toHaveProperty("disabled", true);
  await user.click(button("Select all available"));
  api.route(`POST ${check}`, { body: { results: [{ ...personal, status: "offline" }] } });
  await user.click(button("Test selected"));
  expect(api.sent("POST", check).at(-1)?.body).toEqual({ ...target, printers: [personal] });
  expect(await screen.findByText(/Failed.*offline/i)).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Continue/ })).toBeNull();
});

test("a mixed review links only verified hardware and keeps private edits separate from the shared name", async () => {
  const { api, user } = await review();
  await user.click(button("Select all available"));
  api.route(`POST ${check}`, { body: { results: [personalPass, { ...orgPass, ...local }] } });
  await user.click(button("Test selected"));
  await user.click(await screen.findByRole("button", { name: "Continue with 2 printers" }));
  const group = within(screen.getByRole("group", { name: /Lab.*42/ }));
  expect(group.getByText("Link to Shared XL")).toBeTruthy();
  await user.type(group.getByRole("textbox", { name: "Printer name" }), " copy");
  await user.click(button("Review"));
  expect(screen.getByText("Link to Shared XL")).toBeTruthy();
  expect(screen.getByText(/one card.*workshop.*unchanged.*account.*camera.*private.*no new history/i)).toBeTruthy();
  expect(api.sent("POST", enroll)).toEqual([]);
  api.route(`POST ${enroll}`, { status: 204 });
  await user.click(button("Add 1 printer and link 1 printer"));
  expect(await screen.findByRole("link", { name: "Done" })).toBeTruthy();
  expect(nth(api.sent("POST", enroll), 0).body).toEqual({
    ...target,
    printers: [
      { ...personal, proof: personalPass.proof, name: "Desk", location: null },
      { ...org, proof: orgPass.proof, name: "Lab copy", location: null, local_id: local.local_id },
    ],
  });
});

test("two passes for the same local printer require a narrower selection, even after retry", async () => {
  const { api, user } = await review();
  await user.click(button("Select all available"));
  const results = [
    { ...personalPass, ...local },
    { ...org, status: "offline" },
  ];
  api.route(`POST ${check}`, { body: { results } });
  await user.click(button("Test selected"));
  api.route(`POST ${check}`, { body: { results: [{ ...orgPass, ...local }] } });
  await user.click(await screen.findByRole("button", { name: "Retry failed check" }));
  expect(await screen.findByText(/test one at a time/i)).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Continue/ })).toBeNull();
  await user.click(button("Back"));
  await user.click(screen.getByRole("checkbox", { name: /Desk/ }));
  await user.click(button("Test selected"));
  expect(await screen.findByRole("button", { name: "Continue with 1 printer" })).toBeTruthy();
});

test("distinct shared printers are reviewed and linked together across organizations", async () => {
  const { api, user } = await review();
  const other = { local_id: "2fe99996-b855-45d0-b81d-3529b4c785aa", local_name: "Shared MK4" };
  const results = [
    { ...personalPass, ...local },
    { ...orgPass, ...other },
  ];
  api.route(`POST ${check}`, { body: { results } });
  await user.click(button("Select all available"));
  await user.click(button("Test selected"));
  await user.click(await screen.findByRole("button", { name: "Continue with 2 printers" }));
  await user.click(button("Review"));
  expect(screen.getByText("Link to Shared XL")).toBeTruthy();
  expect(screen.getByText("Link to Shared MK4")).toBeTruthy();
  const pending = Promise.withResolvers<{ status: number }>();
  api.route(`POST ${enroll}`, () => pending.promise);
  await user.click(button("Link 2 printers"));
  expect(button("Linking…")).toHaveProperty("disabled", true);
  await act(async () => pending.resolve({ status: 204 }));
  expect(await screen.findByText("Linked to Shared XL")).toBeTruthy();
  expect(screen.getByText("Linked to Shared MK4")).toBeTruthy();
  expect(nth(api.sent("POST", enroll), 0).body).toEqual({
    ...target,
    printers: [
      { ...personal, proof: personalPass.proof, name: "Desk", location: null, local_id: local.local_id },
      { ...org, proof: orgPass.proof, name: "Lab", location: null, local_id: other.local_id },
    ],
  });
});

test.each([
  { results: [] },
  { results: [orgPass] },
  { results: [{ ...personal, status: "passed" }] },
  { results: [{ ...personal, status: "ok" }] },
  { results: [{ ...personalPass, ...local, proof: " " }] },
  { results: [{ ...personalPass, local_id: local.local_id }] },
  { results: [{ ...personalPass, local_name: local.local_name }] },
  { results: [{ ...personalPass, ...local, local_id: "not-a-uuid" }] },
  { results: [{ ...personalPass, ...local, local_id: [local.local_id] }] },
  { results: [{ ...personalPass, ...local, local_name: "   " }] },
  { results: [{ ...personalPass, ...local, local_name: {} }] },
  { results: [{ ...personalPass, local_id: null, local_name: null }] },
  { results: [{ ...personal, ...local, status: "offline" }] },
])("an incomplete, mismatched or unknown result never permits confirmation (%j)", async ({ results }) => {
  const { api, user } = await review();
  await user.click(screen.getByRole("checkbox", { name: /Desk/ }));
  api.route(`POST ${check}`, { body: { results } });
  await user.click(button("Test selected"));
  expect(await screen.findByRole("alert")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Continue/ })).toBeNull();
  expect(button("Test selected")).toHaveProperty("disabled", false);
});

test("a conflict while adding discards passed tests and requires a fresh review", async () => {
  const { api, user } = await review();
  await user.click(screen.getByRole("checkbox", { name: /Desk/ }));
  api.route(`POST ${check}`, { body: { results: [personalPass] } });
  await user.click(button("Test selected"));
  await user.click(await screen.findByRole("button", { name: "Continue with 1 printer" }));
  await user.click(button("Back"));
  await user.click(button("Continue with 1 printer"));
  await user.click(button("Review"));
  const pending = Promise.withResolvers<{ status: number }>();
  api.route(`POST ${enroll}`, () => pending.promise);
  await user.click(button("Add 1 printer"));
  expect(button(/Adding/)).toHaveProperty("disabled", true);
  await act(async () => pending.resolve({ status: 409 }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("printers_changed");
  expect(screen.queryByRole("button", { name: /Add 1 printer|Continue/ })).toBeNull();
  api.route(`POST ${path}/printers`, { body: { printers: [added], truncated: false } });
  await user.click(button("Retry printer check"));
  await user.click(await screen.findByRole("button", { name: "Review printers" }));
  expect(screen.getByText(/Already added/)).toBeTruthy();
  expect(screen.queryByRole("checkbox")).toBeNull();
});

test("a different account revision cannot inherit a test pass", async () => {
  const { api, user } = await review();
  await user.click(screen.getByRole("checkbox", { name: /Desk/ }));
  api.route(`POST ${check}`, { body: { results: [personalPass] } });
  api.route(read, { body: { ...saved, connections: [home] } });
  await user.click(button("Test selected"));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(screen.queryByText("Desk")).toBeNull();
  expect(screen.queryByRole("button", { name: /Continue/ })).toBeNull();
});

test("a failed enrollment never claims success and keeps the edits for correction", async () => {
  const { api, user } = await review();
  await user.click(screen.getByRole("checkbox", { name: /Desk/ }));
  api.route(`POST ${check}`, { body: { results: [personalPass] } });
  await user.click(button("Test selected"));
  await user.click(await screen.findByRole("button", { name: "Continue with 1 printer" }));
  await user.type(screen.getByRole("textbox", { name: /Location/ }), "Workshop");
  await user.click(button("Review"));
  api.route(`POST ${enroll}`, { status: 422, body: { error: "private text" } });
  await user.click(button("Add 1 printer"));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("selection");
  expect(screen.queryByText(/private text|added for your profile/)).toBeNull();
  await user.click(button("Back"));
  expect(screen.getByRole("textbox", { name: /Location/ })).toHaveProperty("value", "Workshop");
  await user.click(button("Review"));
  api.route(`POST ${enroll}`, { status: 200 });
  await user.click(button("Add 1 printer"));
  expect(await screen.findByRole("alert")).toBeTruthy();
  expect(screen.queryByRole("link", { name: "Done" })).toBeNull();
  api.route(`POST ${enroll}`, { status: 401 });
  await user.click(button("Add 1 printer"));
  expect(await screen.findByText(/Sign in to Prism3D first/)).toBeTruthy();
  expect(screen.queryByText(/Workshop · Through/)).toBeNull();
});

test.each([
  { printers: [desk, desk] },
  { printers: [{ ...desk, already_added: "false" }] },
  { printers: [{ ...desk, id: "" }] },
  { printers: [{ ...desk, organization_id: " " }] },
])("discovery cannot offer malformed or duplicate identities (%j)", async (body) => {
  const { api, show } = open({ body: saved }, callback);
  api.route(`POST ${path}/printers`, { body: { ...body, truncated: false } });
  show();
  expect(await screen.findByRole("alert")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Review printers" })).toBeNull();
});
