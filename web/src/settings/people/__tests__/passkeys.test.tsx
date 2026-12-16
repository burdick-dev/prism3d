import { describe, expect, test } from "bun:test";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { fakeApi } from "../../../__tests__/fake-api";
import { badLabel, lastPasskey, unchanged } from "../people";
import { People } from "../section";

const key = (id: string, label: string) => ({
  id,
  label,
  created_at: "2026-12-01T12:00:00Z",
  last_used_at: id === "k1" ? "2026-12-10T12:00:00Z" : null,
});
const ada = { id: "ada", name: "Ada", sign_ins: [], passkeys: [key("k1", "Laptop"), key("k2", "Phone")] };
const grace = { id: "grace", name: "Grace", sign_ins: ["GitHub"], passkeys: [key("g1", "Grace's laptop")] };
const code = { code: "7KQM-2RX9-TB4H", expires_at: "2026-12-15T12:10:00Z" };

function workshop(people: unknown[] = [ada, grace], you: string | null = "ada") {
  return fakeApi({ "GET /api/people": { body: { you, people, invites: [] } } });
}

const passkeysOf = (name: string) => screen.getByRole("list", { name: `${name}'s passkeys` });

describe("passkeys in the people list", () => {
  test("each profile lists its passkeys and how it signs in", async () => {
    workshop();
    render(<People />);
    expect(await screen.findByText("Signs in with 2 passkeys")).toBeTruthy();
    expect(screen.getByText("Signs in with a passkey, GitHub")).toBeTruthy();
    expect(within(passkeysOf("Ada")).getByText("Laptop")).toBeTruthy();
    expect(within(passkeysOf("Ada")).getByText(/not used yet/)).toBeTruthy();
    expect(within(passkeysOf("Grace")).getByText("Grace's laptop")).toBeTruthy();
  });

  test("while no one is signed in, passkeys are listed but cannot be changed", async () => {
    workshop([ada, grace], null);
    render(<People />);
    await screen.findByText("Laptop");
    expect(screen.queryByRole("button", { name: "Rename" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Add a device" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Recovery code" })).toBeNull();
  });

  test("only the owner renames, and no one is offered a profile's last passkey to remove", async () => {
    workshop();
    render(<People />);
    const own = await waitFor(() => passkeysOf("Ada"));
    expect(within(own).getAllByRole("button", { name: "Rename" })).toHaveLength(2);
    expect(within(own).getAllByRole("button", { name: "Remove" })).toHaveLength(2);
    expect(within(passkeysOf("Grace")).queryByRole("button")).toBeNull();
  });

  test("renames a passkey in place and shows the saved name", async () => {
    const api = workshop();
    api.route("PATCH /api/people/passkeys/k2", () => {
      api.route("GET /api/people", {
        body: {
          you: "ada",
          people: [{ ...ada, passkeys: [key("k1", "Laptop"), key("k2", "Work phone")] }],
          invites: [],
        },
      });
      return { status: 204 };
    });
    render(<People />);
    const phone = (await screen.findByText("Phone")).closest("li") as HTMLElement;
    fireEvent.click(within(phone).getByRole("button", { name: "Rename" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Passkey name" }), { target: { value: " Work phone " } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Work phone")).toBeTruthy();
    expect(api.sent("PATCH", "/api/people/passkeys/k2")[0].body).toEqual({ label: "Work phone" });
    expect(screen.queryByRole("textbox", { name: "Passkey name" })).toBeNull();
  });

  test("a refused name is explained and the field stays open; Cancel leaves the name as it was", async () => {
    const api = workshop();
    api.route("PATCH /api/people/passkeys/k1", { status: 400 });
    render(<People />);
    const laptop = (await screen.findByText("Laptop")).closest("li") as HTMLElement;
    fireEvent.click(within(laptop).getByRole("button", { name: "Rename" }));
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect((await screen.findByRole("alert")).textContent).toBe(badLabel);
    expect(screen.getByRole("textbox", { name: "Passkey name" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.getByText("Laptop")).toBeTruthy();
    expect(api.sent("PATCH", "/api/people/passkeys/k1")).toHaveLength(1);
  });

  test("removes a lost passkey once confirmed, and explains why a last passkey stays", async () => {
    const api = workshop();
    api.route("DELETE /api/people/passkeys/k2", { status: 409 });
    render(<People />);
    const phone = (await screen.findByText("Phone")).closest("li") as HTMLElement;
    fireEvent.click(within(phone).getByRole("button", { name: "Remove" }));
    const dialog = screen.getByRole("alertdialog");
    expect(within(dialog).getByText("Remove Phone?")).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
    expect((await within(dialog).findByRole("alert")).textContent).toBe(lastPasskey);
    expect(api.sent("DELETE", "/api/people/passkeys/k2")).toHaveLength(1);
    expect(api.sent("DELETE", "/api/people/ada")).toHaveLength(0);
  });
});

test("a removed passkey goes even when the list cannot be read again", async () => {
  const api = workshop();
  api.route("DELETE /api/people/passkeys/k2", () => {
    api.route("GET /api/people", { status: 500 });
    return { status: 204 };
  });
  render(<People />);
  const phone = (await screen.findByText("Phone")).closest("li") as HTMLElement;
  fireEvent.click(within(phone).getByRole("button", { name: "Remove" }));
  fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Remove" }));
  // A count, not the element: a failed check would print the whole element on every retry.
  await waitFor(() => expect(screen.queryAllByText("Phone").length).toBe(0));
  expect(screen.getByText("Signs in with a passkey")).toBeTruthy();
});

describe("device and recovery codes", () => {
  test("Add a device shows a code for your own profile once", async () => {
    const api = workshop();
    api.route("POST /api/people/device-code", { status: 201, body: code });
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Add a device" }));
    const shown = await screen.findByRole("status");
    expect(within(shown).getByText(code.code)).toBeTruthy();
    expect(shown.textContent).toContain("Enter this code on your new device");
    expect(api.sent("POST", "/api/people/device-code")).toHaveLength(1);
  });

  test("a recovery code is made for the person it names, and goes when they are removed", async () => {
    const api = workshop();
    api.route("POST /api/people/grace/recovery-code", { status: 201, body: code });
    api.route("DELETE /api/people/grace", { status: 204 });
    render(<People />);
    const row = (await screen.findByText("Grace")).closest("article") as HTMLElement;
    fireEvent.click(within(row).getByRole("button", { name: "Recovery code" }));
    const shown = await screen.findByRole("status");
    expect(shown.textContent).toContain("Give this recovery code to Grace");
    expect(within(shown).getByText(code.code)).toBeTruthy();

    fireEvent.click(within(row).getByRole("button", { name: "Remove" }));
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(screen.queryAllByText(code.code).length).toBe(0));
  });

  test("a code that could not be made says nothing changed", async () => {
    const api = workshop();
    api.route("POST /api/people/device-code", { status: 500 });
    render(<People />);
    fireEvent.click(await screen.findByRole("button", { name: "Add a device" }));
    expect((await screen.findByRole("alert")).textContent).toBe(unchanged);
    expect(screen.queryByRole("status")).toBeNull();
  });
});
