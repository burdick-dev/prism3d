import { describe, expect, test } from "bun:test";
import { fireEvent, render, screen, waitFor, waitForElementToBeRemoved, within } from "../../../__tests__/as-admin";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { lastProfile, signInFirst, unconfirmed, unread, unreadCode } from "../people";
import { People } from "../section";
import { changes, type List, workshop as openWorkshop } from "./workshop";

const ada = {
  id: "ada",
  name: "Ada",
  sign_ins: ["Workshop", "GitHub"],
  passkeys: [],
  workshop_role: "admin",
  access_version: 0,
  printer_ids: null,
};
const grace = {
  id: "grace",
  name: "Grace",
  sign_ins: [],
  passkeys: [],
  workshop_role: "member",
  access_version: 1,
  printer_ids: null,
};
const invite = { id: "i1", created_at: "2026-12-10T12:00:00Z", expires_at: "2026-12-17T12:00:00Z" };

function workshop(list: List = { you: "ada", people: [ada, grace], invites: [invite] }) {
  return openWorkshop(list);
}

describe("the people section", () => {
  test("a signed-out response cannot reveal people, passkeys or invites", async () => {
    const laptop = { id: "k1", label: "Laptop", created_at: "2026-12-01T12:00:00Z", last_used_at: null };
    workshop({ you: null, people: [{ ...ada, passkeys: [laptop] }, grace], invites: [invite] });
    render(<People />);
    expect(await screen.findByText(signInFirst)).toBeTruthy();
    expect(screen.queryByText("Grace")).toBeNull();
    expect(screen.queryByText("Laptop")).toBeNull();
    for (const name of ["Remove", "Withdraw", "Create invite code", "Rename", "Add a device", "Recovery code"]) {
      expect(screen.queryByRole("button", { name })).toBeNull();
    }
  });

  test("lists each person with how they sign in, marks you, and lists open invites without their codes", async () => {
    workshop();
    render(<People />);
    expect(await screen.findByText("Signs in with Workshop, GitHub")).toBeTruthy();
    expect(screen.getByText("· You")).toBeTruthy();
    expect(screen.getByText("Member")).toBeTruthy();
    expect(screen.getByText("Admin")).toBeTruthy();
    expect(screen.getByText(/^Made .* · ends /)).toBeTruthy();
  });

  test("shows a new invite code once, then lists the invite", async () => {
    const api = workshop({ you: "ada", people: [ada], invites: [] });
    changes(
      api,
      "POST /api/people/invites",
      { status: 201, body: { ...invite, code: "7KQM-2RX9-TB4H" } },
      { you: "ada", people: [ada], invites: [invite] },
    );
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Create invite code" }));
    const shown = await screen.findByRole("status");
    expect(within(shown).getByText("7KQM-2RX9-TB4H")).toBeTruthy();
    expect(shown.getAttribute("data-code")).toBe("invite");
    expect(await screen.findByRole("button", { name: "Withdraw" })).toBeTruthy();
  });

  test("withdraws an invite", async () => {
    const api = workshop();
    changes(api, "DELETE /api/people/invites/i1", { status: 204 }, { you: "ada", people: [ada, grace], invites: [] });
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Withdraw" }));
    await waitForElementToBeRemoved(() => screen.queryByRole("button", { name: "Withdraw" }));
    expect(api.sent("DELETE", "/api/people/invites/i1")).toHaveLength(1);
  });

  test("explains loss of access and removes only the confirmed person", async () => {
    const api = workshop();
    const path = "/api/people/grace";
    changes(api, `DELETE ${path}`, { status: 204 }, { you: "ada", people: [ada], invites: [] });
    render(<People />);
    await screen.findByText("Grace");
    const remove = nth(screen.getAllByRole("button", { name: "Remove" }), 1);
    const confirmation = () =>
      within(
        screen.getByRole("alertdialog", {
          name: "Remove Grace?",
          description: "Grace is signed out at once, and can come back only with a new invite code.",
        }),
      );
    fireEvent.click(remove);
    expect(api.sent("DELETE", path)).toEqual([]);
    fireEvent.click(confirmation().getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(screen.getByText("Grace")).toBeTruthy();
    expect(api.sent("DELETE", path)).toEqual([]);
    fireEvent.click(remove);
    fireEvent.click(confirmation().getByRole("button", { name: "Remove" }));
    await waitForElementToBeRemoved(() => screen.queryByText("Grace"));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(screen.getByText("Ada")).toBeTruthy();
    expect(api.sent("DELETE", "/api/people/ada")).toEqual([]);
  });

  test("explains why the only profile stays", async () => {
    const api = workshop({ you: "ada", people: [ada], invites: [] });
    api.route("DELETE /api/people/ada", { status: 409 });
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Remove" }));
    const dialog = screen.getByRole("alertdialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
    expect((await within(dialog).findByRole("alert")).textContent).toBe(lastProfile);
  });

  test("sends a signed-out caller to sign in, and says when people cannot be read", async () => {
    const api = fakeApi({ "GET /api/people": { status: 401 } });
    render(<People />);
    await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2Fsettings"]));
    fakeApi({ "GET /api/people": { status: 500 } });
    render(<People />);
    expect((await screen.findByRole("alert")).textContent).toBe(unread);
  });
});

describe("invite codes on screen", () => {
  test("stops showing a code once its invite is withdrawn", async () => {
    const api = workshop({ you: "ada", people: [ada], invites: [] });
    changes(
      api,
      "POST /api/people/invites",
      { status: 201, body: { ...invite, code: "7KQM-2RX9-TB4H" } },
      { you: "ada", people: [ada], invites: [invite] },
    );
    changes(api, "DELETE /api/people/invites/i1", { status: 204 }, { you: "ada", people: [ada], invites: [] });
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Create invite code" }));
    expect(await screen.findByText("7KQM-2RX9-TB4H")).toBeTruthy();
    fireEvent.click(await screen.findByRole("button", { name: "Withdraw" }));
    await waitForElementToBeRemoved(() => screen.queryByText("7KQM-2RX9-TB4H"));
  });

  test("a withdrawn invite and its code go even when the list cannot be read again", async () => {
    const api = workshop({ you: "ada", people: [ada], invites: [] });
    changes(
      api,
      "POST /api/people/invites",
      { status: 201, body: { ...invite, code: "7KQM-2RX9-TB4H" } },
      { you: "ada", people: [ada], invites: [invite] },
    );
    changes(api, "DELETE /api/people/invites/i1", { status: 204 }, null);
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Create invite code" }));
    fireEvent.click(await screen.findByRole("button", { name: "Withdraw" }));
    expect((await screen.findByRole("alert")).textContent).toBe(unread);
    expect(screen.queryByText("7KQM-2RX9-TB4H")).toBeNull();
    expect(screen.queryByRole("button", { name: "Withdraw" })).toBeNull();
  });

  test("says when an invite was made but its code could not be read, and lists the invite", async () => {
    const api = workshop({ you: "ada", people: [ada], invites: [] });
    changes(api, "POST /api/people/invites", { status: 201 }, { you: "ada", people: [ada], invites: [invite] });
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Create invite code" }));
    expect((await screen.findByRole("alert")).textContent).toBe(unreadCode);
    expect(await screen.findByRole("button", { name: "Withdraw" })).toBeTruthy();
  });

  test("after a dropped connection, says the change could not be confirmed and shows what was saved", async () => {
    const api = workshop();
    api.route("DELETE /api/people/invites/i1", () => {
      api.route("GET /api/people", { body: { you: "ada", people: [ada, grace], invites: [] } });
      throw new TypeError("Failed to fetch");
    });
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Withdraw" }));
    expect((await screen.findByRole("alert")).textContent).toBe(unconfirmed);
    // A count, not the element: a failed check would print the whole element on every retry.
    await waitFor(() => expect(screen.queryAllByRole("button", { name: "Withdraw" }).length).toBe(0));
  });

  test("stops showing a code once the list no longer has its invite, even when the withdrawal's answer was lost", async () => {
    const api = workshop({ you: "ada", people: [ada], invites: [] });
    changes(
      api,
      "POST /api/people/invites",
      { status: 201, body: { ...invite, code: "7KQM-2RX9-TB4H" } },
      { you: "ada", people: [ada], invites: [invite] },
    );
    api.route("DELETE /api/people/invites/i1", () => {
      api.route("GET /api/people", { body: { you: "ada", people: [ada], invites: [] } });
      throw new TypeError("Failed to fetch");
    });
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Create invite code" }));
    expect(await screen.findByText("7KQM-2RX9-TB4H")).toBeTruthy();
    fireEvent.click(await screen.findByRole("button", { name: "Withdraw" }));
    await waitForElementToBeRemoved(() => screen.queryByText("7KQM-2RX9-TB4H"));
  });
});
