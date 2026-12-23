import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing, type ReactiveController } from "lit";
import { options, picker, syncPickers } from "./controls";
import { type FileKind, isChoice, kinds, type Policy, type Snapshot } from "./policy";
import { type Library, library, policies, policyPath, readableData, savePolicy } from "./resources";
import { awaitingReload, controlsLocked, currentRule, type EditState, feedback, ruleEditor, writeResult } from "./rule";
import { policyTarget, type StorageLocation, scopeControls } from "./scope";

export class PolicyEditor implements ReactiveController {
  private readonly projects: ResourceController<Library>;
  private readonly policies: ResourceController<Snapshot>;
  private runtime: BrowserRuntime | undefined;
  private watchingProjects = false;
  private policyBinding: string | undefined;
  private scope: string | undefined;
  private projectId = "";
  private kind: FileKind = "source";
  private edit: EditState = { status: "clean" };

  constructor(
    private readonly host: LitElement,
    private readonly panelId: string,
  ) {
    this.projects = new ResourceController(host);
    this.policies = new ResourceController(host);
    host.addController(this);
  }

  use(runtime: BrowserRuntime | undefined) {
    if (runtime === this.runtime) return;
    this.projects.use(undefined, undefined);
    this.policies.use(undefined, undefined);
    this.watchingProjects = false;
    this.policyBinding = undefined;
    this.runtime = runtime;
    this.host.requestUpdate();
  }

  reset() {
    this.scope = undefined;
    this.projectId = "";
    this.kind = "source";
    this.setEdit({ status: "clean" });
  }

  hostUpdate() {
    const runtime = this.runtime;
    if (!runtime) return;
    const watchProjects = this.selectedScope === "project";
    if (watchProjects !== this.watchingProjects) {
      this.projects.use(runtime, watchProjects ? library : undefined);
      this.watchingProjects = watchProjects;
    }
    const target = this.target;
    const path = target && policyPath(target);
    if (path !== this.policyBinding) {
      this.policies.use(runtime, target && policies(target));
      this.policyBinding = path;
    }
  }

  hostUpdated() {
    syncPickers(this.host.querySelector(`#${this.panelId}`));
  }

  private get admin() {
    return this.runtime?.session?.access.role === "admin";
  }

  private get selectedScope() {
    return this.admin ? (this.scope ?? "") : "project";
  }

  private get target() {
    return policyTarget(this.selectedScope, this.projectId, this.projects.value);
  }

  private setEdit(state: EditState) {
    this.edit = state;
    this.host.requestUpdate();
  }

  private selectScope = (scope: string) => {
    if (controlsLocked(this.edit)) return;
    this.scope = scope;
    this.projectId = "";
    this.setEdit({ status: "clean" });
  };

  private selectProject = (id: string) => {
    if (controlsLocked(this.edit)) return;
    this.projectId = id;
    this.setEdit({ status: "clean" });
  };

  private selectKind = (kind: string) => {
    if (controlsLocked(this.edit) || !isChoice(kinds, kind)) return;
    this.kind = kind;
    this.setEdit({ status: "clean" });
  };

  private reload = () => {
    const state = this.edit;
    if (state.status === "stale") this.setEdit({ status: "reloading", revision: state.draft.snapshot.revision });
    else if (state.status !== "reloading") this.setEdit({ status: "clean" });
    this.policies.retry();
  };

  private get rule() {
    const value = this.policies.value;
    const snapshot = readableData(value);
    const target = this.target;
    if (!target || !snapshot || this.edit.status === "denied" || awaitingReload(this.edit, value)) return undefined;
    if (policyPath(target) !== this.policyBinding) return undefined;
    return currentRule(snapshot, this.edit, this.kind, target.scope);
  }

  private get disabled() {
    const projectsUnavailable = this.selectedScope === "project" && this.projects.value?.status !== "ready";
    return controlsLocked(this.edit) || projectsUnavailable || this.policies.value?.status !== "ready";
  }

  private change = (policy: Policy) => {
    const rule = this.rule;
    if (rule && !this.disabled) this.setEdit({ status: "edited", draft: { ...rule.draft, policy } });
  };

  private get writableRule() {
    if (this.disabled) return undefined;
    const { rule, runtime, target } = this;
    return rule && runtime && target ? { rule, runtime, target } : undefined;
  }

  private async submit(intent: "save" | "reset") {
    const writable = this.writableRule;
    if (!writable) return;
    const { rule, runtime, target } = writable;
    if (intent === "reset" ? rule.inherited : rule.problem) return;
    const { draft } = rule;
    const pending: EditState = { status: "saving", draft };
    this.setEdit(pending);
    const reply = await runtime
      .mutate(savePolicy, {
        target,
        kind: this.kind,
        revision: draft.snapshot.revision,
        policy: intent === "reset" ? null : draft.policy,
      })
      .catch(() => ({ status: "unconfirmed" as const }));
    if (this.edit === pending) this.setEdit(writeResult(reply.status, intent, draft));
  }

  render(locations: readonly StorageLocation[]) {
    const disabled = controlsLocked(this.edit);
    return html`<form class="projects-settings-revision-form" aria-label="Revision policies" novalidate
      @submit=${(event: SubmitEvent) => {
        event.preventDefault();
        void this.submit("save");
      }}>
      <div class="projects-settings-revision-fields">
        ${scopeControls(
          {
            admin: this.admin,
            scope: this.selectedScope,
            projectId: this.projectId,
            reader: this.projects,
            disabled,
            selectScope: this.selectScope,
            selectProject: this.selectProject,
          },
          locations,
        )}
        ${picker("File kind", options(kinds), this.kind, !this.target || disabled, this.selectKind)}
      </div>
      ${this.selectedRule()}
    </form>`;
  }

  private selectedRule() {
    const target = this.target;
    if (!target) return nothing;
    const rule = this.rule;
    return html`
      ${
        rule
          ? ruleEditor({
              scope: target.scope,
              panelId: this.panelId,
              rule,
              disabled: this.disabled,
              edit: this.change,
              reset: () => void this.submit("reset"),
            })
          : nothing
      }
      ${feedback(this.edit, this.policies.value, !!rule, this.reload, rule?.problem)}
    `;
  }
}
