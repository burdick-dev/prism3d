import { html, nothing } from "lit";
import type { Capacity, Change, Destination, Warning } from "./api";
import { card, editor, field, type Problem, radio, type Screen, type View, value } from "./controls";
import { gib, gibInput, parseGib } from "./units";

const health = {
  available: "Available",
  unknown: "Not verified",
  unavailable: "Unavailable",
  wrong_root: "Different destination",
};

export function verified(item: Destination) {
  return item.health === "available" ? item.capacity : null;
}

export function blocked(item: Destination) {
  const capacity = verified(item);
  if (!capacity) return item.health === "available" ? "Budget unknown" : health[item.health];
  return BigInt(capacity.available_bytes) === 0n ? "Full" : undefined;
}

export function summary(item: Destination) {
  const data = verified(item);
  if (!data) return `${blocked(item)} · Remaining budget unavailable`;
  const limit = data.quota_bytes === null ? "" : ` of ${gib(data.quota_bytes)}`;
  const low = data.low ? " · Low space" : "";
  const disk = data.free_bytes === null ? " · Disk space unknown" : "";
  return `${blocked(item) ?? health.available} · ${gib(data.available_bytes)} left${limit}${low}${disk}`;
}

function threshold({ warning, low }: Capacity) {
  if (warning.kind === "off") return "Off";
  const at = warning.kind === "bytes" ? `${gibInput(warning.value)} GiB` : `${warning.value}%`;
  return `At or below ${at} remaining${low === null ? " · Cannot evaluate" : ""}`;
}

function charged(data: Capacity) {
  return `${gib(data.charged_bytes)} charged, including ${gib(data.pending_bytes)} pending`;
}

function limit(data: Capacity) {
  return data.quota_bytes === null ? "No finite effective limit" : `Effective limit: ${gib(data.quota_bytes)}`;
}

export function readings(data: Capacity) {
  return html`
    <p>${limit(data)}</p>
    <p>${charged(data)}</p>
    <p>Physical free space: ${data.free_bytes === null ? "Unknown" : gib(data.free_bytes)}</p>
    <p>Hard quota: ${data.admin_quota_bytes === null ? "Not set" : gib(data.admin_quota_bytes)}</p>
    <p>Deployment limit: ${data.deployment_limit_bytes === null ? "Not set" : gib(data.deployment_limit_bytes)}</p>
    <p>Warning: ${threshold(data)}</p>`;
}

const invalidGib = "Enter a GiB amount that converts to a whole number of bytes.";

function losesPercentBasis(data: Capacity, bytes: string | null) {
  return bytes === null && !Number(data.deployment_limit_bytes) && data.warning.kind === "percent";
}

function quotaChange(item: Destination, data: Capacity, input: string): Change | Problem {
  const { id, revision } = item;
  const bytes = input === "" ? null : parseGib(input);
  if (bytes === undefined || bytes === "0") {
    return { code: "quota", field: "quota", message: `The limit must be positive. ${invalidGib}` };
  }
  const ceiling = data.deployment_limit_bytes;
  if (bytes !== null && ceiling !== null && BigInt(bytes) > BigInt(ceiling)) {
    return { code: "ceiling", field: "quota", message: "The quota cannot exceed the deployment limit." };
  }
  if (losesPercentBasis(data, bytes)) {
    return {
      code: "limit",
      field: "quota",
      message: "Change the warning to GiB or Off before clearing the last limit.",
    };
  }
  return { action: "quota", id, revision, bytes };
}

export function quota(view: View, item: Destination, data: Capacity) {
  const fields = html`
    ${field("Limit in GiB", "quota", gibInput(data.admin_quota_bytes), "text", true)}
    <p>Leave blank to clear the Admin quota. The deployment limit still applies.</p>
    ${data.deployment_limit_bytes === null ? nothing : html`<p>Deployment limit: ${gibInput(data.deployment_limit_bytes)} GiB</p>`}
    <p>Lowering the quota blocks new charges that no longer fit. It does not free space or change the warning.</p>`;
  return card(
    "Hard quota",
    html`
    <p>${item.name} · ${charged(data)}</p>
    ${editor(view, fields, "Save quota", (form) => quotaChange(item, data, value(form, "quota")))}`,
  );
}

