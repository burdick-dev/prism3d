import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, within } from "../../__tests__/as-admin";
import { noDetails } from "../data/details";
import { WorkshopScreen } from "../screen";
import { printer } from "./fixtures";
import { workshop } from "./workshop-api";

const profile = "67156da3-620e-499c-889b-8359d95ddd16";
const atlas = printer({
  name: "Atlas",
  job_state: "paused",
  job_name: "bracket.3mf",
  job_progress: 0.62,
  bed_temp: 60,
  details: { ...noDetails, door_open: true, wifi_dbm: -48 },
  errors: [
    {
      message: "enclosure.door_open",
      category: "environment",
      level: "check",
      place: "door",
      title: "Door open",
      detail: "Close the door.",
    },
    {
      message: "heater.bed_slow",
      category: "temperature",
      level: "check",
      place: "heater",
      heater: "bed",
      title: "Bed heating slowly",
      detail: "Check the bed.",
    },
  ],
});
const offline = printer({ id: "2", name: "Core One", status: "unavailable", bed_temp: 30 });

function card(name: string) {
  const heading = screen.getByRole("heading", { name });
  const article = heading.closest("article");
  if (!article) throw new Error(`${name} is not in a printer card`);
  return within(article);
}

function openFleet(printers = [atlas, offline], defaultView?: "cards" | "compact") {
  const api = workshop(printers);
  if (defaultView) {
    api.route("GET /api/printers/display-preference", { body: { default_view: defaultView, profile_scope: profile } });
  }
  const stream = api.stream("/api/printers/events");
  const user = userEvent.setup();
  const mounted = render(<WorkshopScreen />);
  return { api, user, stream, mounted };
}

function view(name: string) {
  return within(screen.getByRole("group", { name: "Fleet view" })).getByRole("button", { name });
}

test("offers both views even when the workshop has no printers", async () => {
  const { user } = openFleet([]);
  await screen.findByRole("heading", { name: "No printers yet" });
  expect(view("Cards").getAttribute("aria-pressed")).toBe("true");
  await user.click(view("Compact"));
  expect(view("Compact").getAttribute("aria-pressed")).toBe("true");
  expect(view("Cards").getAttribute("aria-pressed")).toBe("false");
});

test("compacting one card keeps the fleet in Cards and leaves quick actions available", async () => {
  const { user } = openFleet();
  const hide = await screen.findByRole("button", { name: "Hide details, Atlas" });
  expect(hide.getAttribute("aria-expanded")).toBe("true");
  await user.click(hide);

  const atlasCard = card("Atlas");
  expect(view("Cards").getAttribute("aria-pressed")).toBe("true");
  expect(hide.getAttribute("aria-expanded")).toBe("false");
  expect(atlasCard.queryByRole("heading", { name: "Temperatures" })).toBeNull();
  expect(atlasCard.getByText("Door open")).toBeTruthy();
  expect(atlasCard.getByText("62%")).toBeTruthy();
  expect(atlasCard.getByRole("button", { name: "Resume" })).toBeTruthy();
  expect(atlasCard.getByRole("button", { name: "Stop" })).toBeTruthy();
  expect(card("Core One").getByRole("heading", { name: "Temperatures" })).toBeTruthy();

  await user.click(atlasCard.getByRole("button", { name: "Show details, Atlas" }));
  expect(atlasCard.getByRole("heading", { name: "Temperatures" })).toBeTruthy();
});

test("Cards and Compact remember different choices for the same printer through filtering", async () => {
  const { user } = openFleet();
  await user.click(await screen.findByRole("button", { name: "Hide details, Core One" }));
  const hideOffline = screen.getByRole("checkbox", { name: "Hide offline" });
  await user.click(hideOffline);
  expect(screen.queryByRole("heading", { name: "Core One" })).toBeNull();
  await user.click(hideOffline);
  expect(card("Core One").getByText("Offline", { exact: true })).toBeTruthy();
  expect(card("Core One").queryByRole("heading", { name: "Temperatures" })).toBeNull();

  await user.click(view("Compact"));
  await user.click(card("Core One").getByRole("button", { name: "Show details, Core One" }));
  expect(card("Core One").getByRole("heading", { name: "Temperatures" })).toBeTruthy();
  await user.click(view("Cards"));
  expect(card("Core One").queryByRole("heading", { name: "Temperatures" })).toBeNull();
  await user.click(view("Compact"));
  expect(card("Core One").getByRole("heading", { name: "Temperatures" })).toBeTruthy();
});

