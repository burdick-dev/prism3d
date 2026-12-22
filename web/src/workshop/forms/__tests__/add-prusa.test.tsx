import { expect, test } from "bun:test";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { render as member } from "../../../__tests__/as-member";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import {
  authorize,
  garage,
  home,
  path,
  read,
  saved,
  target,
} from "../../../settings/connected-accounts/__tests__/fixtures";
import { u1Model } from "../../__tests__/fixtures";
import { WorkshopScreen } from "../../screen";
import { AddPrinter } from "../add-printer";
import { AddPrusa } from "../add-prusa";

const printer = { id: "a", organization_id: null, name: "Blue", model: "XL", state: "IDLE", online: true };
const discover = `POST ${path}/printers`;
const result = { body: { printers: [printer], truncated: false } };
const noop = () => {};
const localTarget = { id: "97dd9375-d1b0-4c9c-a2a0-8b9cbf6a1e10", name: "Shared XL" };
const pass = { id: printer.id, organization_id: null, proof: "blue-review", status: "passed" };
const match = { ...pass, local_id: localTarget.id, local_name: localTarget.name };
const testPrinters = `POST ${path}/test-printers`;
const enroll = `${path}/enroll`;

function returning(query: string) {
  window.history.replaceState(null, "", `/?${query}`);
  const api = fakeApi({ [read]: { body: saved }, [discover]: result });
  render(
    <StrictMode>
      <AddPrusa onCancel={noop} />
    </StrictMode>,
  );
  return api;
}

test("Add printer offers Prusa Connect independently of local models and goes straight to review", async () => {
  const api = fakeApi({ [read]: { body: saved }, [discover]: result });
  const user = userEvent.setup();
  let cancelled = false;
  render(
    <AddPrinter
      models={[u1Model]}
      notice={null}
      onCancel={() => {
        cancelled = true;
      }}
      onSubmit={noop}
    />,
  );
  await user.click(screen.getByRole("combobox", { name: "Printer type" }));
  await user.click(screen.getByRole("option", { name: /Prusa Connect/ }));
  await user.click(await screen.findByRole("button", { name: /Garage Prusa/ }));
  expect(await screen.findByRole("checkbox", { name: /Blue/ })).toHaveProperty("checked", false);
  expect(screen.queryByRole("radio", { name: "USB camera" })).toBeNull();
  expect(api.sent("GET", "/api/printers/usb-cameras")).toEqual([]);
  expect(screen.queryByLabelText(/API key|Address/)).toBeNull();
  expect(nth(api.sent("POST", `${path}/printers`), 0).body).toEqual(target);
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(cancelled).toBe(true);
});

test("a Member returns to personal printer review without gaining shared setup", async () => {
  window.history.replaceState(null, "", `/?prusa=connected&prusa_id=${garage.id}`);
  const api = fakeApi({ [read]: { body: saved }, [discover]: result, "GET /api/printers": { body: [] } });
  member(<WorkshopScreen />);
  expect(await screen.findByRole("checkbox", { name: /Blue/ })).toBeTruthy();
  expect(window.location.search).toBe("");
  expect(nth(api.sent("POST", `${path}/printers`), 0).body).toEqual(target);
  await userEvent.setup().click(screen.getByRole("button", { name: /Fleet/ }));
  await screen.findByRole("heading", { name: "Printers" });
  expect(screen.queryByRole("button", { name: "Add printer" })).toBeNull();
});

test("a Member sees cancellation feedback when returning to Printers", async () => {
  window.history.replaceState(null, "", "/?prusa=cancelled");
  fakeApi({ [read]: { body: saved } });
  member(<WorkshopScreen />);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("cancelled");
  expect(window.location.search).toBe("");
});

