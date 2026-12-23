import { afterEach, expect, jest, spyOn, test } from "bun:test";
import { setImmediate as flush } from "node:timers/promises";
import { within } from "@testing-library/dom";
import type { OverlayData } from "../../../overlay/graphics";
import { element } from "../overlay";

const tag = "printers-overlay";
customElements.define(tag, element);

let mounted: InstanceType<typeof element> | undefined;
let restoreFetch: (() => void) | undefined;

afterEach(() => {
  mounted?.remove();
  mounted = undefined;
  restoreFetch?.();
  restoreFetch = undefined;
  jest.useRealTimers();
  window.history.replaceState(null, "", "/");
});

function address(fragment: string, query = "") {
  window.history.replaceState(null, "", `/overlay${query}#${fragment}`);
  window.dispatchEvent(new Event("hashchange"));
}

function mount(fragment: string, query: string, respond: (request: Request) => Response | Promise<Response>) {
  address(fragment, query);
  const requests: Request[] = [];
  const cacheModes: (RequestCache | undefined)[] = [];
  const reply = async (input: RequestInfo | URL, init?: RequestInit) => {
    const request = new Request(input instanceof Request ? input : new URL(input, window.location.href), init);
    requests.push(request);
    cacheModes.push(init?.cache);
    if (request.method !== "GET" || new URL(request.url).pathname !== "/api/overlay") {
      throw new Error("An OBS source may only read its bearer endpoint");
    }
    return respond(request);
  };
  const fetch = spyOn(globalThis, "fetch").mockImplementation(
    Object.assign(reply, { preconnect: globalThis.fetch.preconnect }),
  );
  restoreFetch = () => fetch.mockRestore();
  const host = document.createElement(tag);
  if (!(host instanceof element)) throw new Error("The app publication must mount as a custom element");
  document.body.append(host);
  mounted = host;
  const screen = within(host);
  return {
    host,
    screen,
    requests,
    cacheModes,
    async drawn() {
      await flush(); // Let the fake fetch, JSON body and Lit update settle on this event-loop turn.
      await host.updateComplete;
    },
  };
}

function response(data: OverlayData) {
  return Response.json({ data });
}

const sample: OverlayData = {
  name: "Atlas",
  model: "Model B",
  status: "Printing",
  file: "private.gcode",
  progress: 64,
  layer: 192,
  total_layers: 300,
  left: 4680,
  nozzle: 218.2,
  bed: 60,
  chamber: 33,
};

test("without a fragment the source stays silent; only a fragment authorizes a cookie-free read", async () => {
  const query = "?fps=2&token=not-a-grant";
  const view = mount("", query, () => response({ name: "Atlas" }));
  await view.drawn();
  expect(view.host.textContent).toBe("");
  expect(view.requests).toEqual([]);

  address("demo%2Dgrant", query);
  expect((await view.screen.findByTitle("Atlas")).textContent).toBe("Atlas");
  expect(
    view.requests.map((request) => ({
      url: request.url,
      method: request.method,
      credentials: request.credentials,
      redirect: request.redirect,
      bearer: request.headers.get("Authorization"),
    })),
  ).toEqual([
    {
      url: "http://localhost/api/overlay",
      method: "GET",
      credentials: "omit",
      redirect: "error",
      bearer: "Bearer demo%2Dgrant",
    },
  ]);
  expect(view.cacheModes).toEqual(["no-store"]);
  expect(view.host.outerHTML).not.toContain("demo%2Dgrant"); // allow-text-assert: a credential never enters markup.
  expect(view.screen.queryByRole("link")).toBeNull();
  expect(view.screen.queryByRole("button")).toBeNull();
});

test("discovery loss blanks the source, recovery restores it, and a denial stops retrying", async () => {
  jest.useFakeTimers();
  let next = response({ name: "Atlas" });
  const view = mount("one", "", () => next);
  await view.drawn();
  expect(view.screen.getByTitle("Atlas").textContent).toBe("Atlas");

  next = new Response(null, { status: 503 });
  jest.advanceTimersByTime(2000);
  await view.drawn();
  expect(view.host.textContent).toBe("");

  next = response({ name: "Recovered" });
  jest.advanceTimersByTime(2000);
  await view.drawn();
  expect(view.screen.getByTitle("Recovered").textContent).toBe("Recovered");

  next = new Response(null, { status: 401 });
  jest.advanceTimersByTime(2000);
  await view.drawn();
  expect(view.host.textContent).toBe("");
  next = response({ name: "Denied" });
  jest.advanceTimersByTime(10000);
  await view.drawn();
  expect(view.host.textContent).toBe("");
  expect(view.requests).toHaveLength(4); // A terminal denial must not send any more bearer requests.
  expect(window.location.pathname).toBe("/overlay");
});

test("a stalled read aborts after five seconds and the grant can recover on the next poll", async () => {
  jest.useFakeTimers();
  let first: Request | undefined;
  const view = mount("one", "", (request) => {
    if (first) return response({ name: "Recovered" });
    first = request;
    return new Promise((_resolve, reject) => {
      request.signal.addEventListener("abort", () => reject(new DOMException("Cancelled", "AbortError")), {
        once: true,
      });
    });
  });
  await view.drawn();
  jest.advanceTimersByTime(4999);
  expect(first?.signal.aborted).toBe(false);
  jest.advanceTimersByTime(1);
  expect(first?.signal.aborted).toBe(true);
  await view.drawn();
  expect(view.host.textContent).toBe("");
  jest.advanceTimersByTime(2000);
  await view.drawn();
  expect(view.screen.getByTitle("Recovered").textContent).toBe("Recovered");
});

