import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { LibraryReadError } from "../../screen/library";

let nextId = 0;
export const detailId = (kind: string) => `projects-detail-${kind}-${++nextId}`;
export const savedDate = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

export function banner(code: string, content: string) {
  return html`<p role="alert" class="banner project-banner" data-error=${code}>${content}</p>`;
}

export function signedOut(value: ReadValue<unknown> | undefined) {
  return (
    value?.status === "signed-out" ||
    (value?.status === "failed" && value.error instanceof LibraryReadError && value.error.status === 401)
  );
}

export function denied(value: ReadValue<unknown> | undefined) {
  return (
    signedOut(value) ||
    (value?.status === "failed" && value.error instanceof LibraryReadError && [403, 404].includes(value.error.status))
  );
}

export function readData<T>(value: ReadValue<T> | undefined): T | undefined {
  if (denied(value)) return undefined;
  if (value?.status === "ready" || value?.status === "failed") return value.data;
  return undefined;
}

export function readFeedback(
  value: ReadValue<unknown> | undefined,
  retry: () => void,
  loading: string,
  failed: string,
  stale = failed,
) {
  if (!value || value.status === "loading") return html`<p role="status">${loading}</p>`;
  if (value.status === "ready") return nothing;
  const previous = readData(value) !== undefined;
  return html`<div class="project-panel">
    ${banner(previous ? "refresh_failed" : "load_failed", previous ? stale : failed)}
    <button type="button" class="btn btn-secondary" @click=${retry}>Try again</button>
  </div>`;
}

export function focusId(root: HTMLElement, id: string) {
  const target = root.ownerDocument.getElementById(id);
  if (!target || !root.contains(target)) return false;
  target.focus();
  return true;
}

export function fieldValue(event: Event) {
  const field = event.currentTarget;
  return field instanceof HTMLInputElement || field instanceof HTMLSelectElement || field instanceof HTMLTextAreaElement
    ? field.value
    : "";
}

export function isChecked(event: Event) {
  return event.currentTarget instanceof HTMLInputElement && event.currentTarget.checked;
}