test("compacting and reopening a card leaves its live camera alone", async () => {
  const { user } = openFleet([{ ...atlas, camera: { kind: "mjpeg", shown: "/webcam/" } }]);
  const camera = await screen.findByRole("button", { name: "Camera on Atlas" });
  expect(camera.getAttribute("aria-pressed")).toBe("false");
  await user.click(camera);
  const feed = screen.getByRole("img", { name: "Live camera" });
  await user.click(screen.getByRole("button", { name: "Hide details, Atlas" }));
  expect(screen.getByRole("img", { name: "Live camera" })).toBe(feed);
  await user.click(screen.getByRole("button", { name: "Show details, Atlas" }));
  expect(screen.getByRole("img", { name: "Live camera" })).toBe(feed);
  expect(camera.getAttribute("aria-pressed")).toBe("true");
});

test("Compact disclosures are independent and keep their state through filtering and mode changes", async () => {
  const { api, user, stream } = openFleet();
  await screen.findByRole("heading", { name: "Atlas" });
  expect(card("Atlas").getByRole("heading", { name: "Temperatures" })).toBeTruthy();
  await user.click(view("Compact"));
  const details = card("Atlas").getByRole("button", { name: "Show details, Atlas" });
  expect(details.getAttribute("aria-expanded")).toBe("false");
  expect(card("Atlas").queryByRole("heading", { name: "Temperatures" })).toBeNull();
  expect(card("Atlas").getByText("Door open")).toBeTruthy();
  expect(card("Atlas").getByRole("button", { name: "1 notice from the printer" })).toBeTruthy();
  expect(card("Atlas").queryByText(/dBm/)).toBeNull();
  expect(card("Atlas").getByText("bracket.3mf")).toBeTruthy();
  expect(card("Atlas").getByText("62%")).toBeTruthy();
  expect(card("Atlas").getByText("Paused", { exact: true })).toBeTruthy();

  details.focus();
  await user.keyboard("{Enter}");
  expect(document.activeElement === details).toBe(true);
  expect(details.getAttribute("aria-expanded")).toBe("true");
  expect(document.getElementById(details.getAttribute("aria-controls") ?? "")?.hidden).toBe(false);
  expect(card("Atlas").getByRole("heading", { name: "Temperatures" })).toBeTruthy();
  expect(card("Atlas").getByText(/dBm/)).toBeTruthy();
  expect(card("Atlas").queryByRole("button", { name: "1 notice from the printer" })).toBeNull();
  await user.click(card("Core One").getByRole("button", { name: "Show details, Core One" }));
  expect(card("Core One").getByRole("heading", { name: "Temperatures" })).toBeTruthy();
  expect(details.getAttribute("aria-expanded")).toBe("true");

  await user.click(screen.getByRole("checkbox", { name: "Hide offline" }));
  expect(screen.queryByRole("heading", { name: "Core One" })).toBeNull();
  await user.click(view("Cards"));
  expect(card("Atlas").getByRole("button", { name: "Hide details, Atlas" })).toBeTruthy();
  await user.click(view("Compact"));
  await user.click(screen.getByRole("checkbox", { name: "Hide offline" }));
  expect(card("Atlas").getByRole("button", { name: "Hide details, Atlas" })).toBeTruthy();
  expect(card("Core One").getByRole("button", { name: "Hide details, Core One" })).toBeTruthy();
  expect(api.sent("POST", "/api/printers/1/controls")).toHaveLength(0);
  expect(api.sent("POST", "/api/printers/2/controls")).toHaveLength(0);
  expect(stream.opened()).toBe(1);
});

