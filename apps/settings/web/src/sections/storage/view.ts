import { html, nothing } from "lit";
import { learnMore } from "../../../../../../shared/web/src/help/controls";
import type { InstalledSettingsOwner } from "../../../../../../shared/web/src/settings";
import { settingsHelp } from "../../../manifest.json";
import type { Change } from "./api";
import { blocked, quota, warning } from "./capacity";
import { back, card, check, editor, field, type Problem, remove, type Screen, type View, value } from "./controls";
import { add, bucket, destination, destinations, mount } from "./destinations";
import { defaultEditor } from "./placement";
import { editPolicy, policies, policyDetail, reviewPolicy } from "./policies";

function overview(view: View) {
  return html`
    ${card(
      "Destinations",
      html`
      <p>Manage where files are kept. This does not grant access to them.</p>
      ${learnMore(settingsHelp.storage)}
      ${destinations(view)}`,
    )}
    ${policies(view)}`;
}

function moves(view: View, installed: readonly InstalledSettingsOwner[]) {
  const issues = view.data.locations.filter(blocked);
  const { transfers, project_moves } = view.data;
  return html`
    ${card(
      "Move status",
      html`
      ${
        project_moves
          ? html`<p>Whole projects · Current approvals</p>
          <p data-moves="projects">Waiting: ${project_moves.waiting} · Copy admitted: ${project_moves.admitted} ·
            Blocked: ${project_moves.blocked} · Incomplete: ${project_moves.incomplete} · Switched: ${project_moves.switched}</p>`
          : nothing
      }
      ${
        transfers
          ? html`<p data-moves="objects">Individual objects · Awaiting switch: ${transfers.pending} · Switched: ${transfers.switched}</p>
            <p data-moves="readers">Active storage readers: ${transfers.readers}</p>`
          : nothing
      }
      <p>Check progress and incomplete moves in the owning app. A copy is not a completed move.</p>
      ${issues.map((item) => html`<p>${item.name} · ${blocked(item)}. New transfers may be blocked.</p>`)}
      ${installed.some(({ id }) => id === "printers") ? html`<p>Check affected recordings in Printers.</p>` : nothing}
      ${installed.some(({ id }) => id === "filament") ? html`<p>Check dryer and climate records in Filament.</p>` : nothing}
      ${view.data.projects ? html`<p>Project writers review and approve whole projects in Library.</p>` : nothing}
      <div class="settings-page-storage-actions">${check(view)}${back(view, "Destinations")}</div>`,
    )}
    ${card(
      "Recovery",
      html`
      <p>Active readers keep their admitted version. Until the switch commits, the original stays authoritative.
        If verification fails, check identity and capacity. Do not delete either copy.</p>
      <p>After the switch, restore access to the new destination. Never fall back to a stale source.
        Only the owning app can reconcile an interrupted move.</p>`,
      false,
    )}`;
}

export function screen(view: View, page: Screen, installed: readonly InstalledSettingsOwner[]) {
  switch (page.kind) {
    case "overview":
      return overview(view);
    case "moves":
      return moves(view, installed);
    case "destination": {
      const item = view.data.locations.find(({ id }) => id === page.id);
      return item ? destination(view, item) : overview(view);
    }
    case "add":
      return add(view);
    case "mount":
      return mount(view);
    case "s3":
      return bucket(view);
    case "rotate":
      return bucket(view, page.item);
    case "rename":
      return card(
        "Rename destination",
        editor(view, field("Name", "name", page.item.name), "Save name", (form) => ({
          action: "rename",
          id: page.item.id,
          revision: page.item.revision,
          name: value(form, "name"),
        })),
      );
    case "remove":
      return remove(view, page.item.name, {
        action: "remove",
        id: page.item.id,
        revision: page.revision,
      });
    case "quota":
      return quota(view, page.item, page.capacity);
    case "warning":
      return warning(view, page);
    case "default":
      return defaultEditor(view, page);
    case "policy":
      return policyDetail(view, page.policy);
    case "remove-policy":
      return remove(view, page.policy.name, {
        action: "remove_policy",
        id: page.policy.id,
        revision: page.policy.revision,
      });
    case "edit":
      return editPolicy(view, page);
    case "review":
      return reviewPolicy(view, page);
    default: {
      const unreachable: never = page;
      return unreachable;
    }
  }
}

export function member(withProjects: boolean) {
  return card(
    "Storage",
    html`
    <p role="status" data-state="member">Only a workshop Admin can manage destinations, probes, quotas and policies.</p>
    ${withProjects ? html`<p>If you can edit a project, open it in Library to review its storage. Your access is unchanged.</p>` : nothing}`,
    false,
  );
}

export function failedRead(saved: boolean, retry: () => void) {
  return html`
    <p role="alert" tabindex="-1" data-code="read_failed">Storage settings could not be loaded.
      ${saved ? "The change was saved." : ""} Saved readings may be out of date.</p>
    <button type="button" data-action="secondary" @click=${retry}>Retry</button>`;
}

export function failedSave(action: Change["action"], status: number): Problem {
  const removing = action === "remove" || action === "remove_policy";
  if (status === 409) {
    return {
      code: "conflict",
      message: removing
        ? "Cannot remove this item. It may still be in use or have changed. Review defaults, policies and transfers."
        : "Review the newer settings. Your edit was not applied. Reload current values before editing again.",
    };
  }
  if (status !== 422) {
    return { code: "unconfirmed", message: "Could not confirm the change. Reload saved settings before trying again." };
  }
  const refused: Partial<Record<Change["action"], string>> = {
    add_filesystem: "Mount unavailable. Restore the approved share, check the name and try again.",
    add_s3: "Bucket check failed. Verify the destination and enter both keys again.",
    rotate: "Credentials not replaced. The original connection stays active. Enter new credentials to try again.",
    save_policy: "Cannot save the policy. Check the name, trigger and destination availability.",
    remove: "Cannot remove a destination in use. Check defaults, policies, content and transfers.",
    remove_policy: "Cannot remove a policy in use. Check assignments in the owning app.",
  };
  return {
    code: "invalid",
    message: refused[action] ?? "Storage rejected this change. Check your settings and try again.",
  };
}
