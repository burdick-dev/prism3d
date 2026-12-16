import { describe, expect, test } from "bun:test";
import { fireEvent, render, screen, waitFor, waitForElementToBeRemoved, within } from "@testing-library/react";
import { fakeApi } from "../../../__tests__/fake-api";
import { lastProfile, signInFirst, unconfirmed, unread, unreadCode } from "../people";
import { People } from "../section";

const ada = { id: "ada", name: "Ada", sign_ins: ["Workshop", "GitHub"], passkeys: [] };
const grace = { id: "grace", name: "Grace", sign_ins: [], passkeys: [] };
const invite = { id: "i1", created_at: "2026-12-10T12:00:00Z", expires_at: "2026-12-17T12:00:00Z" };

function workshop(
  list: { you: string | null; people: unknown[]; invites: unknown[] } = {
    you: "ada",
    people: [ada, grace],
    invites: [invite],
  },
) {
  return fakeApi({ "GET /api/people": { body: list } });
}

describe("the people section", () => {
  test("while no one is signed in, people and invites are listed but cannot be changed", async () => {
    workshop({ you: null, people: [ada, grace], invites: [invite] });
    render(<People />);
    expect(await screen.findByText(signInFirst)).toBeTruthy();
    expect(screen.getByText("Grace")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Remove" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Withdraw" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Create invite code" })).toBeNull();
  });

  test("lists each person with how they sign in, marks you, and lists open invites without their codes", async () => {
    workshop();
    render(<People />);
    expect(await screen.findByText("Signs in with Workshop, GitHub")).toBeTruthy();
    expect(screen.getByText("· You")).toBeTruthy();
    expect(screen.getByText("No way to sign in")).toBeTruthy();
    expect(screen.getByText(/^Made .* · ends /)).toBeTruthy();
  });

  test("shows a new invite code once, then lists the invite", async () => {
    const api = workshop({ you: "ada", people: [ada], invites: [] });
    api.route("POST /api/people/invites", () => {
      api.route("GET /api/people", { body: { you: "ada", people: [ada], invites: [invite] } });
      return { status: 201, body: { ...invite, code: "7KQM-2RX9-TB4H" } };
    });
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Create invite code" }));
    const shown = await screen.findByRole("status");
    expect(within(shown).getByText("7KQM-2RX9-TB4H")).toBeTruthy();
    expect(shown.textContent).toContain("works once");
    expect(await screen.findByRole("button", { name: "Withdraw" })).toBeTruthy();
  });

  test("withdraws an invite", async () => {
    const api = workshop();
    api.route("DELETE /api/people/invites/i1", () => {
      api.route("GET /api/people", { body: { you: "ada", people: [ada, grace], invites: [] } });
      return { status: 204 };
    });
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Withdraw" }));
    await waitForElementToBeRemoved(() => screen.queryByRole("button", { name: "Withdraw" }));
    expect(api.sent("DELETE", "/api/people/invites/i1")).toHaveLength(1);
  });

  test("asks before removing someone, and removes them", async () => {
    const api = workshop();
    api.route("DELETE /api/people/grace", () => {
      api.route("GET /api/people", { body: { you: "ada", people: [ada], invites: [] } });
      return { status: 204 };
    });
    render(<People />);
    await screen.findByText("Grace");
    fireEvent.click(screen.getAllByRole("button", { name: "Remove" })[1]);
    const dialog = screen.getByRole("alertdialog", { name: "Remove Grace?" });
    expect(dialog.textContent).toContain("new invite code");
    expect(api.sent("DELETE", "/api/people/grace")).toHaveLength(0);
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
    await waitForElementToBeRemoved(() => screen.queryByText("Grace"));
    expect(screen.queryByRole("alertdialog")).toBeNull();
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
    api.route("POST /api/people/invites", () => {
      api.route("GET /api/people", { body: { you: "ada", people: [ada], invites: [invite] } });
      return { status: 201, body: { ...invite, code: "7KQM-2RX9-TB4H" } };
    });
    api.route("DELETE /api/people/invites/i1", () => {
      api.route("GET /api/people", { body: { you: "ada", people: [ada], invites: [] } });
      return { status: 204 };
    });
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Create invite code" }));
    expect(await screen.findByText("7KQM-2RX9-TB4H")).toBeTruthy();
    fireEvent.click(await screen.findByRole("button", { name: "Withdraw" }));
    await waitForElementToBeRemoved(() => screen.queryByText("7KQM-2RX9-TB4H"));
  });

  test("a withdrawn invite and its code go even when the list cannot be read again", async () => {
    const api = workshop({ you: "ada", people: [ada], invites: [] });
    api.route("POST /api/people/invites", () => {
      api.route("GET /api/people", { body: { you: "ada", people: [ada], invites: [invite] } });
      return { status: 201, body: { ...invite, code: "7KQM-2RX9-TB4H" } };
    });
    api.route("DELETE /api/people/invites/i1", () => {
      api.route("GET /api/people", { status: 500 });
      return { status: 204 };
    });
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Create invite code" }));
    fireEvent.click(await screen.findByRole("button", { name: "Withdraw" }));
    expect((await screen.findByRole("alert")).textContent).toBe(unread);
    expect(screen.queryByText("7KQM-2RX9-TB4H")).toBeNull();
    expect(screen.queryByRole("button", { name: "Withdraw" })).toBeNull();
  });

  test("says when an invite was made but its code could not be read, and lists the invite", async () => {
    const api = workshop({ you: "ada", people: [ada], invites: [] });
    api.route("POST /api/people/invites", () => {
      api.route("GET /api/people", { body: { you: "ada", people: [ada], invites: [invite] } });
      return { status: 201 };
    });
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
    api.route("POST /api/people/invites", () => {
      api.route("GET /api/people", { body: { you: "ada", people: [ada], invites: [invite] } });
      return { status: 201, body: { ...invite, code: "7KQM-2RX9-TB4H" } };
    });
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