test("a new fleet visit uses the saved default, and temporary choices never write it", async () => {
  const { api, user, mounted } = openFleet([atlas], "compact");
  await screen.findByRole("button", { name: "Show details, Atlas" });
  expect(view("Compact").getAttribute("aria-pressed")).toBe("true");
  await user.click(card("Atlas").getByRole("button", { name: "Show details, Atlas" }));
  await user.click(view("Cards"));
  expect(view("Cards").getAttribute("aria-pressed")).toBe("true");
  await user.click(card("Atlas").getByRole("button", { name: "Hide details, Atlas" }));
  mounted.unmount();

  render(<WorkshopScreen />);
  await screen.findByRole("button", { name: "Show details, Atlas" });
  expect(view("Compact").getAttribute("aria-pressed")).toBe("true");
  await user.click(view("Cards"));
  expect(card("Atlas").getByRole("button", { name: "Hide details, Atlas" })).toBeTruthy();
  expect(api.sent("PUT", "/api/printers/display-preference")).toHaveLength(0);
});

test("restoring a cached visit resets the per-printer choices in both layouts", async () => {
  const { user } = openFleet([atlas], "cards");
  await user.click(await screen.findByRole("button", { name: "Hide details, Atlas" }));
  await user.click(view("Compact"));
  await user.click(screen.getByRole("button", { name: "Show details, Atlas" }));

  // Deliver the event to the mounted fleet; the DOM test doesn't simulate browser history.
  await act(async () => window.dispatchEvent(Object.assign(new Event("pageshow"), { persisted: true })));
  expect(view("Cards").getAttribute("aria-pressed")).toBe("true");
  expect(screen.getByRole("button", { name: "Hide details, Atlas" })).toBeTruthy();
  await user.click(view("Compact"));
  expect(screen.getByRole("button", { name: "Show details, Atlas" })).toBeTruthy();
});

test("a slow preference read doesn't overwrite a layout selected on the fleet", async () => {
  const loaded = Promise.withResolvers<{ body: { default_view: "compact"; profile_scope: string } }>();
  const api = workshop([atlas]);
  api.route("GET /api/printers/display-preference", () => loaded.promise);
  const user = userEvent.setup();
  render(<WorkshopScreen />);

  await screen.findByText("bracket.3mf");
  expect(card("Atlas").getByRole("button", { name: "Resume" })).toBeTruthy();
  await user.click(view("Cards"));
  await act(async () => loaded.resolve({ body: { default_view: "compact", profile_scope: profile } }));
  await screen.findByRole("heading", { name: "Temperatures" });
  expect(view("Cards").getAttribute("aria-pressed")).toBe("true");
  expect(card("Atlas").queryByRole("button", { name: "Show details, Atlas" })).toBeNull();
});

test("a late Compact default keeps a heater panel open to show the command refusal", async () => {
  const loaded = Promise.withResolvers<{ body: { default_view: "compact"; profile_scope: string } }>();
  const command = Promise.withResolvers<{ status: number; body: { error: string } }>();
  const api = workshop([{ ...atlas, job_state: "standby", settable: ["bed"] }]);
  api.route("GET /api/printers/display-preference", () => loaded.promise);
  api.route("POST /api/printers/1/controls", () => command.promise);
  const user = userEvent.setup();
  render(<WorkshopScreen />);

  await user.click(await screen.findByRole("button", { name: /Bed 60°/ }));
  const panel = within(screen.getByRole("dialog", { name: "Bed" }));
  await user.click(panel.getByText("Details and Set temperature"));
  await user.click(panel.getByRole("button", { name: "Turn off" }));
  expect(api.sent("POST", "/api/printers/1/controls")).toHaveLength(1);

  await act(async () => loaded.resolve({ body: { default_view: "compact", profile_scope: profile } }));
  await act(async () => command.resolve({ status: 409, body: { error: "printing" } }));
  expect(await panel.findByText("Temperatures can be set when the printer is idle.")).toBeTruthy();
  expect(view("Cards").getAttribute("aria-pressed")).toBe("true");
});

test("switching layouts keeps focus on the selector even when the focused reading disappears", async () => {
  openFleet([{ ...atlas, job_state: "standby", settable: ["bed"] }]);
  const reading = await screen.findByRole("button", { name: /Bed 60°/ });
  reading.focus();

  // Some browsers activate a clicked button without first moving focus to it.
  const compact = view("Compact");
  act(() => compact.click());
  expect(reading.isConnected).toBe(false);
  expect(document.activeElement === compact).toBe(true);
});
