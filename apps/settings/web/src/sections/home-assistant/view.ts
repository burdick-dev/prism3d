import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { RequestFailure } from "./requests";

let nextId = 0;
export const uniqueId = () => `settings-home-assistant-${++nextId}`;

export const banner = (message: string, code?: string) =>
  html`<p class="banner settings-page-ha-banner" role="alert" data-error=${code ?? nothing}>${message}</p>`;

export const inputValue = (event: Event) =>
  event.currentTarget instanceof HTMLInputElement || event.currentTarget instanceof HTMLSelectElement
    ? event.currentTarget.value
    : "";

export function dataOf<T>(value: ReadValue<T> | undefined) {
  if (value?.status === "ready") return value.data;
  if (value?.status === "failed" && !denied(value.error)) return value.data;
  return undefined;
}

export const failureOf = (value: ReadValue<unknown> | undefined) => (value?.status === "failed" ? value.error : null);
export const denied = (error: Error | null) => error instanceof RequestFailure && error.ingressDenied;

export function sessionKey({ session: { epoch, access }, ingressPath }: SectionContext) {
  return JSON.stringify([epoch, access, ingressPath]);
}

export function sameSession(current: SectionContext | undefined, previous: SectionContext) {
  return !!current && sessionKey(current) === sessionKey(previous);
}

export function signInAgain(document: Document, settings: SectionContext, error: Error | null) {
  // In ingress the runtime reports the denial to the host, which owns re-verification.
  if (!settings.ingressPath && error instanceof RequestFailure && error.status === 401) {
    const { pathname, search, hash } = settings.returnUrl;
    const next = pathname === "/settings" ? `/settings${search}${hash}` : "/settings";
    document.defaultView?.location.assign(`/login?next=${encodeURIComponent(next)}`);
  }
}
