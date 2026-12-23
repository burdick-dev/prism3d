import { expect, test } from "bun:test";
import { projectSize, projectSource } from "../project-presentation";
import { discoveryPreview, storedWebUrl, webUrl } from "../web-url";

test("saved URLs retain the original web link without applying aliases to unrelated sites", () => {
  const mmf = "https://www.myminifactory.com/object/42";
  const snapmaker = "https://space.snapmaker.com/en/models/42";
  expect(projectSource(mmf)).toEqual({ name: "MyMiniFactory", href: mmf });
  expect(projectSource(snapmaker)).toEqual({ name: "Snapmaker Space", href: snapmaker });
  expect(projectSource("https://shop.snapmaker.com/products/42").name).toBe("shop.snapmaker.com");
});

test.each([
  [undefined, undefined],
  [999, "999 B"],
  [1_000, "1 kB"],
  [12_400, "12.4 kB"],
  [12_400_000, "12.4 MB"],
  [1_032_000_000, "1 GB"],
] as const)("formats %i bytes as %s", (bytes, label) => {
  expect(projectSize(bytes)).toBe(label);
});

test("unsafe listings and arbitrary image hosts never become clickable fetch targets", () => {
  expect(storedWebUrl("https://user@example.org")).toBeNull();
  expect(storedWebUrl("javascript:void(0)")).toBeNull();
  expect(webUrl(" https://example.org")).toBeNull();
  expect(webUrl("https://example.org/listing")?.hostname).toBe("example.org");
  expect(discoveryPreview("https://imgs.search.brave.com.example.org/image")).toBeUndefined();
  expect(discoveryPreview("https://imgs.search.brave.com/image")).toBe("https://imgs.search.brave.com/image");
});
