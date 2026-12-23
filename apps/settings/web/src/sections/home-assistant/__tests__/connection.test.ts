import { expect, spyOn, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import {
  button,
  climatePath,
  connectionPath,
  empty,
  field,
  mount,
  noContent,
  powerPath,
  provider,
  saved,
} from "./fixtures";

const methods = (api: ReturnType<typeof mount>, method: string) =>
  api.requests.filter((request) => request.method === method);

function ready() {
  const api = mount();
  api.json(connectionPath, saved);
  api.json(powerPath, { bindings: [] });
  api.json(climatePath, { bindings: [] });
  api.json("/api/printers", []);
  api.json("/api/filament/places", { places: [] });
  return api;
}

test("setup tests and stores with one PUT, then hides credentials and focuses the saved heading", async () => {
  const api = ready();
  const { page, doc } = api;
  api.json(connectionPath, empty);
  api.reply("PUT", connectionPath, () => {
    api.json(connectionPath, saved);
    return Response.json(saved);
  });

  fireEvent.input(await page.findByLabelText("Home Assistant URL"), { target: { value: `${provider}/` } });
  const token = "example-token-not-a-secret";
  const secret = field(page.getByLabelText("Access token"));
  expect(secret.getAttribute("type")).toBe("password");
  fireEvent.input(secret, { target: { value: token } });
  fireEvent.click(page.getByRole("button", { name: "Test and save" }));
  const heading = await page.findByRole("heading", { name: "Home Assistant", description: /Status Connected/ });
  await waitFor(() => expect(doc.activeElement === heading).toBe(true));
  expect(page.queryByLabelText("Access token")).toBeNull();
  expect(page.queryByText(provider)).toBeNull();
  expect(methods(api, "PUT")).toEqual([
    { method: "PUT", path: connectionPath, query: "", body: { url: provider, token } },
  ]);
  expect(methods(api, "POST")).toEqual([]);
  expect(api.unmatched).toEqual([]);
});

test("replacing starts blank, and a refused draft neither discloses the token nor changes the saved address", async () => {
  const { page, reply } = ready();
  const token = "example-token-not-a-secret";
  reply("PUT", connectionPath, () => Response.json({ error: `Token ${token} was refused.` }, { status: 422 }));
  fireEvent.click(await page.findByRole("button", { name: "Edit connection" }));
  fireEvent.click(await page.findByRole("button", { name: "Replace token" }));
  const secret = field(await page.findByLabelText("New access token"));
  expect(secret.value).toBe("");
  fireEvent.input(secret, { target: { value: token } });
  fireEvent.click(page.getByRole("button", { name: "Keep saved token" }));
  fireEvent.click(await page.findByRole("button", { name: "Replace token" }));
  expect(field(await page.findByLabelText("New access token")).value).toBe("");
  fireEvent.input(await page.findByLabelText("Home Assistant URL"), { target: { value: "https://other.example" } });
  await page.findByLabelText("Access token");
  fireEvent.click(page.getByRole("button", { name: "Test and save" }));
  expect((await page.findByRole("alert")).getAttribute("data-error")).toBe("token_missing");
  fireEvent.input(page.getByLabelText("Access token"), { target: { value: token } });
  fireEvent.click(page.getByRole("button", { name: "Test and save" }));
  await waitFor(() => expect(page.getByRole("alert").getAttribute("data-error")).toBe("save_failed"));
  expect(page.getByRole("alert").textContent?.includes(token)).toBe(false);
  fireEvent.click(page.getByRole("button", { name: "Cancel" }));
  fireEvent.click(await page.findByRole("button", { name: "Edit connection" }));
  expect(field(await page.findByLabelText("Home Assistant URL")).value).toBe(provider);
});

test("Try now waits for the public monitor snapshot and never sends the token", async () => {
  const api = ready();
  const { page } = api;
  api.json(connectionPath, { ...saved, status: { state: "disconnected" } });
  const read = Promise.withResolvers<Response>();
  api.reply("POST", `${connectionPath}/test`, () => {
    api.reply("GET", connectionPath, () => read.promise);
    return noContent();
  });
  fireEvent.click(await page.findByRole("button", { name: "Try now" }));
  await waitFor(() => expect(page.getByRole("status").getAttribute("data-state")).toBe("checking"));
  expect(button(page.getByRole("button", { name: "Edit connection" })).disabled).toBe(true);
  expect(methods(api, "POST")).toEqual([
    { method: "POST", path: `${connectionPath}/test`, query: "", body: { url: provider } },
  ]);
  api.json(connectionPath, saved);
  read.resolve(Response.json(saved));
  await waitFor(() => expect(page.getByRole("status").getAttribute("data-state")).toBe("connected"));
  expect(page.queryByText(provider)).toBeNull();
});

test("removal captures the confirmed revision and reconfirms after a conflict", async () => {
  const api = ready();
  const { page } = api;
  const replacement = { ...saved, revision: "connection-2" };
  api.reply("DELETE", connectionPath, (_, url) => {
    if (url.searchParams.get("revision") === replacement.revision) {
      api.json(connectionPath, empty);
      return noContent();
    }
    api.json(connectionPath, replacement);
    return Response.json({ code: "home_assistant_connection_changed" }, { status: 409 });
  });
  const open = async () => {
    fireEvent.click(await page.findByRole("button", { name: "Remove connection" }));
    return within(await page.findByRole("alertdialog", { name: "Remove connection?" }));
  };
  const first = await open();
  expect(methods(api, "DELETE")).toEqual([]);
  fireEvent.click(first.getByRole("button", { name: "Remove connection" }));
  expect((await page.findByRole("alert")).getAttribute("data-error")).toBe("home_assistant_connection_changed");
  expect(page.queryByRole("alertdialog")).toBeNull();
  const second = await open();
  fireEvent.click(second.getByRole("button", { name: "Remove connection" }));
  expect(field(await page.findByLabelText("Home Assistant URL")).value).toBe("");
  expect(methods(api, "DELETE").map(({ query }) => query)).toEqual([
    "?revision=connection-1",
    "?revision=connection-2",
  ]);
});

test("an ingress member sees supervisor status with no manual API or owner requests", async () => {
  const prefix = "/api/hassio_ingress/test";
  const api = mount({
    standaloneFilament: true,
    ingressPath: prefix,
    session: { epoch: 2, access: { role: "member", profile: "ada", version: 1, printer_ids: null } },
  });
  api.json(`${connectionPath}/status`, { state: "disconnected", reason: "supervisor" });
  await waitFor(() => expect(api.page.getByRole("status").getAttribute("data-state")).toBe("disconnected"));
  expect(api.page.queryByRole("button")).toBeNull();
  expect(api.page.queryByRole("region", { name: "Sensors" })).toBeNull();
  expect(api.unmatched).toEqual([]);
  expect(api.requests.map(({ path }) => path)).toEqual([`${prefix}${connectionPath}/status`]);
});

test("connection polling pauses outside General and after disconnect", async () => {
  const api = ready();
  const ticks = new Map<number, () => void>();
  let nextTimer = 0;
  const start = spyOn(api.view, "setInterval").mockImplementation((tick, delay) => {
    if (typeof tick !== "function" || delay !== 10_000) throw new Error("Unexpected polling schedule");
    ticks.set(++nextTimer, () => tick());
    return nextTimer;
  });
  const stop = spyOn(api.view, "clearInterval").mockImplementation((id) => {
    if (id !== undefined) ticks.delete(id);
  });
  try {
    await api.page.findByRole("button", { name: "Edit connection" });
    expect(ticks.size).toBe(1);
    api.element.settings = { ...api.context, visible: false };
    await api.element.updateComplete;
    expect(ticks.size).toBe(0);

    api.json(connectionPath, { ...saved, status: { state: "disconnected" } });
    api.element.settings = api.context;
    await api.element.updateComplete;
    expect(ticks.size).toBe(1);
    for (const tick of ticks.values()) tick();
    await api.page.findByRole("button", { name: "Try now" });
    api.element.remove();
    expect(ticks.size).toBe(0);
  } finally {
    start.mockRestore();
    stop.mockRestore();
  }
});
