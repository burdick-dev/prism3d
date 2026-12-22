import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, fireEvent, render, screen, waitFor, within } from "../../__tests__/as-admin";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems } from "../../__tests__/items";
import type { PrinterError } from "../data/errors";
import type { Camera, Printer } from "../data/printers";
import { WorkshopScreen } from "../screen";
import { printer, u1Model } from "./fixtures";

const camera: Camera = { kind: "mjpeg", shown: "http://u1.local/webcam/" };

/** Printers whose light follows the controls the screen sends, each with a camera. */
function workshop(...printers: Partial<Printer>[]) {
  let current = printers.map((each, index) =>
    printer({ id: String(index + 1), name: `U${index + 1}`, camera, ...each }),
  );
  const api = fakeApi({
    "GET /api/printers": () => ({ body: current }),
    "GET /api/printer-models": { body: [u1Model] },
  });
  for (const each of current) {
    api.route(`POST /api/printers/${each.id}/controls`, (sent) => {
      const control = (sent.body as { control: string }).control;
      current = current.map((one) => (one.id === each.id ? { ...one, light_on: control === "light_on" } : one));
      return { status: 204 };
    });
  }
  const view = render(<WorkshopScreen />);
  const controls = (id = "1") => api.sent("POST", `/api/printers/${id}/controls`).map((sent) => sent.body);
  return { api, view, controls, user: userEvent.setup() };
}

const watch = async (user: ReturnType<typeof userEvent.setup>, name = "U1") =>
  user.click(await screen.findByRole("button", { name: `Camera on ${name}` }));

describe("the light while a feed shows", () => {
  test("turns on with the feed, and off with it when the feed turned it on", async () => {
    const { user, controls } = workshop({ light_on: false });
    await watch(user);
    expect(controls()).toEqual([{ control: "light_on" }]);
    const feed = within(screen.getByRole("region", { name: "U1 camera" }));
    await waitFor(() => expect(feed.getByRole("button", { name: "Light" }).getAttribute("aria-pressed")).toBe("true"));
    await watch(user);
    expect(controls()).toEqual([{ control: "light_on" }, { control: "light_off" }]);
  });

  test("stays on after the feed when it was already on", async () => {
    const { user, controls } = workshop({ light_on: true });
    await watch(user);
    await watch(user);
    expect(controls()).toEqual([]);
  });

  test("the camera light describes the next action on hover", async () => {
    const { user, controls } = workshop({ light_on: true });
    await watch(user);
    const feed = within(screen.getByRole("region", { name: "U1 camera" }));
    const light = feed.getByRole("button", { name: "Light", pressed: true });
    await user.hover(light);
    expect(feed.getByRole("tooltip").textContent).toBe("Turn light off");
    expect(controls()).toEqual([]);
  });

  test("is left alone on a printer with no light Prism3D can switch", async () => {
    const { user, controls } = workshop({ light_on: null });
    await watch(user);
    expect(screen.queryByRole("button", { name: "Light" })).toBeNull();
    expect(controls()).toEqual([]);
  });

  test("turns off when the page closes with the feed open", async () => {
    const { user, controls, view } = workshop({ light_on: false });
    await watch(user);
    view.unmount();
    await waitFor(() => expect(controls()).toEqual([{ control: "light_on" }, { control: "light_off" }]));
  });

  test("turns off when a link leaves the page, which closes it without unmounting", async () => {
    const { user, controls } = workshop({ light_on: false });
    await watch(user);
    await waitFor(() => expect(controls()).toHaveLength(1));
    act(() => window.dispatchEvent(new Event("pagehide")));
    await waitFor(() => expect(controls()).toEqual([{ control: "light_on" }, { control: "light_off" }]));
  });

  test("a restored visit starts with card cameras closed and does not turn their lights back on", async () => {
    const { user, controls } = workshop({ light_on: false });
    await watch(user);
    await user.click(screen.getByRole("button", { name: "Float the camera" }));
    expect(screen.getByRole("button", { name: "Close" })).toBeTruthy();
    await act(async () => window.dispatchEvent(new Event("pagehide")));
    await waitFor(() => expect(controls()).toEqual([{ control: "light_on" }, { control: "light_off" }]));

    await act(async () => window.dispatchEvent(Object.assign(new Event("pageshow"), { persisted: true })));
    expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
    expect(screen.getByRole("button", { name: "Camera on U1", pressed: false })).toBeTruthy();
    expect(controls()).toEqual([{ control: "light_on" }, { control: "light_off" }]);
  });

  test("closing the page while the light on is unanswered sends the light off after it", async () => {
    const { api, user, controls } = workshop({ light_on: false });
    let answer: () => void = () => {};
    api.route(
      "POST /api/printers/1/controls",
      () => new Promise((resolve) => (answer = () => resolve({ status: 204 }))),
    );
    await watch(user);
    act(() => window.dispatchEvent(new Event("pagehide")));
    await Promise.resolve();
    expect(controls()).toEqual([{ control: "light_on" }]);
    answer();
    await waitFor(() => expect(controls()).toEqual([{ control: "light_on" }, { control: "light_off" }]));
  });

  test("a quick open and close sends the light off only after the light on is answered", async () => {
    const { api, user, controls } = workshop({ light_on: false });
    let answer: () => void = () => {};
    api.route(
      "POST /api/printers/1/controls",
      () => new Promise((resolve) => (answer = () => resolve({ status: 204 }))),
    );
    await watch(user);
    await watch(user);
    expect(controls()).toEqual([{ control: "light_on" }]);
    answer();
    await waitFor(() => expect(controls()).toEqual([{ control: "light_on" }, { control: "light_off" }]));
  });

  test("can be switched from the feed", async () => {
    const { user, controls } = workshop({ light_on: false });
    await watch(user);
    const light = within(screen.getByRole("region", { name: "U1 camera" })).getByRole("button", { name: "Light" });
    await waitFor(() => expect(light.getAttribute("aria-pressed")).toBe("true"));
    await user.click(light);
    expect(controls().at(-1)).toEqual({ control: "light_off" });
  });
});

