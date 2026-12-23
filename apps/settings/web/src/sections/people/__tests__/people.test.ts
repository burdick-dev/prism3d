import { afterEach, expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import type { SectionContext } from "../../../../../../../shared/web/src/settings";
import {
  cleanup,
  click,
  enter,
  place,
  runtime,
  screen,
  settings,
  signInReturn,
  status,
  submit,
} from "../../sign-in/__tests__/fixture";
import { SettingsPeople } from "../people";
import type { Invite, Person } from "../roster";

afterEach(cleanup);

const created = "2026-12-01T12:00:00Z";
const passkey = (id: string, label: string) => ({ id, label, created_at: created, last_used_at: null });
const ada: Person = {
  id: "ada",
  name: "Ada",
  workshop_role: "admin",
  suspended: false,
  printer_ids: null,
  access_version: 1,
  sign_ins: [],
  passkeys: [passkey("key1", "Laptop"), passkey("key2", "Phone")],
};
const grace: Person = {
  ...ada,
  id: "grace",
  name: "Grace",
  workshop_role: "member",
  passkeys: [passkey("key3", "Grace's laptop")],
  access_version: 3,
  printer_ids: [],
};
const list = (people = [ada, grace], invites: Invite[] = [], you = "ada") => Response.json({ you, people, invites });

function mount(context: SectionContext) {
  const element = document.createElement("settings-people");
  if (!(element instanceof SettingsPeople)) throw new Error("People is not registered");
  element.settings = context;
  return place(element);
}

test("Admin edits a versioned Member grant only over installed printers", async () => {
  let member = grace;
  let submitted: unknown;
  const context = settings(async (url, init) => {
    if (url === "/api/people") return list([ada, member]);
    if (url === "/api/printers") return Response.json([{ id: "printer-a", name: "Core" }]);
    if (url === "/api/people/grace/access" && typeof init.body === "string") {
      submitted = JSON.parse(init.body);
      member = { ...grace, printer_ids: ["printer-a"], access_version: 4 };
      return status(204);
    }
    return status(404);
  });
  const people = mount(context);
  await click("Change access for Grace");
  fireEvent.click(await screen.findByRole("checkbox", { name: "Core" }));
  people.settings = { ...context, visible: false };
  await people.updateComplete;
  people.settings = context;
  await people.updateComplete;
  expect(screen.getByRole("checkbox", { name: "Core", checked: true })).toBeInstanceOf(HTMLInputElement);
  await click("Save access");
  await screen.findByRole("button", { name: "Change access for Grace" });
  expect(submitted).toEqual({ role: "member", version: 3, printer_ids: ["printer-a"] });
});

test("standalone Projects without Printers never looks up printers or grants future printers", async () => {
  const submitted = Promise.withResolvers<unknown>();
  const requests: string[] = [];
  mount(
    settings(
      async (url, init) => {
        requests.push(url);
        if (url === "/api/people") return list([ada, { ...grace, printer_ids: null }]);
        if (url === "/api/people/grace/access" && typeof init.body === "string") {
          submitted.resolve(JSON.parse(init.body));
          return status(204);
        }
        return status(404);
      },
      { installed: [{ id: "projects", settingsSections: [] }] },
    ),
  );
  await click("Change access for Grace");
  expect(screen.getByRole("combobox", { name: "Workshop role" })).toBeInstanceOf(HTMLSelectElement);
  expect(screen.queryByRole("checkbox", { name: /All local printers/ })).toBeNull();
  await click("Save access");
  expect(await submitted.promise).toEqual({ role: "member", version: 3, printer_ids: [] });
  expect(requests).not.toContainEqual("/api/printers");
});

test("Members see only their own devices and can dismiss a recovery code", async () => {
  mount(
    settings(
      async (url) => {
        if (url === "/api/people") return list([ada, grace], [], "grace");
        if (url === "/api/people/grace/recovery-code")
          return Response.json({ code: "pretend-code", expires_at: null }, { status: 201 });
        return status(404);
      },
      {},
      { role: "member", version: 3, profile: "grace", printer_ids: [] },
    ),
  );
  await click("Recovery code");
  const recovery = await screen.findByRole("status");
  expect(recovery.dataset["code"]).toBe("recovery");
  expect(within(recovery).getByRole("code").textContent).toBe("pretend-code");
  expect(screen.queryByRole("article", { name: "Ada" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Create invite code" })).toBeNull();
  await click("Done");
  await waitFor(() => expect(screen.queryByRole("status")).toBeNull());
});

test("a failed rename keeps the draft and a successful retry shows the saved passkey", async () => {
  let saved = ada;
  let refused = true;
  mount(
    settings(async (url) => {
      if (url === "/api/people") return list([saved, grace]);
      if (url === "/api/people/passkeys/key2") {
        if (refused) return status(400);
        saved = { ...ada, passkeys: [passkey("key1", "Laptop"), passkey("key2", "Work phone")] };
        return status(204);
      }
      return status(404);
    }),
  );
  const own = await screen.findByRole("list", { name: "Ada's passkeys" });
  expect(screen.queryByRole("list", { name: "Grace's passkeys" })).toBeNull();
  const phone = within(own).getByRole("listitem", { name: "Phone" });
  fireEvent.click(within(phone).getByRole("button", { name: "Rename" }));
  await screen.findByRole("textbox", { name: "Passkey name" });
  enter("Passkey name", "Work phone");
  await submit("Save");
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("bad_label");
  const field = screen.getByRole("textbox", { name: "Passkey name" });
  expect(field instanceof HTMLInputElement && field.value).toBe("Work phone");
  refused = false;
  await submit("Save");
  await screen.findByRole("listitem", { name: "Work phone" });
  expect(screen.queryByRole("textbox", { name: "Passkey name" })).toBeNull();
});

test("a confirmed invite withdrawal removes the one-time code even when refreshing fails", async () => {
  const issued = { id: "invite-a", code: "ABCD-EFGH-JKLM", expires_at: "2026-12-20T12:00:00Z" };
  const invite = { id: issued.id, expires_at: issued.expires_at, created_at: created };
  let open = false;
  let failed = false;
  mount(
    settings(async (url, init) => {
      if (url === "/api/people") return failed ? status(503) : list([ada, grace], open ? [invite] : []);
      if (url === "/api/people/invites" && init.method === "POST") {
        open = true;
        return Response.json(issued, { status: 201 });
      }
      if (url === "/api/people/invites/invite-a" && init.method === "DELETE") {
        failed = true;
        return status(204);
      }
      return status(404);
    }),
  );
  await click("Create invite code");
  const shown = await screen.findByRole("status");
  expect(shown.dataset["code"]).toBe("invite");
  expect(within(shown).getByRole("code").textContent).toBe(issued.code);
  await click("Withdraw");
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("unread");
  expect(screen.queryByRole("status")).toBeNull();
  expect(screen.queryByRole("button", { name: "Withdraw" })).toBeNull();
});

test("a device-code answer arriving after session loss cannot be shown", async () => {
  const answer = Promise.withResolvers<Response>();
  const requested = Promise.withResolvers<void>();
  mount(
    settings(async (url) => {
      if (url === "/api/people") return list();
      requested.resolve();
      return answer.promise;
    }),
  );
  await click("Add a device");
  await requested.promise;
  runtime().setSession(null);
  await waitFor(() => expect(screen.queryByRole("heading", { name: "People" })).toBeNull());
  answer.resolve(Response.json({ code: "late code", expires_at: created }, { status: 201 }));
  await new Promise<void>((resolve) => setImmediate(resolve));
  expect(screen.queryByRole("status")).toBeNull();
});

test("a grant conflict replaces the old version without replaying changes", async () => {
  let latest = grace;
  const payloads: unknown[] = [];
  mount(
    settings(async (url, init) => {
      if (url === "/api/people") return list([ada, latest]);
      if (url === "/api/printers") return Response.json([{ id: "printer-a", name: "Core" }]);
      if (url === "/api/people/grace/access" && typeof init.body === "string") {
        payloads.push(JSON.parse(init.body));
        if (payloads.length > 1) return status(204);
        latest = { ...grace, access_version: 4, printer_ids: ["printer-a"] };
        return Response.json({ error: "Review the latest access." }, { status: 409 });
      }
      return status(404);
    }),
  );
  await click("Change access for Grace");
  fireEvent.click(await screen.findByRole("checkbox", { name: /All local printers/ }));
  await click("Save access");
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("conflict");
  await click("Change access for Grace");
  expect(await screen.findByRole("checkbox", { name: "Core", checked: true })).toBeInstanceOf(HTMLInputElement);
  await click("Save access");
  await screen.findByRole("button", { name: "Change access for Grace" });
  expect(payloads).toEqual([
    { role: "member", version: 3, printer_ids: null },
    { role: "member", version: 4, printer_ids: ["printer-a"] },
  ]);
});

test("a failed printer lookup and canceled draft do not broaden a Member's grant", async () => {
  let saved = false;
  mount(
    settings(async (url) => {
      if (url === "/api/people") return list();
      if (url === "/api/people/grace/access") saved = true;
      return status(503);
    }),
  );
  await click("Change access for Grace");
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("printers_unread");
  const role = screen.getByRole("combobox", { name: "Workshop role" });
  fireEvent.change(role, { target: { value: "admin" } });
  await waitFor(() => expect(screen.queryByRole("checkbox", { name: /All local printers/ })).toBeNull());
  await click("Cancel");
  await screen.findByRole("button", { name: "Change access for Grace" });
  expect(saved).toBe(false);
});

test("an unconfirmed suspension keeps the selected role open for review", async () => {
  let posted: unknown;
  mount(
    settings(async (url, init) => {
      if (url === "/api/people") return list();
      if (url === "/api/printers") return Response.json([]);
      if (url === "/api/people/grace/access" && typeof init.body === "string") {
        posted = JSON.parse(init.body);
        throw new Error("Disconnected");
      }
      return status(404);
    }),
  );
  await click("Change access for Grace");
  const role = screen.getByRole("combobox", { name: "Workshop role" });
  fireEvent.change(role, { target: { value: "suspended" } });
  await click("Save access");
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("access_unconfirmed");
  expect(role instanceof HTMLSelectElement && role.value).toBe("suspended");
  expect(posted).toEqual({ role: "suspended", version: 3 });
});

test("saving changes to your own access requires sign-in again", async () => {
  const next = "/settings#people";
  const destination = await signInReturn(next, async () => {
    mount(
      settings(async (url, init) => {
        if (url === "/api/people") return list();
        if (url === "/api/people/ada/access" && init.method === "PUT") return status(204);
        return status(404);
      }),
    );
    await click("Change access for Ada");
    await click("Save access");
  });
  expect(destination).toBe(`/login?next=${encodeURIComponent(next)}`);
});

test("an expired People read does not reveal an unverified roster", async () => {
  const destination = await signInReturn("/settings", async () => {
    mount(settings(async () => list([ada, grace], [], "different-profile")));
  });
  expect(destination).toBe("/login?next=%2Fsettings");
  expect(screen.queryByRole("article", { name: "Ada" })).toBeNull();
});

test("a device code requires fresh sign-in when the API refuses it", async () => {
  mount(settings(async (url) => (url === "/api/people" ? list() : status(403))));
  await click("Add a device");
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("fresh_sign_in");
  expect(screen.queryByRole("status")).toBeNull();
});

test("a device code from the caller's profile is shown once and is not returned by the roster", async () => {
  const code = "DEVICE-FIXTURE";
  const people = mount(
    settings(async (url, init) => {
      if (url === "/api/people") return list();
      if (url === "/api/people/device-code" && init.method === "POST")
        return Response.json({ code, expires_at: created }, { status: 201 });
      return status(404);
    }),
  );
  await click("Add a device");
  const shown = await screen.findByRole("status");
  expect(shown.dataset["code"]).toBe("device");
  expect(within(shown).getByRole("code").textContent).toBe(code);
  people.remove();
  document.body.append(people);
  await screen.findByRole("article", { name: "Ada" });
  expect(screen.queryByRole("status")).toBeNull();
});

test.each([
  { button: "Create invite code", path: "/api/people/invites", expected: "unread_invite" },
  { button: "Add a device", path: "/api/people/device-code", expected: "unread_code" },
])("a malformed creation reply from $path does not reveal any code", async ({ button, path, expected }) => {
  const open: Invite[] = [];
  mount(
    settings(async (url, init) => {
      if (url === "/api/people") return list([ada, grace], open);
      if (url !== path || init.method !== "POST") return status(404);
      if (expected === "unread_invite") open.push({ id: "made", created_at: created, expires_at: created });
      return Response.json({ expires_at: created }, { status: 201 });
    }),
  );
  await click(button);
  expect((await screen.findByRole("alert")).dataset["code"]).toBe(expected);
  expect(screen.queryByRole("status")).toBeNull();
  if (expected === "unread_invite") await screen.findByRole("button", { name: "Withdraw" });
});

test("an invite that disappeared after an unconfirmed withdrawal no longer exposes its one-time code", async () => {
  const invite = { id: "invite-a", expires_at: created, created_at: created };
  let open = false;
  mount(
    settings(async (url, init) => {
      if (url === "/api/people") return list([ada, grace], open ? [invite] : []);
      if (url === "/api/people/invites" && init.method === "POST") {
        open = true;
        return Response.json({ ...invite, code: "JOIN-FIXTURE" }, { status: 201 });
      }
      if (url === "/api/people/invites/invite-a" && init.method === "DELETE") {
        open = false;
        throw new TypeError("Disconnected");
      }
      return status(404);
    }),
  );
  await click("Create invite code");
  expect((await screen.findByRole("status")).dataset["code"]).toBe("invite");
  await click("Withdraw");
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("unconfirmed");
  await waitFor(() => expect(screen.queryByRole("status")).toBeNull());
  expect(screen.queryByRole("article", { name: "Invite code" })).toBeNull();
});

test("a lost invite response refreshes the roster without inventing a code", async () => {
  let invites: Invite[] = [];
  mount(
    settings(async (url, init) => {
      if (url === "/api/people") return list([ada, grace], invites);
      if (url === "/api/people/invites" && init.method === "POST") {
        invites = [{ id: "invite-uncertain", created_at: created, expires_at: created }];
        throw new Error("Disconnected");
      }
      return status(404);
    }),
  );
  await click("Create invite code");
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("unconfirmed");
  await screen.findByRole("article", { name: "Invite code" });
  expect(screen.queryByRole("status")).toBeNull();
});

test("an Admin confirms profile removal and can retry a refused removal", async () => {
  let removed = false;
  let sends = 0;
  const people = mount(
    settings(async (url, init) => {
      if (url === "/api/people") return list(removed ? [ada] : [ada, grace]);
      if (url !== "/api/people/grace" || init.method !== "DELETE") return status(404);
      sends += 1;
      if (sends === 1) return status(503);
      removed = true;
      return status(204);
    }),
  );
  const grant = within(await screen.findByRole("article", { name: "Grace" }));
  fireEvent.click(grant.getByRole("button", { name: "Remove" }));
  await people.updateComplete;
  const confirm = within(screen.getByRole("alertdialog", { name: "Remove Grace?" }));
  expect(sends).toBe(0);
  fireEvent.click(confirm.getByRole("button", { name: "Remove" }));
  await confirm.findByRole("alert");
  expect(sends).toBe(1);
  fireEvent.click(confirm.getByRole("button", { name: "Remove" }));
  await waitFor(() => expect(screen.queryByRole("article", { name: "Grace" }) === null).toBe(true));
  expect(sends).toBe(2);
});

test("a profile owner can cancel removal, then remove a spare passkey, but cannot remove their last one", async () => {
  let own = ada;
  let removed = false;
  const people = mount(
    settings(async (url, init) => {
      if (url === "/api/people") return list([own, grace]);
      if (url !== "/api/people/passkeys/key2" || init.method !== "DELETE") return status(404);
      removed = true;
      own = { ...ada, passkeys: [passkey("key1", "Laptop")] };
      return status(204);
    }),
  );
  await screen.findByRole("list", { name: "Ada's passkeys" });
  const keys = () => within(screen.getByRole("list", { name: "Ada's passkeys" }));
  const removePhone = () =>
    within(keys().getByRole("listitem", { name: "Phone" })).getByRole("button", { name: "Remove" });
  const question = () => within(screen.getByRole("alertdialog", { name: "Remove Phone?" }));
  fireEvent.click(removePhone());
  await people.updateComplete;
  fireEvent.click(question().getByRole("button", { name: "Cancel" }));
  await people.updateComplete;
  expect(removed).toBe(false);
  fireEvent.click(removePhone());
  await people.updateComplete;
  fireEvent.click(question().getByRole("button", { name: "Remove" }));
  await waitFor(() => expect(keys().queryByRole("listitem", { name: "Phone" }) === null).toBe(true));
  expect(keys().queryByRole("button", { name: "Remove" })).toBeNull();
  expect(removed).toBe(true);
});

test.each([
  { target: "Grace", path: "/api/people/grace", expected: "last_profile", role: "article" },
  { target: "Phone", path: "/api/people/passkeys/key2", expected: "last_passkey", role: "listitem" },
])(
  "a conflict removing $target preserves the record and specific refusal",
  async ({ target, path, expected, role }) => {
    mount(
      settings(async (url, init) => {
        if (url === "/api/people") return list();
        if (url === path && init.method === "DELETE") return status(409);
        return status(404);
      }),
    );
    const row = await screen.findByRole(role, { name: target });
    fireEvent.click(within(row).getByRole("button", { name: "Remove" }));
    const dialog = within(await screen.findByRole("alertdialog", { name: `Remove ${target}?` }));
    fireEvent.click(dialog.getByRole("button", { name: "Remove" }));
    expect((await dialog.findByRole("alert")).dataset["code"]).toBe(expected);
    await click("Cancel");
    expect(await screen.findByRole(role, { name: target })).toBe(row);
  },
);

test("a passkey confirmed gone does not come back when refreshing the list fails", async () => {
  let removed = false;
  mount(
    settings(async (url, init) => {
      if (url === "/api/people") return removed ? status(503) : list();
      if (url === "/api/people/passkeys/key2" && init.method === "DELETE") {
        removed = true;
        return status(204);
      }
      return status(404);
    }),
  );
  const spare = await screen.findByRole("listitem", { name: "Phone" });
  fireEvent.click(within(spare).getByRole("button", { name: "Remove" }));
  fireEvent.click(
    within(await screen.findByRole("alertdialog", { name: "Remove Phone?" })).getByRole("button", { name: "Remove" }),
  );
  expect((await screen.findByRole("alert")).dataset["code"]).toBe("unread");
  const keys = within(screen.getByRole("list", { name: "Ada's passkeys" }));
  expect(keys.getAllByRole("listitem").map((row) => row.getAttribute("aria-label"))).toEqual(["Laptop"]);
});
