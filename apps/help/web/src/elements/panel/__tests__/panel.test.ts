import { afterEach, expect, test } from "bun:test";
import { BrowserRuntime } from "@prism3d/shared/runtime";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { fakeApi, resetFakeApi } from "../../../../../../../shared/web/__tests__/fake-api";
import { element } from "../panel";

customElements.define("help-panel", element);
afterEach(resetFakeApi);

const pages = [
  { id: "fixture.first", title: "First", text: "Example" },
  { id: "fixture.second", title: "Second", text: "Other" },
];
const fixture = {
  id: "fixture",
  apiBase: "/api/fixture/",
  help: { label: "Fixture", index: "/help/index.json", ids: pages.map(({ id }) => id) },
};
const index = "GET /help/index.json";
const second = "GET /help/fixture.second/index.html";
const body = new Blob(['<h2 id="target">Target</h2>'], { type: "text/html" });

function open(entry: string) {
  const runtime = new BrowserRuntime({ installed: [fixture, { id: "help", apiBase: "/api/help/" }] });
  runtime.setSession({ epoch: 1, access: { role: "guest" } });
  const panel = new element();
  panel.runtime = runtime;
  panel.setAttribute("entry", entry);
  document.body.append(panel);
  return { panel, view: within(panel), runtime };
}

test("changing the entry cancels the previous article, preserves the section and closes by request", async () => {
  let signal: AbortSignal | null | undefined;
  fakeApi({
    [index]: { body: pages },
    "GET /help/fixture.first/index.html": (_, init) => {
      signal = init?.signal;
      return new Promise(() => {});
    },
    [second]: { body },
  });
  const { panel, view } = open("fixture.first");
  await view.findByRole("dialog");
  await waitFor(() => expect(signal?.aborted).toBe(false));
  panel.setAttribute("entry", "fixture.second#target");
  const article = await view.findByRole("article", { name: "Second" });
  expect(signal?.aborted).toBe(true);
  expect(within(article).getByRole("heading", { level: 2 }).id).toBe("target");
  expect(view.getByRole("link").getAttribute("href")).toBe("/help/fixture/second#target");
  let requested = false;
  panel.addEventListener("close-help", () => {
    requested = true;
  });
  fireEvent.click(view.getByRole("button", { name: "Close help" }));
  expect(requested).toBe(true);
  expect(view.queryByRole("dialog")).toBeNull();
});

test("a panel can recover a failed index, drop signed-out data and never link to a missing page", async () => {
  const api = fakeApi({ [index]: { status: 503 }, [second]: { body } });
  const { panel, view, runtime } = open("fixture.second");
  await view.findByRole("alert");
  api.route(index, { body: pages });
  fireEvent.click(view.getByRole("button", { name: "Try again" }));
  await view.findByRole("article");
  runtime.setSession(null);
  await panel.updateComplete;
  expect(view.queryByRole("article")).toBeNull();
  panel.entry = "absent.page";
  await view.findByRole("status");
  expect(view.queryByRole("link")).toBeNull();
});