describe("the floating viewer", () => {
  test("moves only one feed out of the card, and Close returns it", async () => {
    const { user } = workshop({});
    await watch(user);
    await user.click(screen.getByRole("button", { name: "Float the camera" }));
    const floating = within(screen.getByRole("region", { name: "U1 camera" }));
    expect(screen.getAllByRole("img", { name: "Live camera" })).toHaveLength(1);
    expect(floating.queryByRole("button", { name: "Float the camera" })).toBeNull();
    await user.click(floating.getByRole("button", { name: "Close" }));
    expect(screen.getByRole("button", { name: "Float the camera" })).toBeTruthy();
    expect(screen.getAllByRole("img", { name: "Live camera" })).toHaveLength(1);
  });

  test("holds one printer: floating another sends the first back to its card", async () => {
    const { user } = workshop({}, {});
    await watch(user, "U1");
    await watch(user, "U2");
    const [first, second] = firstItems(screen.getAllByRole("button", { name: "Float the camera" }), 2);
    await user.click(first);
    await user.click(second);
    expect(
      within(screen.getByRole("region", { name: "U2 camera" })).getByRole("button", { name: "Close" }),
    ).toBeTruthy();
    const card = within(screen.getByRole("region", { name: "U1 camera" }));
    expect(card.getByRole("button", { name: "Float the camera" })).toBeTruthy();
    expect(card.getByRole("img", { name: "Live camera" })).toBeTruthy();
  });

  test("stays, with its way back, when a search hides its printer's card", async () => {
    const { user, controls } = workshop({ light_on: false });
    await watch(user);
    await user.click(screen.getByRole("button", { name: "Float the camera" }));
    await user.type(screen.getByRole("textbox", { name: "Find a printer" }), "nothing");
    expect(screen.getByRole("heading", { name: "No matching printers" })).toBeTruthy();
    const floating = screen.getByRole("region", { name: "U1 camera" });
    await user.click(within(floating).getByRole("button", { name: "Light" }));
    expect(controls().at(-1)).toEqual({ control: "light_off" });
    await user.click(within(floating).getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("region", { name: "U1 camera" })).toBeNull();
  });

  test("closes with the card's camera button, and the light goes off with it", async () => {
    const { user, controls } = workshop({ light_on: false });
    await watch(user);
    await user.click(screen.getByRole("button", { name: "Float the camera" }));
    await watch(user);
    expect(screen.queryByRole("region", { name: "U1 camera" })).toBeNull();
    expect(controls().at(-1)).toEqual({ control: "light_off" });
  });
});

