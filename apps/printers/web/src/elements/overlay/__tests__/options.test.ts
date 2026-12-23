import { expect, test } from "bun:test";
import { defaultOverlay, type OverlayOptions, overlayUrl } from "../../../settings/overlay-options";
import { parseOverlay } from "../options";

test("the default link shows classic landscape artwork without the file name", () => {
  expect(parseOverlay("")).toEqual({
    layout: "landscape",
    style: "classic",
    size: "medium",
    fps: 5,
    opacity: 85,
    from: "#63e6ce",
    to: "#5598ff",
    logo: true,
    video: true,
    fields: ["name", "status", "progress", "layers", "left", "nozzle", "bed"],
  });
  expect(parseOverlay("").fields).not.toBe(defaultOverlay.fields);
});

test("the builder's output choices round-trip and leave the token out of the HTTP URL", () => {
  const base = new URL("https://workshop.test/ingress/settings?category=printers#builder");
  const options: OverlayOptions = {
    layout: "portrait",
    style: "ribbon",
    size: "large",
    fps: 0,
    opacity: 0,
    from: "#0123AB",
    to: "#ffaabb",
    logo: false,
    video: false,
    fields: ["file", "model", "chamber"],
  };
  const token = "test_only-123";
  const url = new URL(overlayUrl(base, options, token));
  expect(url.origin).toBe(base.origin);
  expect(url.pathname).toBe("/overlay");
  expect(url.hash).toBe(`#${token}`);
  expect(url.search).not.toContain(token); // The bearer secret must never appear in the request URL.
  expect(parseOverlay(url.search)).toEqual(options);
});

test("explicitly turning off all shared fields survives copying a link", () => {
  const options: OverlayOptions = { ...defaultOverlay, style: "minimal", size: "small", fields: [] };
  const url = new URL(overlayUrl(new URL("https://workshop.test/settings"), options, "example"));
  expect(parseOverlay(url.search)).toEqual(options);
});

test("unsupported artwork, CSS expressions, and malformed or unsupported numbers fall back independently", () => {
  const params = new URLSearchParams({
    layout: "constructor",
    style: "classic .shell",
    size: "100vw",
    fps: "5e1",
    opacity: "0%;color:red",
    from: "#123456, url(https://example.invalid)",
    to: "var(--ink)",
  });
  expect(parseOverlay(params.toString())).toEqual(defaultOverlay);
  expect(parseOverlay("?fps=&from=%23fff&opacity=")).toEqual(defaultOverlay);
  expect(parseOverlay("?fps=30&opacity=300")).toMatchObject({ fps: 5, opacity: 100 });
  expect(parseOverlay("?fps=15&opacity=-4")).toMatchObject({ fps: 15, opacity: 0 });
});

test("repeated or unrecognized fields do not expand a selection or switch on video", () => {
  expect(parseOverlay("?fields=bed,__proto__,bed,other,name,toString&video=nope&logo=2")).toMatchObject({
    fields: ["bed", "name"],
    video: false,
    logo: false,
  });
  expect(parseOverlay("?fields=unknown").fields).toEqual([]);
});
