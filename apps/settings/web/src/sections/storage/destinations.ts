import { html, nothing } from "lit";
import type { Destination } from "./api";
import { blocked, editWarning, readings, summary, verified } from "./capacity";
import { action, back, card, check, editor, field, row, type View, value } from "./controls";

const kinds = { local: "Local disk", mount: "Approved mount", s3: "S3-compatible bucket" };

export function destinations(view: View) {
  const { locations } = view.data;
  return html`
    ${
      locations.length
        ? locations.map((item) =>
            row(view, `location:${item.id}`, item.name, `${kinds[item.kind]} · ${summary(item)}`, {
              kind: "destination",
              id: item.id,
            }),
          )
        : html`<p>No destinations are configured.</p>`
    }
    <div class="settings-page-storage-actions">
      ${action(view, "Add destination", { kind: "add" }, true)}
      ${check(view, "Check all")}
    </div>`;
}

function recovery(item: Destination) {
  if (item.health === "wrong_root") {
    return html`<p>Identity mismatch. Restore the original location. Renaming it or replacing credentials cannot
      change its identity. Reads and writes stay blocked.</p>`;
  }
  if (item.kind === "s3") return html`<p>Check the original bucket, network and saved credentials.</p>`;
  if (item.kind === "mount")
    return html`<p>Restore the approved share. The local folder underneath will not be used.</p>`;
  return html`<p>Restore the original disk and verify its identity before using it again.</p>`;
}

function actions(view: View, item: Destination) {
  const data = verified(item);
  return html`<div class="settings-page-storage-actions">
    ${check(view)}
    ${data ? action(view, "Edit warning", editWarning(item, data)) : nothing}
    ${data ? action(view, "Edit quota", { kind: "quota", item, capacity: data }) : nothing}
    ${item.kind === "s3" && view.data.can_add_s3 ? action(view, "Replace credentials", { kind: "rotate", item }) : nothing}
    ${action(view, "Rename", { kind: "rename", item })}
    ${item.removable ? action(view, "Remove destination", { kind: "remove", item, revision: view.data.projects?.revision ?? item.revision }) : nothing}
    ${back(view, "Destinations")}
  </div>`;
}

export function destination(view: View, item: Destination) {
  const data = verified(item);
  const full = data && blocked(item);
  return html`
    ${card(
      item.name,
      html`
      <p>${kinds[item.kind]}</p>
      <p role="status" data-health=${item.health} data-low=${data?.low ?? nothing}>${summary(item)}</p>
      ${data ? readings(data) : recovery(item)}
      ${item.kind === "s3" ? html`<p>Credentials saved. Replacement requires a successful check.</p>` : nothing}
      ${actions(view, item)}
      ${item.removable ? nothing : html`<p>This destination cannot be removed here. Check installation settings and dependencies.</p>`}
    `,
    )}
    ${card(
      data ? "What this means" : "Recovery",
      html`
      ${
        data
          ? html`<p>Remaining budget accounts for pending writes and available disk space.
        Warnings appear here even without notifications.</p>`
          : html`<p>Writes and moves must wait. After a committed switch,
        restore this destination. There is no fallback to a stale source copy.</p>`
      }
      ${full ? html`<p>New charges that do not fit are blocked. Nothing is deleted. Check interrupted work in the owning app.</p>` : nothing}
    `,
      false,
    )}`;
}

export function add(view: View) {
  const { roots, can_add_s3 } = view.data;
  return html`
    ${card(
      "Add a destination",
      html`
      <p>Choose the storage this workshop can use.</p>
      ${
        roots.length
          ? row(view, "mount", "Approved mount", "Choose a folder by name", { kind: "mount" })
          : html`<p>No approved folders are available.</p>`
      }
      ${
        can_add_s3
          ? row(view, "s3", "S3-compatible bucket", "Use a dedicated bucket", { kind: "s3" })
          : html`<p>Bucket setup is not enabled by this installation.</p>`
      }
      <div>${back(view)}</div>`,
    )}
    ${card(
      "Managed by this installation",
      html`<p>Local storage is supplied by the operator.
      Ask them to configure additional locations or enable bucket access.</p>`,
      false,
    )}`;
}

export function mount(view: View) {
  const fields = html`
    ${field("Name", "name")}
    <label class="text-field">Folder
      <select name="root" required>
        <option value="">Choose an approved folder</option>
        ${view.data.roots.map((root) => html`<option value=${root}>${root}</option>`)}
      </select>
    </label>
    <p>Storage must verify the original mount before saving. A missing share never falls back to the folder underneath.</p>`;
  return card(
    "Add a mount",
    editor(view, fields, "Check and save", (form) => {
      const root = value(form, "root");
      if (!view.data.roots.includes(root))
        return { code: "root", field: "root", message: "Choose an approved folder." };
      return { action: "add_filesystem", root, name: value(form, "name") };
    }),
  );
}

function validEndpoint(endpoint: string) {
  const url = URL.parse(endpoint);
  return (
    url && !url.username && !url.password && !url.search && !url.hash && ["https:", "http:"].includes(url.protocol)
  );
}

function bucketFields(item?: Destination) {
  return html`
    ${
      item
        ? html`<p>${item.name} · The saved connection stays in use until verification succeeds.</p>`
        : html`
      ${field("Name", "name")}
      ${field("Endpoint", "endpoint", "", "url", true)}
      <p>Leave blank for Amazon S3. Use only an approved endpoint.</p>
      ${field("Region", "region")}
      ${field("Bucket", "bucket")}`
    }
    ${field(item ? "New access key ID" : "Access key ID", "access_key_id", "", "password")}
    ${field(item ? "New secret key" : "Secret key", "secret_access_key", "", "password")}
    <p>Storage tests access before saving. Saved keys are never shown.</p>`;
}

export function bucket(view: View, item?: Destination) {
  return card(
    item ? "Replace credentials" : "Add a bucket",
    editor(view, bucketFields(item), "Test and save", (form) => {
      const keys = {
        access_key_id: String(form.get("access_key_id")),
        secret_access_key: String(form.get("secret_access_key")),
      };
      if (item) return { action: "rotate", id: item.id, revision: item.revision, ...keys };
      const endpoint = value(form, "endpoint") || null;
      if (endpoint && !validEndpoint(endpoint)) {
        return {
          code: "endpoint",
          field: "endpoint",
          message: "Enter an endpoint URL without credentials, query or fragment.",
        };
      }
      return {
        action: "add_s3",
        name: value(form, "name"),
        endpoint,
        region: value(form, "region"),
        bucket: value(form, "bucket"),
        ...keys,
      };
    }),
  );
}
