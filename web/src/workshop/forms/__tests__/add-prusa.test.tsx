import { expect, test } from "bun:test";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { StrictMode } from "react";
import { fakeApi } from "../../../__tests__/fake-api";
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
import { AddPrinter } from "../add-printer";
import { AddPrusa } from "../add-prusa";

const printer = { id: "a", organization_id: null, name: "Blue", model: "XL", state: "IDLE", online: true };
const discover = `POST ${path}/printers`;
const result = { body: { printers: [printer], truncated: false } };
const noop = () => {};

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
  expect(screen.queryByLabelText(/API key|Address/)).toBeNull();
  expect(api.sent("POST", `${path}/printers`)[0].body).toEqual(target);
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(cancelled).toBe(true);
});

test("returning to Printers consumes the callback once, and focus clears the old profile's discovery", async () => {
  const api = returning(`prusa=connected&prusa_id=${garage.id}&keep=1`);
  expect(await screen.findByRole("checkbox", { name: /Blue/ })).toBeTruthy();
  expect(window.location.search).toBe("?keep=1");
  expect(api.sent("POST", `${path}/printers`)[0].body).toEqual(target);
  api.route(read, { status: 401 });
  await act(async () => window.dispatchEvent(new Event("focus")));
  expect(await screen.findByRole("link", { name: "Sign in to Prism3D" })).toBeTruthy();
  expect(screen.queryByText("Blue")).toBeNull();
  expect(screen.queryByText(garage.name)).toBeNull();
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
  expect((await screen.findByRole("alert")).textContent).toMatch(/cancelled/);
  api.route(discover, { status: 429 });
  await user.click(screen.getByRole("button", { name: /Home Prusa/ }));
  expect((await screen.findByRole("alert")).textContent).toMatch(/limit/);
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
    expect(api.sent("POST", `${path}/connect`)[0].body).toEqual({ name: "Studio", return_to: "printers" });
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
