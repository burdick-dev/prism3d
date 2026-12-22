import { afterEach, expect, test } from "bun:test";
import type { SampleInput, SampleResult } from "@prism3d/shared/sample-api";
import { fireEvent, screen } from "@testing-library/dom";
import { LitElement } from "lit";
import { fakeSampleApi } from "../../../../../../../shared/web/__tests__/sample-api";
import { element } from "../record";

customElements.define("sample-record", element);

function mount(input: SampleInput, id = "first") {
  const element = Object.assign(document.createElement("sample-record"), input);
  if (!(element instanceof LitElement)) throw new Error("The sample Custom Element is not registered");
  element.setAttribute("record-id", id);
  document.body.append(element);
  return element;
}

afterEach(() => document.body.replaceChildren());

test("renders the record in light DOM and publishes the selected ID", async () => {
  mount({ api: fakeSampleApi(new Map([["first", { status: "ready", name: "First record" }]])) });
  await screen.findByRole("heading", { name: "First record" });
  const selection = new Promise((resolve) => {
    document.body.addEventListener(
      "sample-record-selected",
      (event) => resolve(event instanceof CustomEvent ? event.detail : null),
      { once: true },
    );
  });
  fireEvent.click(screen.getByRole("button", { name: "Select sample" }));
  expect(await selection).toEqual({ recordId: "first" });
});

test("shows a labelled loading state before reporting an empty record", async () => {
  const result = Promise.withResolvers<SampleResult>();
  mount({ api: fakeSampleApi(new Map([["first", result.promise]])) });
  expect(await screen.findByRole("status", { name: "Loading record" })).toBe(screen.getByLabelText("Loading record"));
  result.resolve({ status: "empty" });
  expect(await screen.findByRole("status", { name: "No record" })).toBe(screen.getByLabelText("No record"));
});

test("shows an empty state when no record ID was supplied", async () => {
  const element = mount({ api: fakeSampleApi(new Map()) }, "");
  element.removeAttribute("record-id");
  expect(await screen.findByRole("status", { name: "No record" })).toBe(screen.getByLabelText("No record"));
  expect(element.hasAttribute("api")).toBe(false);
});

test("distinguishes signed out from a read failure", async () => {
  mount({ api: fakeSampleApi(new Map([["first", { status: "signed-out" }]])) });
  expect(await screen.findByRole("status", { name: "Signed out" })).toBe(screen.getByLabelText("Signed out"));
  expect(screen.queryByRole("alert")).toBeNull();
});

test("recovers from an unavailable API when the reader retries", async () => {
  const result = Promise.withResolvers<SampleResult>();
  const records = new Map([["first", result.promise]]);
  mount({ api: fakeSampleApi(records) });
  result.reject(new Error("Fixture unavailable"));
  await screen.findByRole("alert");
  records.set("first", Promise.resolve({ status: "ready", name: "Recovered record" }));
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  await screen.findByRole("heading", { name: "Recovered record" });
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a late answer cannot replace a new record", async () => {
  const first = Promise.withResolvers<SampleResult>();
  const element = mount({
    api: fakeSampleApi(
      new Map<string, SampleResult | Promise<SampleResult>>([
        ["first", first.promise],
        ["second", { status: "ready", name: "Second record" }],
      ]),
    ),
  });
  await screen.findByRole("status", { name: "Loading record" });
  element.setAttribute("record-id", "second");
  const heading = await screen.findByRole("heading", { name: "Second record" });
  first.resolve({ status: "ready", name: "Stale record" });
  // Let the settled response and any Lit update it queued run before checking what survived.
  await new Promise<void>((resolve) => setImmediate(resolve));
  expect(screen.getByRole("heading", { name: "Second record" })).toBe(heading);
});

test("reconnecting reads again even without new inputs", async () => {
  const records = new Map<string, SampleResult>([["first", { status: "ready", name: "Before disconnect" }]]);
  const element = mount({ api: fakeSampleApi(records) });
  await screen.findByRole("heading", { name: "Before disconnect" });
  element.remove();
  records.set("first", { status: "ready", name: "After reconnect" });
  document.body.append(element);
  expect(await screen.findByRole("heading", { name: "After reconnect" })).toBe(screen.getByText("After reconnect"));
});
