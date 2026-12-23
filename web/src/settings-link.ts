import { appHref } from "./app-path";

/** Existing Settings addresses may be linked without importing the app. */
export function settingsPath(category: "workshop" | "printers" | "filament" | "projects" | "accounts" | "providers") {
  if (category === "accounts") return appHref("/settings?category=general#connected-accounts");
  if (category === "providers") return appHref("/settings#ai-providers");
  return appHref(category === "workshop" ? "/settings" : `/settings?category=${category}`);
}
