import { describe, expect, test } from "bun:test";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { notices } from "../data/requests";
import { WorkshopScreen } from "../screen";
import { printer } from "./fixtures";
import { workshop } from "./workshop-api";

describe("the workshop list", () => {
  test("shows each printer from the API", async () => {
    workshop([printer({ id: "1", name: "U1" }), printer({ id: "2", name: "Bench" })]);
    render(<WorkshopScreen />);
    expect(await screen.findByRole("heading", { name: "U1" })).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Bench" })).toBeTruthy();
  });

  test("filters by name and hides offline printers", async () => {
    workshop([printer({ id: "1", name: "U1" }), printer({ id: "2", name: "Bench", status: "unavailable" })]);
    const user = userEvent.setup();
    render(<WorkshopScreen />);
    await screen.findByRole("heading", { name: "Bench" });
    await user.click(screen.getByRole("checkbox", { name: "Hide offline" }));
    expect(screen.queryByRole("heading", { name: "Bench" })).toBeNull();
    await user.type(screen.getByRole("textbox", { name: "Find a printer" }), "zz");
    expect(await screen.findByText("No matching printers")).toBeTruthy();
  });

  test("says when the list cannot be read", async () => {
    fakeApi({ "GET /api/printers": { status: 500 }, "GET /api/printer-models": { body: [] } });
    render(<WorkshopScreen />);
    expect((await screen.findByRole("alert")).textContent).toBe(notices.unread);
  });

  test("sends a signed-out caller to sign in", async () => {
    const api = fakeApi({ "GET /api/printers": { status: 401 }, "GET /api/printer-models": { body: [] } });
    render(<WorkshopScreen />);
    await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2F"]));
  });
});
