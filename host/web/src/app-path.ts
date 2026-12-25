export { appHref, appPath, isIngress, loginPath } from "../../../shared/web/src/app-path";

/** Routes shared by the workshop and standalone hosts, after removing any ingress prefix. */
export function commonRoute(path: string) {
  if (path === "/settings") return { owner: "settings", tag: "settings-page", current: "Settings" } as const;
  if (path === "/help" || path.startsWith("/help/")) {
    return { owner: "help", tag: "help-page", current: "Help" } as const;
  }
  return null;
}