test("removing or replacing the fragment aborts outstanding reads and ignores a superseded response", async () => {
  const old = Promise.withResolvers<Response>();
  const view = mount("before", "", (request) =>
    request.headers.get("Authorization") === "Bearer before" ? old.promise : response({ name: "Current" }),
  );
  await view.drawn();
  address("after");
  expect((await view.screen.findByTitle("Current")).textContent).toBe("Current");
  old.resolve(response({ name: "Old" }));
  await view.drawn();
  expect(view.requests[0]?.signal.aborted).toBe(true);
  expect(view.screen.queryByTitle("Old")).toBeNull();
  expect(view.screen.getByTitle("Current").textContent).toBe("Current");

  address("");
  await view.drawn();
  expect(view.host.textContent).toBe("");
});

test("disconnect drops the pending read and hash listener; reconnect follows the current fragment", async () => {
  const old = Promise.withResolvers<Response>();
  const view = mount("before", "", (request) =>
    request.headers.get("Authorization") === "Bearer before" ? old.promise : response({ name: "Current" }),
  );
  view.host.remove();
  address("after");
  old.resolve(response({ name: "Old" }));
  await view.drawn();
  expect(view.requests[0]?.signal.aborted).toBe(true);
  expect(view.host.textContent).toBe("");
  expect(view.requests).toHaveLength(1); // A detached element must not send the replacement credential.

  document.body.append(view.host);
  expect((await view.screen.findByTitle("Current")).textContent).toBe("Current");
});

test("the default artwork shows only the chosen public details", async () => {
  const view = mount("one", "", () => response(sample));
  const { screen } = view;
  const progress = await screen.findByRole("progressbar", { name: "Job progress", value: { now: 64 } });
  expect(progress.getAttribute("aria-valuenow")).toBe("64");
  for (const text of [
    "Prism3D",
    "Atlas",
    "Printing",
    "64%",
    "1 h 18 min left",
    "Layer 192 of 300",
    "Nozzle 218°C",
    "Bed 60°C",
  ]) {
    expect(screen.getByText(text).textContent?.trim()).toBe(text);
  }
  expect(screen.queryByTitle("private.gcode")).toBeNull();
  expect(screen.queryByTitle("Model B")).toBeNull();
  expect(screen.queryByText("Chamber 33°C")).toBeNull();
});

test("a graphics-only link redraws with the selected fields and does not mount the granted camera", async () => {
  const view = mount("before", "", () => Response.json({ data: sample, camera: { kind: "rtsp" } }));
  await view.screen.findByRole("progressbar", { value: { now: 64 } });
  address("after", "?fields=model,file,chamber&logo=0&video=0");
  expect((await view.screen.findByTitle("private.gcode")).textContent).toBe("private.gcode");
  expect(view.screen.getByTitle("Model B").textContent).toBe("Model B");
  expect(view.screen.getByText("Chamber 33°C").textContent).toBe("Chamber 33°C");
  expect(view.screen.queryByRole("progressbar")).toBeNull();
  expect(view.screen.queryByTitle("Atlas")).toBeNull();
  expect(view.screen.queryByText("Prism3D")).toBeNull();
  expect(view.screen.queryByLabelText("Camera")).toBeNull();
  expect(view.screen.queryByAltText("")).toBeNull();
});

test("real zero readings remain visible, while missing readings and blank labels do not leave placeholders", async () => {
  let data: OverlayData = { progress: 0, layer: 0, left: 0, bed: 0 };
  const view = mount("one", "?logo=0", () => response(data));
  const progress = await view.screen.findByRole("progressbar", { value: { now: 0 } });
  expect(progress.getAttribute("aria-valuenow")).toBe("0");
  for (const text of ["0%", "Layer 0", "0 min left", "Bed 0°C"]) {
    expect(view.screen.getByText(text).textContent).toBe(text);
  }

  data = { name: " ", status: "", total_layers: 42 };
  address("two", "?logo=0");
  await view.drawn();
  expect(view.screen.queryByRole("progressbar")).toBeNull();
  expect(view.host.textContent?.trim()).toBe("");
});

test("without a video decoder the authorized status is still visible and no video is left behind", async () => {
  const view = mount("one", "?fps=0", () =>
    Response.json({
      data: { status: "Paused" },
      camera: {
        kind: "rtsp",
        orientation: { rotation: 90, flip_horizontal: true, flip_vertical: false, aspect_ratio: null },
      },
    }),
  );
  expect((await view.screen.findByTitle("Paused")).textContent).toBe("Paused");
  expect(view.screen.queryByLabelText("Camera")).toBeNull();
  expect(view.screen.queryByAltText("")).toBeNull();
});

test.each([
  {},
  { data: [] },
  { data: { name: 42 } },
  { data: { progress: "52%" } },
  { data: { name: "Atlas" }, camera: { kind: "elsewhere" } },
  { data: { name: "Atlas" }, camera: { kind: "rtsp", mjpeg_fallback: "yes" } },
  { data: { name: "Atlas" }, camera: { kind: "rtsp", orientation: { rotation: "90" } } },
])("an invalid bearer answer displays nothing (%j)", async (invalid) => {
  const view = mount("one", "", () => Response.json(invalid));
  await view.drawn();
  expect(view.host.textContent).toBe("");
});