type WarningScreen = Extract<Screen, { kind: "warning" }>;

function initial(warning: Warning) {
  if (warning.kind === "off") return "";
  return warning.kind === "bytes" ? gibInput(warning.value) : String(warning.value);
}

export function editWarning(item: Destination, capacity: Capacity): WarningScreen {
  return { kind: "warning", item, capacity, unit: capacity.warning.kind, value: initial(capacity.warning) };
}

function warningValue({ unit, value, capacity }: WarningScreen): Warning | Problem {
  if (unit === "off") return { kind: "off" };
  if (unit === "bytes") {
    const bytes = parseGib(value);
    return bytes === undefined ? { code: "bytes", field: "amount", message: invalidGib } : { kind: unit, value: bytes };
  }
  if (!Number(capacity.quota_bytes) || !/^\d{1,3}$/.test(value) || Number(value) < 1 || Number(value) > 100) {
    return { code: "percent", field: "amount", message: "Enter a whole percentage from 1 to 100." };
  }
  return { kind: unit, value: Number(value) };
}

function preview(page: WarningScreen) {
  const warning = warningValue(page);
  if ("code" in warning) return nothing;
  if (warning.kind === "off") return html`<p>Full and unavailable states still appear.</p>`;
  if (warning.kind === "bytes") return html`<p>Warn when ${page.value} GiB or less remains.</p>`;
  const threshold = (BigInt(page.capacity.quota_bytes ?? 0) * BigInt(warning.value)) / 100n;
  return html`<p>${warning.value}% of the effective limit: ${gib(String(threshold))} or less remaining.
    This follows the limit, not the size of the physical disk.</p>`;
}

export function warning(view: View, page: WarningScreen) {
  const { item, capacity, unit } = page;
  const percent = !!Number(capacity.quota_bytes);
  function choose(kind: Warning["kind"]) {
    page.unit = kind;
    page.value = capacity.warning.kind === kind ? initial(capacity.warning) : "";
    view.update();
  }
  const fields = html`
    <div class="settings-page-storage-actions" role="radiogroup" aria-label="Warning">
      ${radio("warning", "Off", unit === "off", () => choose("off"))}
      ${radio("warning", "GiB", unit === "bytes", () => choose("bytes"))}
      ${radio("warning", "Percent", unit === "percent", () => choose("percent"), !percent)}
    </div>
    ${percent ? nothing : html`<p>Percent needs a positive effective limit. Choose GiB or Off.</p>`}
    ${
      unit === "off"
        ? nothing
        : html`
      <label class="text-field">Warn at or below (${unit === "bytes" ? "GiB" : "%"})
        <input name="amount" required inputmode=${unit === "bytes" ? "decimal" : "numeric"}
          .value=${page.value} @input=${(event: Event) => {
            if (event.currentTarget instanceof HTMLInputElement) page.value = event.currentTarget.value;
          }} />
      </label>`
    }
    ${preview(page)}`;
  return html`
    ${card(
      "Low-space warning",
      html`
      <p>${item.name} · ${limit(capacity)}</p>
      ${editor(
        view,
        fields,
        "Save warning",
        () => {
          const warning = warningValue(page);
          if ("code" in warning) return warning;
          return { action: "warning", id: item.id, revision: item.revision, warning };
        },
        !percent && unit === "percent",
      )}`,
    )}
    ${card(
      "What changes",
      html`<p>Only the warning changes. It uses remaining admission budget, including pending writes.
      It never blocks writes, starts a move or requires notifications.</p>`,
      false,
    )}`;
}
