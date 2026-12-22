import { expect, test } from "bun:test";
import { fireEvent, render, screen, waitFor } from "../../../__tests__/as-admin";
import { render as member } from "../../../__tests__/as-member";
import { nth } from "../../../__tests__/items";
import { People } from "../section";
import { changes, workshop } from "./workshop";

const ada = {
  id: "ada",
  name: "Ada",
  workshop_role: "admin",
  printer_ids: null,
  sign_ins: ["Sandbox"],
  passkeys: [],
  access_version: 1,
};
const grace = { ...ada, id: "grace", name: "Grace", workshop_role: "member", access_version: 3 };
const list = { you: "ada", people: [ada, grace], invites: [] };
const save = "PUT /api/people/grace/access";
const all = /All local printers/;

async function edit(name = "Grace") {
  render(<People />);
  fireEvent.click(await screen.findByRole("button", { name: `Change access for ${name}` }));
}

test("restricting a Member sends the selected local printers and the roster version", async () => {
  const api = workshop(list);
  api.route("GET /api/printers", {
    body: [
      { id: "a", name: "Core" },
      { id: "b", name: "U1" },
    ],
  });
  changes(api, save, { status: 204 }, { ...list, people: [ada, { ...grace, printer_ids: ["b"], access_version: 4 }] });
  await edit();
  fireEvent.click(screen.getByLabelText(all));
  expect(screen.getByText(/No printers selected/)).toBeTruthy();
  fireEvent.click(await screen.findByLabelText("Core"));
  fireEvent.click(screen.getByLabelText("U1"));
  fireEvent.click(screen.getByLabelText("Core"));
  fireEvent.click(screen.getByText("Save access"));
  await screen.findByText("Change access for Grace");
  expect(nth(api.sent("PUT", "/api/people/grace/access"), 0).body).toEqual({
    role: "member",
    version: 3,
    printer_ids: ["b"],
  });
});

test("a failed printer list does not broaden access; cancellation does not write", async () => {
  const api = workshop({ ...list, people: [ada, { ...grace, printer_ids: [] }] });
  await edit();
  await screen.findByText(/Could not load printers/);
  fireEvent.click(screen.getByLabelText(all));
  fireEvent.change(screen.getByLabelText("Workshop role"), { target: { value: "suspended" } });
  expect(screen.getByText(/Cannot sign in/)).toBeTruthy();
  fireEvent.click(screen.getByText("Cancel"));
  expect(api.sent("PUT", "/api/people/grace/access")).toHaveLength(0);
});

test("a conflict refreshes the roster and the next edit uses the new grant version", async () => {
  const api = workshop(list);
  api.route("GET /api/printers", { body: [] });
  changes(
    api,
    save,
    { status: 409, body: { error: "Access changed." } },
    {
      ...list,
      people: [ada, { ...grace, access_version: 4, printer_ids: [] }],
    },
  );
  await edit();
  fireEvent.click(screen.getByText("Save access"));
  fireEvent.click(await screen.findByText("Change access for Grace"));
  expect(screen.getByText("Access changed.")).toBeTruthy();
  expect(screen.getByText(/No printers selected/)).toBeTruthy();
  api.route(save, { status: 204 });
  fireEvent.click(screen.getByText("Save access"));
  await screen.findByText("Change access for Grace");
  expect(nth(api.sent("PUT", "/api/people/grace/access"), 1).body).toEqual({
    role: "member",
    version: 4,
    printer_ids: [],
  });
});

test("last Admin and unconfirmed changes are not presented as saved", async () => {
  const api = workshop(list);
  api.route("PUT /api/people/ada/access", { status: 409, body: { error: "Keep at least one Admin who can sign in." } });
  await edit("Ada");
  fireEvent.change(screen.getByLabelText("Workshop role"), { target: { value: "suspended" } });
  fireEvent.click(screen.getByText("Save access"));
  await screen.findByText(/Keep at least one Admin/);
  api.route("PUT /api/people/ada/access", () => Promise.reject(new Error("offline")));
  fireEvent.click(screen.getByText("Save access"));
  await screen.findByText(/Could not confirm access/);
});

test("a successful change to your own access requires a new sign-in", async () => {
  const next = "/settings?category=workshop#people";
  window.history.replaceState(null, "", next);
  const api = workshop(list);
  api.route("PUT /api/people/ada/access", { status: 204 });
  await edit("Ada");
  fireEvent.change(screen.getByLabelText("Workshop role"), { target: { value: "member" } });
  fireEvent.click(screen.getByText("Save access"));
  await waitFor(() => expect(api.navigations()).toEqual([`/login?next=${encodeURIComponent(next)}`]));
});

test("Members see only their devices and can save their own recovery code", async () => {
  const api = workshop({ ...list, you: "grace" });
  api.route("POST /api/people/grace/recovery-code", { status: 201, body: { code: "example", expires_at: null } });
  member(<People />);
  fireEvent.click(await screen.findByText("Recovery code"));
  expect((await screen.findByRole("status")).textContent).toContain("Save this recovery code offline");
  expect(screen.queryByText(/Ada|Create invite code|Change access for/)).toBeNull();
  fireEvent.click(screen.getByText("Done"));
  expect(screen.queryByText("example")).toBeNull();
});
