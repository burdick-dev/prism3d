import { expect, test } from "bun:test";
import { rejectReactPackages } from "../check-no-react";

test("the lock check rejects React packages even under an alias", () => {
  expect(() => rejectReactPackages('{packages: {shim: ["react-dom@19.2.0"],},}', "workshop.lock")).toThrow(
    "workshop.lock: React dependencies are not allowed: react-dom@19.2.0",
  );
});

test("the lock check admits the shared query core", () => {
  expect(() =>
    rejectReactPackages('{packages: {"@tanstack/query-core": ["@tanstack/query-core@5.108.7"],},}', "root.lock"),
  ).not.toThrow();
});