test("returning to Printers consumes the callback once, and focus clears the old profile's discovery", async () => {
  const api = returning(`prusa=connected&prusa_id=${garage.id}&keep=1`);
  expect(await screen.findByRole("checkbox", { name: /Blue/ })).toBeTruthy();
  expect(window.location.search).toBe("?keep=1");
  expect(nth(api.sent("POST", `${path}/printers`), 0).body).toEqual(target);
  api.route(read, { status: 401 });
  await act(async () => window.dispatchEvent(new Event("focus")));
  expect(await screen.findByRole("link", { name: "Sign in to Prism3D" })).toBeTruthy();
  expect(screen.queryByText("Blue")).toBeNull();
  expect(screen.queryByText(garage.name)).toBeNull();
});

test("returning without a target still requires testing and a final explicit link confirmation", async () => {
  const api = returning(`prusa=connected&prusa_id=${garage.id}`);
  const user = userEvent.setup();
  api.route(testPrinters, { body: { results: [match] } });
  const choice = await screen.findByRole("checkbox", { name: /Blue/ });
  expect(choice).toHaveProperty("checked", false);
  await user.click(choice);
  await user.click(screen.getByRole("button", { name: "Test selected" }));
  expect(await screen.findByText("Link to Shared XL")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Link to/ })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Continue with 1 printer" }));
  await user.click(screen.getByRole("button", { name: "Review" }));
  expect(api.sent("POST", enroll)).toEqual([]);
  api.route(`POST ${enroll}`, { status: 204 });
  await user.click(screen.getByRole("button", { name: "Link to Shared XL" }));
  expect(await screen.findByRole("link", { name: "Done" })).toBeTruthy();
  expect(nth(api.sent("POST", enroll), 0).body).toEqual({
    ...target,
    printers: [
      { id: "a", organization_id: null, proof: pass.proof, name: "Blue", location: null, local_id: localTarget.id },
    ],
  });
});

test("a targeted link accepts only the tested local ID, never a standalone pass or another machine with the same name", async () => {
  const other = { ...printer, id: "b", name: "Red" };
  const spoof = { ...printer, local: localTarget, local_id: localTarget.id, local_name: localTarget.name };
  const api = fakeApi({
    [read]: { body: saved },
    [discover]: {
      body: { printers: [spoof, other, { ...printer, id: "c", name: "Saved", already_added: true }], truncated: false },
    },
    [testPrinters]: {
      body: { results: [pass, { ...match, id: "b", local_id: "44d2a969-31aa-4ff5-91d5-4b546fb14067" }] },
    },
  });
  const user = userEvent.setup();
  render(<AddPrusa localTarget={localTarget} onCancel={noop} />);
  expect(screen.getByRole("heading", { name: "Link Prusa Connect to Shared XL" })).toBeTruthy();
  await user.click(await screen.findByRole("button", { name: /Garage Prusa/ }));
  await user.click(await screen.findByRole("button", { name: "Select all available" }));
  expect(screen.queryByRole("checkbox", { name: /Saved/ })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Test selected" }));
  expect(await screen.findByText(/No match for Shared XL/)).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Continue|Review|Add|Link to/ })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Back" }));
  api.route(testPrinters, { body: { results: [pass, { ...match, id: "b", local_name: "Renamed XL" }] } });
  await user.click(screen.getByRole("button", { name: "Test selected" }));
  await user.click(await screen.findByRole("button", { name: "Continue with 1 printer" }));
  expect(screen.getByRole("textbox", { name: "Printer name" })).toHaveProperty("value", "Red");
  await user.click(screen.getByRole("button", { name: "Review" }));
  expect(screen.getByText("Not a match")).toBeTruthy();
  expect(api.sent("POST", enroll)).toEqual([]);
  api.route(`POST ${enroll}`, { status: 204 });
  await user.click(screen.getByRole("button", { name: "Link to Renamed XL" }));
  expect(await screen.findByRole("link", { name: "Done" })).toBeTruthy();
  expect(nth(api.sent("POST", enroll), 0).body).toEqual({
    ...target,
    printers: [
      { id: "b", organization_id: null, proof: pass.proof, name: "Red", location: null, local_id: localTarget.id },
    ],
  });
});

