import { expect, test } from "bun:test";
import { matchedRoute } from "../routes";

const routes = [
  { path: "/", element: "app-home" },
  { path: "/old-home", legacy: true },
  { path: "/library/import", element: "app-import" },
  { path: "/library/{id}", element: "app-project" },
] as const;

test("selects the built route in manifest order and accepts an optional trailing slash", () => {
  expect(matchedRoute(routes, "/")?.element).toBe("app-home");
  expect(matchedRoute(routes, "/library/import/")?.element).toBe("app-import");
  expect(matchedRoute(routes, "/library/clip")?.element).toBe("app-project");
});

test("refuses legacy routes, missing parameters and additional path segments", () => {
  for (const path of ["/old-home", "/library/", "/library/clip/revision", "/unpublished/clip"]) {
    expect(matchedRoute(routes, path)).toBeUndefined();
  }
});