describe("zooming a feed", () => {
  test("the buttons and the wheel step the zoom between 100% and 400%", async () => {
    const { user } = workshop({});
    await watch(user);
    const feed = within(screen.getByRole("region", { name: "U1 camera" }));
    const zoomOut = feed.getByRole("button", { name: "Zoom out" }) as HTMLButtonElement;
    expect(feed.getByText("100%")).toBeTruthy();
    expect(zoomOut.disabled).toBe(true);
    await user.click(feed.getByRole("button", { name: "Zoom in" }));
    expect(feed.getByText("125%")).toBeTruthy();
    const picture = feed.getByRole("img", { name: "Live camera" });
    expect(picture.style.transform).toBe("translate(0px, 0px) scale(1.25)");
    fireEvent.wheel(picture.parentElement as HTMLElement, { deltaY: -100 });
    expect(feed.getByText("150%")).toBeTruthy();
    for (let step = 0; step < 12; step++) await user.click(feed.getByRole("button", { name: "Zoom in" }));
    expect(feed.getByText("400%")).toBeTruthy();
    await user.click(zoomOut);
    expect(feed.getByText("375%")).toBeTruthy();
  });

  test("a zoomed picture can be dragged, and is centered again at 100%", async () => {
    const { user } = workshop({});
    await watch(user);
    const feed = within(screen.getByRole("region", { name: "U1 camera" }));
    const picture = feed.getByRole("img", { name: "Live camera" });
    fireEvent.pointerDown(picture, { pointerId: 1, clientX: 10, clientY: 10 });
    fireEvent.pointerMove(picture, { pointerId: 1, clientX: 30, clientY: 15 });
    expect(picture.style.transform).toBe("translate(0px, 0px) scale(1)");
    await user.click(feed.getByRole("button", { name: "Zoom in" }));
    fireEvent.pointerMove(picture, { pointerId: 1, clientX: 50, clientY: 20 });
    expect(picture.style.transform).toBe("translate(20px, 5px) scale(1.25)");
    fireEvent.pointerUp(picture, { pointerId: 1 });
    await user.click(feed.getByRole("button", { name: "Zoom out" }));
    expect(picture.style.transform).toBe("translate(0px, 0px) scale(1)");
  });

  test("two fingers pinch the zoom", async () => {
    const { user } = workshop({});
    await watch(user);
    const feed = within(screen.getByRole("region", { name: "U1 camera" }));
    const picture = feed.getByRole("img", { name: "Live camera" });
    fireEvent.pointerDown(picture, { pointerId: 1, clientX: 100, clientY: 100 });
    fireEvent.pointerDown(picture, { pointerId: 2, clientX: 140, clientY: 100 });
    fireEvent.pointerMove(picture, { pointerId: 2, clientX: 180, clientY: 100 });
    expect(feed.getByText("200%")).toBeTruthy();
  });

  test("a slow pinch of many small moves adds up", async () => {
    const { user } = workshop({});
    await watch(user);
    const feed = within(screen.getByRole("region", { name: "U1 camera" }));
    const picture = feed.getByRole("img", { name: "Live camera" });
    fireEvent.pointerDown(picture, { pointerId: 1, clientX: 0, clientY: 0 });
    fireEvent.pointerDown(picture, { pointerId: 2, clientX: 100, clientY: 0 });
    for (let x = 100.25; x <= 150; x += 0.25) fireEvent.pointerMove(picture, { pointerId: 2, clientX: x, clientY: 0 });
    expect(feed.getByText("150%")).toBeTruthy();
  });
});

describe("full screen", () => {
  test("fills the screen with the feed and its controls, and leaves it again", async () => {
    const element = HTMLElement.prototype as { requestFullscreen?: (() => Promise<void>) | undefined };
    const saved = { request: element.requestFullscreen, exit: document.exitFullscreen };
    let filled: Element | null = null;
    const changed = () => document.dispatchEvent(new Event("fullscreenchange"));
    Object.defineProperty(document, "fullscreenElement", { configurable: true, get: () => filled });
    element.requestFullscreen = async function (this: Element) {
      filled = this;
      changed();
    };
    document.exitFullscreen = async () => {
      filled = null;
      changed();
    };
    try {
      const { user } = workshop({});
      await watch(user);
      const feed = within(screen.getByRole("region", { name: "U1 camera" }));
      const button = feed.getByRole("button", { name: "Full screen" });
      await user.click(button);
      expect((filled as Element | null)?.className).toBe("camera-feed");
      expect(button.getAttribute("aria-pressed")).toBe("true");
      await user.click(button);
      expect(filled).toBeNull();
      expect(button.getAttribute("aria-pressed")).toBe("false");
    } finally {
      element.requestFullscreen = saved.request;
      document.exitFullscreen = saved.exit;
      Reflect.deleteProperty(document, "fullscreenElement");
    }
  });
});

describe("the floating viewer and a message about the camera", () => {
  test("printer messages remain with the card, outside the floating feed", async () => {
    const monitoringOff: PrinterError = {
      message: "monitor.unavailable",
      category: "monitor",
      level: "info",
      place: "camera",
      title: "Print monitoring is off",
      detail: "A camera or sensor isn't working, so the printer can't watch this print.",
    };
    const { user } = workshop({ errors: [monitoringOff] });
    await watch(user);
    await user.click(screen.getByRole("button", { name: "Float the camera" }));
    const floating = within(screen.getByRole("region", { name: "U1 camera" }));
    expect(floating.queryByRole("region", { name: "Print monitoring is off" })).toBeNull();
    await user.click(floating.getByRole("button", { name: "Close" }));
    const card = within(screen.getByRole("region", { name: "U1 camera" }));
    expect(card.getByRole("region", { name: "Print monitoring is off" })).toBeTruthy();
  });
});
