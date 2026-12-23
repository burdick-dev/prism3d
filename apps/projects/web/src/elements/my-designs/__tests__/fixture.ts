import type { Session } from "@prism3d/shared/runtime";
import { fireEvent, screen, within } from "@testing-library/dom";
import type { Design, DesignDetails } from "../../../designs/model";
import { cleanupProjectsFixture, member, projectsFixture, type Sent } from "../../../screen/__tests__/fixture";
import type { ImportContext, ReturnPoint } from "../../../screen/navigation";
import { element } from "../my-designs";

export { member };

export const path = "/api/projects/designs";
export const read = `GET ${path}`;
export const put = `PUT ${path}`;
export const post = `POST ${path}`;
export const library = "GET /api/projects/library";

export const details: DesignDetails = {
  title: "Hinge",
  stage: "idea",
  priority: "normal",
  notes: "Try a wider pin",
  material: null,
  printer_type: null,
  source_url: null,
};
export const hinge: Design = { id: "one", status: "active", target: null, details };
export const clip: Design = { ...hinge, id: "two", details: { ...details, title: "Clip", priority: "high" } };
export const queue = <T>(items: readonly T[], revision = "v1", scope = "ada") => ({
  body: { scope, revision, items },
});

interface Setup {
  readonly items?: readonly Design[];
  readonly address?: string;
  readonly routes?: Parameters<typeof projectsFixture>[0];
  readonly point?: ReturnPoint;
  readonly context?: ImportContext;
  readonly history?: object;
  readonly session?: Session | null;
  readonly installed?: boolean;
  readonly ingressPath?: string;
}

let scopeListener: AbortController | undefined;

export function cleanup() {
  scopeListener?.abort();
  cleanupProjectsFixture();
}

export function transport({
  items = [],
  routes,
  session = member,
  installed = true,
  ingressPath = "",
  address = "/workspace",
}: Setup = {}) {
  const api = projectsFixture(
    {
      [read]: queue(items),
      [put]: { body: { revision: "v2" } },
      [library]: { body: { storage_configured: true, projects: [] } },
      ...routes,
    },
    { path: address, session, installed, ingressPath },
  );
  return { ...api, sent: (method: string, address = path) => api.sent(method, ingressPath + address) };
}

export function setup(options: Setup = {}) {
  const { point, context, history = null } = options;
  const api = transport(options);
  window.history.replaceState(history, "");
  const host = api.mount("projects-my-designs", element, { point, context });
  const scopes: unknown[] = [];
  scopeListener = new AbortController();
  document.body.addEventListener(
    "projects-scope",
    (event) => {
      if (event instanceof CustomEvent && event.target === host) scopes.push(event.detail);
    },
    { signal: scopeListener.signal },
  );
  return { ...api, host, scopes };
}

export async function click(name: string, queries: Pick<typeof screen, "findByRole"> = screen) {
  const target = await queries.findByRole<HTMLButtonElement>("button", { name });
  target.focus();
  target.click();
}

export async function clickCard(title: string, button = "Resume") {
  return click(button, within(await screen.findByRole("article", { name: title })));
}

export function input(label: string, value: string) {
  fireEvent.input(screen.getByLabelText(label), { target: { value } });
}

export function select(label: string, value: string) {
  fireEvent.change(screen.getByRole("combobox", { name: label }), { target: { value } });
}

export async function alertCode() {
  return (await screen.findByRole("alert")).getAttribute("data-error");
}

export function requestAt(sent: readonly Sent[], position = 0) {
  const request = sent[position];
  if (!request) throw new Error(`No request at ${position}`);
  return request;
}
