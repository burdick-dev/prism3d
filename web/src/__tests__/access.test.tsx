import { expect, test } from "bun:test";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useAccess, WorkshopAccess } from "../access";
import { Shell } from "../shell";
import { fakeApi } from "./fake-api";

const endpoint = "GET /api/session/permissions";
const member = { role: "member", profile: "grace", version: 1, printer_ids: ["1"] };

function Page() {
  return <Shell current="Printers">Signed in as {useAccess().role}</Shell>;
}

test("an open workshop offers monitoring and sign-in, not protected destinations", async () => {
  fakeApi({ [endpoint]: { body: { role: "guest" } } });
  render(
    <WorkshopAccess>
      <Page />
    </WorkshopAccess>,
  );
  expect(screen.getByRole("status").getAttribute("data-state")).toBe("checking");
  expect(await screen.findByRole("link", { name: "Sign in" })).toBeTruthy();
  for (const name of ["Printers", "Filament"]) expect(screen.getByRole("link", { name })).toBeTruthy();
  for (const name of ["Workspace", "Settings", "Library"]) expect(screen.queryByRole("link", { name })).toBeNull();
});

test("the page clears stale data and requests sign-in if a session expires on focus", async () => {
  const api = fakeApi({ [endpoint]: { body: member } });
  render(
    <WorkshopAccess>
      <Page />
    </WorkshopAccess>,
  );
  await screen.findByText(/Signed in as member/);
  api.route(endpoint, { status: 401 });
  fireEvent(window, new Event("focus"));
  await waitFor(() => expect(api.navigations()).toHaveLength(1));
  expect(screen.queryByText(/Signed in as member/)).toBeNull();
});

test("Settings returns to its category after the Host confirms that access expired", async () => {
  window.history.replaceState(null, "", "/settings?category=filament#invoice-reading");
  const api = fakeApi({ [endpoint]: { body: member } });
  render(<WorkshopAccess requireProfile>Settings editor</WorkshopAccess>);
  await screen.findByText("Settings editor");
  api.route(endpoint, { status: 401 });
  fireEvent(window, new Event("prism3d:refresh-access"));
  await waitFor(() => {
    expect(api.navigations()).toEqual(["/login?next=%2Fsettings%3Fcategory%3Dfilament%23invoice-reading"]);
  });
  expect(screen.queryByText("Settings editor")).toBeNull();
});

test("a guest may not mount a page that needs a profile", async () => {
  const api = fakeApi({ [endpoint]: { body: { role: "guest" } } });
  render(<WorkshopAccess requireProfile>Private</WorkshopAccess>);
  await waitFor(() => expect(api.navigations()).toHaveLength(1));
  expect(screen.queryByText("Private")).toBeNull();
});

test("a transient verification failure hides the editor and preserves its unsaved input for the same profile", async () => {
  const api = fakeApi({ [endpoint]: { body: member } });
  render(
    <WorkshopAccess>
      <input aria-label="Draft" />
    </WorkshopAccess>,
  );
  const field = await screen.findByRole("textbox");
  fireEvent.change(field, { target: { value: "unfinished" } });
  api.route(endpoint, { status: 503 });
  fireEvent(window, new Event("focus"));
  await screen.findByRole("alert");
  expect(screen.queryByRole("textbox")).toBeNull();
  expect(field.isConnected).toBe(true);
  api.route(endpoint, { body: member });
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  expect(await screen.findByRole("textbox")).toBe(field);
  expect(screen.getByDisplayValue("unfinished")).toBe(field);
});

test("a changed grant version discards open editors instead of reusing them", async () => {
  const api = fakeApi({ [endpoint]: { body: member } });
  render(<WorkshopAccess>Open editor</WorkshopAccess>);
  await screen.findByText("Open editor");
  api.route(endpoint, { body: { ...member, version: 2, printer_ids: [] } });
  fireEvent(window, new Event("pageshow"));
  await waitFor(() => expect(screen.queryByText("Open editor")).toBeNull());
});

for (const body of [null, { role: "admin" }, { ...member, printer_ids: [1] }, { ...member, role: "unknown" }]) {
  test(`unverified access fails closed: ${JSON.stringify(body)}`, async () => {
    fakeApi({ [endpoint]: { body } });
    render(<WorkshopAccess>Workshop</WorkshopAccess>);
    expect(within(await screen.findByRole("alert")).getByRole("button", { name: "Retry" })).toBeTruthy();
    expect(screen.queryByText("Workshop")).toBeNull();
  });
}
