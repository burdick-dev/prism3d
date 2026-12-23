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
  expect(requests).not.toContain("/api/printers");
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
  expect((await screen.findByRole("status")).dataset["code"]).toBe("recovery");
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
  const invite = { id: "invite-a", code: "new invite", created_at: created, expires_at: "2026-12-20T12:00:00Z" };
  let open = false;
  let failed = false;
  mount(
    settings(async (url, init) => {
      if (url === "/api/people") return failed ? status(503) : list([ada, grace], open ? [invite] : []);
      if (url === "/api/people/invites" && init.method === "POST") {
        open = true;
        return Response.json(invite, { status: 201 });
      }
      if (url === "/api/people/invites/invite-a" && init.method === "DELETE") {
        failed = true;
        return status(204);
      }
      return status(404);
    }),
  );
  await click("Create invite code");
  expect((await screen.findByRole("status")).dataset["code"]).toBe("invite");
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

test("an Admin confirms profile removal and can retry a refused removal", async () => {
  let removed = false;
  let sends = 0;
  mount(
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
  const confirm = within(await screen.findByRole("alertdialog", { name: "Remove Grace?" }));
  expect(sends).toBe(0);
  fireEvent.click(confirm.getByRole("button", { name: "Remove" }));
  await confirm.findByRole("alert");
  expect(sends).toBe(1);
  fireEvent.click(confirm.getByRole("button", { name: "Remove" }));
  await waitFor(() => expect(screen.queryByRole("article", { name: "Grace" })).toBeNull());
  expect(sends).toBe(2);
});

test("a profile owner can cancel removal, then remove a spare passkey, but cannot remove their last one", async () => {
  let own = ada;
  let removed = false;
  mount(
    settings(async (url, init) => {
      if (url === "/api/people") return list([own, grace]);
      if (url !== "/api/people/passkeys/key2" || init.method !== "DELETE") return status(404);
      removed = true;
      own = { ...ada, passkeys: [passkey("key1", "Laptop")] };
      return status(204);
    }),
  );
  const keys = within(await screen.findByRole("list", { name: "Ada's passkeys" }));
  const phone = within(keys.getByRole("listitem", { name: "Phone" }));
  const removePhone = phone.getByRole("button", { name: "Remove" });
  fireEvent.click(removePhone);
  const question = screen.findByRole("alertdialog", { name: "Remove Phone?" });
  fireEvent.click(within(await question).getByRole("button", { name: "Cancel" }));
  expect(removed).toBe(false);
  fireEvent.click(removePhone);
  fireEvent.click(
    within(await screen.findByRole("alertdialog", { name: "Remove Phone?" })).getByRole("button", {
      name: "Remove",
    }),
  );
  await waitFor(() => expect(keys.queryByRole("listitem", { name: "Phone" })).toBeNull());
  expect(keys.queryByRole("button", { name: "Remove" })).toBeNull();
  expect(removed).toBe(true);
});
