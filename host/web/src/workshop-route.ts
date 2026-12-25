import type { Access } from "../../../shared/web/src/runtime";
import { commonRoute } from "./app-path";

interface WorkshopRoute {
  readonly owner: string;
  readonly tag: string;
  readonly current: "Printers" | "Production" | "Settings" | "Help";
  readonly printerId?: string;
}

export function workshopRoute(path: string, access: Access): WorkshopRoute {
  const common = commonRoute(path);
  if (common) return common;
  if (path === "/production") return { owner: "production", tag: "production-page", current: "Production" };
  if (access.role === "admin") {
    if (path === "/timelapses") return { owner: "printers", tag: "printers-timelapses", current: "Printers" };
    const printerId = /^\/plate-check\/([\w-]+)$/.exec(path)?.[1];
    if (printerId) return { owner: "printers", tag: "printers-plate-check", current: "Printers", printerId };
  }
  return { owner: "printers", tag: "printers-workshop", current: "Printers" };
}

export function configurePrinterRoute(route: WorkshopRoute, search: URLSearchParams, node: HTMLElement) {
  if (route.tag === "printers-workshop" && search.has("prusa")) node.setAttribute("prusa-return", "");
  if (route.tag === "printers-timelapses" && search.get("view") === "settings") node.setAttribute("view", "settings");
  if (route.printerId) node.setAttribute("printer-id", route.printerId);
}
