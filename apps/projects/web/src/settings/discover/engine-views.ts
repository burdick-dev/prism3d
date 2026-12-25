import { html, nothing } from "lit";
import { learnMore } from "../../../../../../shared/web/src/help/controls";
import { settingsHelp } from "../../../manifest.json";
import { banner } from "../ui";
import type { Engines, testEngines } from "./api";
import { missingEngines } from "./default-options";
import { requestLimit } from "./editor";

export function discoverGuide(label: string) {
  return learnMore(settingsHelp["search-setup"], label);
}

export type CheckResult = Awaited<ReturnType<typeof testEngines.write>> | "failed";

export function overviewSelection(data: Engines | null | undefined, blocked: boolean) {
  const selected = data?.selected ?? [];
  const missing = data ? missingEngines(data) : [];
  return { selected, missing, testable: !blocked && selected.length > 0 && missing.length === 0 };
}

export function notInstalled() {
  return html`<fieldset class="projects-settings-connection" aria-label="SearXNG">
    <div><strong class="projects-settings-connection-name">SearXNG</strong>
      <p class="projects-settings-connection-detail">Not installed on this server</p></div>
    ${discoverGuide("Setup guide")}
  </fieldset>`;
}

export function engineLabel(selected: string[] | undefined, fetching: boolean) {
  if (!selected) return fetching ? "Loading engines…" : "Engine selection unavailable";
  return selected.length ? `Engines: ${selected.join(", ")}` : "No search engines chosen yet";
}

export function checkStatus(busy: boolean, testable: boolean, result?: CheckResult) {
  if (busy) return { code: "checking", message: "Checking…" };
  if (!testable) return { code: "not-ready", message: "Not ready" };
  if (result === "failed") return { code: "unreachable", message: "Installed · Not responding" };
  if (!result || result === "rate-limited") return { code: "unchecked", message: "Not checked yet" };
  return result.partial ? { code: "partial", message: "Partly available" } : { code: "ready", message: "Ready" };
}

export function testNotice(result?: CheckResult) {
  if (result === "rate-limited") return banner("rate_limited", requestLimit);
  if (!result || result === "failed" || !result.partial) return nothing;
  const failed = result.failed_engines;
  return html`<p role="status">${failed.length ? `Did not answer: ${failed.join(", ")}.` : "Some engines did not answer."}
    Your saved selection hasn’t changed.</p>`;
}

export function engineOptions(
  data: Engines,
  chosen: string[],
  disabled: boolean,
  toggle: (name: string, checked: boolean) => void,
) {
  return html`<fieldset class="projects-settings-engine-options" ?disabled=${disabled}>
    <legend>Available engines</legend>
    ${!data.available?.length ? html`<p>No engines are available to select.</p>` : nothing}
    ${missingEngines(data).map(
      (engine) => html`<div>
      <label class="projects-settings-engine-option removed"><input type="checkbox" checked disabled />${engine}</label>
      <p class="projects-settings-engine-removed">Removed when you save</p>
    </div>`,
    )}
    ${data.available?.map(
      (engine) => html`<label class="projects-settings-engine-option">
      <input type="checkbox" .checked=${chosen.includes(engine)}
        @change=${(event: Event) => toggle(engine, (event.currentTarget as HTMLInputElement).checked)} />${engine}
    </label>`,
    )}
  </fieldset>`;
}
