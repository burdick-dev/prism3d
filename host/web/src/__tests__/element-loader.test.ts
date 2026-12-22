import { afterEach, expect, test } from "bun:test";
import { elementLoader } from "@prism3d/shared/elements";
import { stylesheetReplies } from "../../../../shared/web/__tests__/asset-api";
import type { PublishedElement } from "../../../../shared/web/src/manifest";

const item = (tag: string): PublishedElement => ({
  tag,
  module: `@prism3d/loader/${tag}`,
  script: `elements/${tag}.js`,
  stylesheet: `./elements/${tag}.css`,
});

function stylesheet(tag: string) {
  const link = document.querySelector(`link[href="/elements/${tag}.css"]`);
  if (!(link instanceof HTMLLinkElement)) throw new Error(`No pending stylesheet for ${tag}`);
  return link;
}

afterEach(() => {
  document.head.replaceChildren();
  stylesheetReplies.clear();
});

test("parallel placements share the first load but each gets its own element", async () => {
  class Entry extends HTMLElement {}
  const publication = item("loader-shared");
  const reply = Promise.withResolvers<number>();
  stylesheetReplies.set(new URL(publication.stylesheet, document.baseURI).pathname, reply.promise);
  const place = elementLoader(async () => ({ element: Entry }));
  const first = place(publication);
  const second = place(publication);
  expect(customElements.get(publication.tag)).toBeUndefined();
  reply.resolve(200);
  const [left, right] = await Promise.all([first, second]);
  expect(left).toBeInstanceOf(Entry);
  expect(right).toBeInstanceOf(Entry);
  expect(left).not.toBe(right);
  expect(document.head.querySelectorAll("link")).toHaveLength(1);
});

test("a stylesheet failure leaves no registration and does not retry within the document", async () => {
  class Entry extends HTMLElement {}
  const publication = item("loader-broken-css");
  const place = elementLoader(async () => ({ element: Entry }));
  const placement = place(publication);
  const failed = await placement.catch((error: unknown) => error);
  expect(failed).toBeInstanceOf(Error);
  expect(customElements.get(publication.tag)).toBeUndefined();
  expect(document.head.querySelector("link")).toBeNull();
  expect(await place(publication).catch((error: unknown) => error)).toBe(failed);
});

test.each([
  ["cross-origin CSS", { stylesheet: "https://untrusted.invalid/element.css" }],
  ["a script instead of CSS", { stylesheet: "/elements/element.js" }],
  ["a document with a URL fragment", { stylesheet: "/elements/element.css#other" }],
  ["a foreign module specifier", { module: "/elements/loader-foreign.js" }],
])("does not load %s as a published element", async (_, override) => {
  const publication = { ...item("loader-foreign"), ...override };
  const place = elementLoader(async () => ({ element: class extends HTMLElement {} }));
  await expect(place(publication)).rejects.toBeInstanceOf(TypeError);
  expect(document.head.querySelector("link")).toBeNull();
  expect(customElements.get(publication.tag)).toBeUndefined();
});

test("an invalid module removes its stylesheet and does not block another element", async () => {
  class Remaining extends HTMLElement {}
  const broken = item("loader-broken-module");
  const other = item("loader-independent");
  stylesheetReplies.set(new URL(broken.stylesheet, document.baseURI).pathname, 200);
  stylesheetReplies.set(new URL(other.stylesheet, document.baseURI).pathname, 200);
  const place = elementLoader(async (name) => (name === other.module ? { element: Remaining } : {}));
  const failure = place(broken);
  const removed = stylesheet(broken.tag);
  const success = place(other);
  expect(await failure.catch((error: unknown) => error)).toBeInstanceOf(Error);
  expect(removed.isConnected).toBe(false);
  expect(await success).toBeInstanceOf(Remaining);
});