test("an ambiguous printer return makes no choice on the profile's behalf", async () => {
  const api = returning(`prusa=connected&prusa_id=${garage.id}&prusa_id=${home.id}`);
  expect(await screen.findByRole("button", { name: /Garage Prusa/ })).toBeTruthy();
  expect(window.location.search).toBe("");
  expect(api.sent("POST", `${path}/printers`)).toHaveLength(0);
});

test("cancelled sign-in keeps the choices; discovery can be retried after an error or an empty result", async () => {
  const api = returning("prusa=cancelled");
  const user = userEvent.setup();
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("cancelled");
  api.route(discover, { status: 429 });
  await user.click(screen.getByRole("button", { name: /Home Prusa/ }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("limited");
  api.route(discover, { body: { printers: [], truncated: false } });
  await user.click(screen.getByRole("button", { name: /Retry printer check/ }));
  expect(await screen.findByText(/No printers found/)).toBeTruthy();
  api.route(discover, result);
  await user.click(screen.getByRole("button", { name: /Retry printer check/ }));
  expect(await screen.findByRole("checkbox", { name: /Blue/ })).toBeTruthy();
});

test.each([true, false])(
  "the named connection requests a return to printers (existing accounts: %s)",
  async (another) => {
    const api = fakeApi({
      [read]: { body: { enabled: true, connections: another ? [home] : [] } },
      [`POST ${path}/connect`]: { body: { authorization_url: authorize } },
    });
    const user = userEvent.setup();
    render(<AddPrusa onCancel={noop} />);
    if (another) await user.click(await screen.findByRole("button", { name: /Connect another/ }));
    await user.type(await screen.findByRole("textbox", { name: "Connection name" }), " Studio ");
    await user.click(screen.getByRole("button", { name: /Sign in on Prusa/ }));
    await waitFor(() => expect(api.navigations()).toEqual([authorize]));
    expect(nth(api.sent("POST", `${path}/connect`), 0).body).toEqual({ name: "Studio", return_to: "printers" });
  },
);

test("an unreadable account list offers retry and an absent service does not request credentials", async () => {
  const api = fakeApi({ [read]: { status: 500 } });
  render(<AddPrusa onCancel={noop} />);
  expect(await screen.findByRole("alert")).toBeTruthy();
  api.route(read, { status: 404 });
  await userEvent.setup().click(screen.getByRole("button", { name: "Retry" }));
  expect(await screen.findByText(/Prusa Connect is not available on this server/i)).toBeTruthy();
  expect(screen.queryByRole("textbox")).toBeNull();
});

test("an expired account must reconnect before discovery, and cancel keeps the other connection", async () => {
  const api = fakeApi({ [read]: { body: { enabled: true, connections: [home, { ...garage, status: "expired" }] } } });
  const user = userEvent.setup();
  render(<AddPrusa onCancel={noop} />);
  await user.click(await screen.findByRole("button", { name: /Garage Prusa.*Reconnect/ }));
  expect(screen.getByRole("textbox", { name: "Connection name" })).toHaveProperty("value", garage.name);
  expect(api.sent("POST", `${path}/printers`)).toHaveLength(0);
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.getByRole("button", { name: /Home Prusa/ })).toBeTruthy();
});

test.each([true, false])("Prusa Connect works with pending or missing local models (loading: %s)", async (loading) => {
  fakeApi({ [read]: { body: saved } });
  const user = userEvent.setup();
  render(<AddPrinter models={loading ? null : []} notice={null} onCancel={noop} onSubmit={noop} />);
  await user.click(screen.getByRole("combobox", { name: "Printer type" }));
  if (loading) expect(screen.getAllByRole("option")).toHaveLength(1);
  await user.click(screen.getByRole("option", { name: /Prusa Connect/ }));
  expect(await screen.findByRole("button", { name: /Home Prusa/ })).toBeTruthy();
});
