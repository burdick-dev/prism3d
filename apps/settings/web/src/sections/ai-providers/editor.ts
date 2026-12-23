import type { providerApi } from "./api";
import type { Draft, Kind, Problem, Provider } from "./provider-data";
import { readFailed } from "./responses";
import { ChatgptFlow } from "./sign-in";

type Form = { readonly kind: Kind; readonly editing?: Provider | undefined; readonly draft: Draft };
type Details = { readonly at: "provider"; readonly provider: Provider; readonly checked?: boolean };
type View =
  | { readonly at: "list" }
  | { readonly at: "choose" }
  | ({ readonly at: "form" } & Form)
  | ({ readonly at: "confirm" } & Form)
  | { readonly at: "chatgpt"; readonly flow: ChatgptFlow }
  | (Details & { readonly dialog?: "remove" | "plan" });

type Actions = {
  readonly update: () => void;
  readonly current: () => boolean;
  readonly signIn: () => void;
};

const staleList = "This list may be out of date: a stopped check could not be followed by reading it again.";
const unread = "The check was stopped, and the providers could not be read again. The provider may have been saved.";
const unreadSignIn = "The providers could not be read again. ChatGPT may have been connected meanwhile.";

/** Only drafts and navigation live here. Saved providers come from the runtime resource. */
export class ProviderEditor {
  view: View = { at: "list" };
  problem: Problem | undefined;
  busy = false;
  stale = false;
  private checking: AbortController | undefined;

  constructor(
    private readonly api: ReturnType<typeof providerApi>,
    private readonly actions: Actions,
  ) {}

  dispose() {
    this.stop();
    if (this.view.at === "chatgpt") this.view.flow.dispose();
  }

  get listProblem(): Problem | undefined {
    return this.stale ? (this.problem ?? { message: staleList, code: "list_stale" }) : undefined;
  }

  private show(view: View) {
    if (this.view.at === "chatgpt") this.view.flow.dispose();
    this.view = view;
    this.clearProblem();
  }

  clearProblem() {
    this.problem = undefined;
    this.actions.update();
  }

  list() {
    this.show({ at: "list" });
  }

  open(provider: Provider, checked = false, dialog?: "plan") {
    this.show(dialog ? { at: "provider", provider, checked, dialog } : { at: "provider", provider, checked });
  }

  async choose() {
    await this.whileBusy(async () => {
      await this.reread();
      if (this.actions.current()) this.show({ at: "choose" });
    });
  }

  async retry() {
    await this.whileBusy(async () => {
      const providers = await this.reread();
      this.problem = providers ? undefined : { message: readFailed, code: "read_failed" };
    });
  }

  edit(kind: Kind, editing?: Provider) {
    if (kind === "chatgpt") {
      this.chatgpt(editing);
      return;
    }
    this.show({ at: "form", kind, editing, draft: { address: editing?.address ?? "", key: "" } });
  }

  draft(change: Partial<Draft>) {
    const view = this.view;
    if (view.at !== "form" || this.busy) return;
    this.show({ ...view, draft: { ...view.draft, ...change } });
  }

  back(editing: Provider | undefined) {
    if (editing) this.open(editing);
    else this.show({ at: "choose" });
  }

  backToForm(form: Form) {
    this.show({ ...form, at: "form" });
  }

  stop() {
    this.checking?.abort();
  }

  async connect() {
    const form = this.view;
    if (form.at !== "form" && form.at !== "confirm") return;
    await this.whileBusy(async () => {
      const { kind, editing, draft } = form;
      const controller = new AbortController();
      this.checking = controller;
      const outcome = await this.api.save(kind, draft, editing, form.at === "confirm", controller.signal);
      this.checking = undefined;
      if (!this.actions.current()) return;
      if (outcome.status === "ok") this.open(outcome.data, true);
      else if (outcome.status === "stopped") await this.stopped(editing);
      else if (outcome.http === 401) this.actions.signIn();
      else await this.refused(form, outcome.problem, outcome.http !== undefined);
    });
  }

  private async refused(form: Form, problem: Problem, answered: boolean) {
    if (problem.code === "confirm_host") return this.show({ ...form, at: "confirm" });
    if (problem.code === "provider_changed") return this.overtaken(form, problem);
    this.backToForm(form);
    this.problem = answered ? { ...problem, message: `${problem.message} Nothing was saved.` } : problem;
  }

  private async stopped(editing: Provider | undefined) {
    const providers = await this.reread();
    if (!this.actions.current()) return;
    const now = providers?.find(({ id }) => id === editing?.id);
    if (now) this.open(now);
    else this.list();
    if (!providers) this.problem = { message: unread, code: "unread" };
  }

  private async overtaken(form: Form, problem: Problem) {
    const providers = await this.reread();
    if (!this.actions.current()) return;
    if (!providers) {
      this.backToForm(form);
      this.problem = { message: readFailed, code: "unread" };
      return;
    }
    const now = providers.find(({ id }) => id === form.editing?.id);
    if (!now) return this.list();
    this.backToForm({ ...form, editing: now });
    this.problem = problem;
  }

  askRemove(view: Details) {
    this.show({ ...view, dialog: "remove" });
  }

  closeDialog(view: Details) {
    if (!this.busy) this.open(view.provider, view.checked);
  }

  async remove(provider: Provider) {
    await this.whileBusy(async () => {
      const outcome = await this.api.remove(provider);
      if (!this.actions.current()) return;
      if (outcome.status === "ok" || (outcome.status === "failed" && outcome.http === 404)) this.list();
      else if (outcome.status === "failed") {
        if (outcome.http === 401) this.actions.signIn();
        else this.problem = outcome.problem;
      }
    });
  }

  private chatgpt(replacing: Provider | undefined) {
    const flow = new ChatgptFlow(this.api, replacing, {
      ...this.actions,
      saved: (provider) => this.open(provider, true, replacing ? undefined : "plan"),
      settled: (why) => this.settledSignIn(replacing, why),
    });
    this.show({ at: "chatgpt", flow });
    void flow.renew();
  }

  private async settledSignIn(replacing: Provider | undefined, why?: Problem) {
    const providers = await this.reread();
    if (!this.actions.current()) return true;
    if (!providers) {
      this.problem = { message: unreadSignIn, code: "unread" };
      return false;
    }
    const now = providers.find(({ kind }) => kind === "chatgpt");
    if (now?.id === replacing?.id && now?.updated_at === replacing?.updated_at) return false;
    if (now) this.open(now);
    else this.list();
    this.problem = why;
    return true;
  }

  private async reread() {
    const result = await this.api.readAgain();
    if (!this.actions.current()) return undefined;
    if (result.status === "failed" && result.http === 401) this.actions.signIn();
    this.stale = result.status !== "ok";
    return result.status === "ok" ? result.data.providers : undefined;
  }

  private async whileBusy(operation: () => Promise<void>) {
    if (this.busy || !this.actions.current()) return;
    this.busy = true;
    this.clearProblem();
    try {
      await operation();
    } finally {
      this.busy = false;
      if (this.actions.current()) this.actions.update();
    }
  }
}
