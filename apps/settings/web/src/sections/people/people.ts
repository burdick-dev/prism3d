import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { LocalSettingsSection, type SectionSession, SettingsReadError, signIn } from "../sign-in/session";
import { type Change, changeRoster, messages, type Notice, type Result } from "./changes";
import { Confirmation } from "./confirmation";
import { type Draft, grantView, printerList } from "./grants";
import { askRemoval, passkeyRemoval, profileRemoval, type Removal } from "./removal";
import { type Invite, type NewInvite, type Person, type PersonalCode, type Roster, roster } from "./roster";
import { heading, inviteRow, invites, issuedCode, personRow, rosterRows, warning } from "./rows";

export class SettingsPeople extends LocalSettingsSection {
  private readonly roster = new ResourceController<Roster>(this);
  private readonly printers = new ResourceController<Awaited<ReturnType<typeof printerList.read>>>(this);
  private readonly confirmation = new Confirmation(this);
  private readonly grants = new Map<string, Draft>();
  private readonly renaming = new Map<string, string>();
  private lease: SectionSession | undefined;
  private readingPrinters = false;
  private notice: Notice | undefined;
  private removing: Removal | undefined;
  private busy = false;
  private code: PersonalCode | undefined;
  private invite: NewInvite | undefined;
  private inviteFocus: Element | null = null;
  private lastList: Roster | undefined;

  private get admin() {
    return this.lease?.session.access.role === "admin";
  }
  private get hasPrinters() {
    return this.settings?.installed.some(({ id }) => id === "printers") ?? false;
  }

  private get expired() {
    const value = this.roster.value;
    return value?.status === "failed" && value.error instanceof SettingsReadError && value.error.status === 401;
  }

  private get list() {
    const value = this.roster.value;
    return !this.expired && (value?.status === "ready" || value?.status === "failed") ? value.data : undefined;
  }

  protected override willUpdate() {
    const lease = this.sectionSession();
    if (lease?.session !== this.lease?.session) {
      this.reset();
      this.lease = lease;
      this.roster.use(lease?.runtime, lease ? roster : undefined);
    }
    this.refreshDrafts();
    const reading =
      this.admin && this.hasPrinters && [...this.grants.values()].some((draft) => draft.role === "member");
    if (reading !== this.readingPrinters) {
      this.readingPrinters = reading;
      this.printers.use(lease?.runtime, reading ? printerList : undefined);
    }
  }

  private refreshDrafts() {
    const list = this.list;
    if (!list || list === this.lastList) return;
    if (this.invite && !list.invites.some(({ id }) => this.invite?.id === id)) this.invite = undefined;
    for (const [id, draft] of this.grants) {
      if (!list.people.some((person) => person.id === id && person.access_version === draft.version))
        this.grants.delete(id);
    }
    this.lastList = list;
  }

  protected override updated() {
    if (this.expired && this.settings && this.lease) {
      this.confirmation.dismiss();
      signIn(this.ownerDocument, this.settings);
    }
    if (!this.busy && this.invite && this.inviteFocus && this.inviteReconciled) {
      if (this.settings?.visible && this.ownerDocument.activeElement === this.inviteFocus) {
        this.querySelector('[data-code="invite"]')?.scrollIntoView({ block: "nearest" });
      }
      this.inviteFocus = null;
    }
  }

  private get inviteReconciled() {
    return this.roster.value?.status === "failed" || this.list?.invites.some(({ id }) => this.invite?.id === id);
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.reset();
    this.roster.use(undefined, undefined);
    this.printers.use(undefined, undefined);
  }

  private reset() {
    this.confirmation.dismiss();
    this.lease = undefined;
    this.readingPrinters = false;
    this.printers.use(undefined, undefined);
    this.grants.clear();
    this.renaming.clear();
    this.lastList = undefined;
    this.notice = undefined;
    this.removing = undefined;
    this.busy = false;
    this.code = undefined;
    this.invite = undefined;
    this.inviteFocus = null;
  }

  private async change(change: Change) {
    const lease = this.lease;
    if (!lease || this.busy || this.expired || !this.isCurrent(lease)) return;
    this.busy = true;
    this.notice = undefined;
    if (change.kind === "device" || change.kind === "recovery") this.code = undefined;
    this.requestUpdate();
    const result = await lease.runtime.mutate(changeRoster, change).catch(() => undefined);
    if (lease !== this.lease || !this.isCurrent(lease)) return;
    this.busy = false;
    this.showResult(change, result);
    this.requestUpdate();
  }

  private showResult(change: Change, result: Result | undefined) {
    if (!result) {
      this.notice = { code: "unchanged", message: messages.unchanged };
      return;
    }
    if (result.kind === "sign-in" && this.settings) signIn(this.ownerDocument, this.settings);
    else if (result.kind === "invite") this.invite = result.data;
    else if (result.kind === "code") this.code = result.data;
    else if (result.kind === "notice") {
      const draft = change.kind === "access" ? this.grants.get(change.id) : undefined;
      if (draft && result.notice.code === "access_unconfirmed") draft.notice = result.notice;
      else this.notice = result.notice;
    } else if (result.kind === "done") this.changed(change);
  }

  private changed(change: Change) {
    if (change.kind === "rename") this.renaming.delete(change.id);
    if (change.kind === "access") this.grants.delete(change.id);
    if (change.kind === "remove") {
      if (this.invite?.id === change.id) this.invite = undefined;
      this.closeRemoval();
    }
  }

  private ask(event: Event, removal: Removal) {
    this.confirmation.ask(event);
    this.removing = removal;
    this.notice = undefined;
    this.requestUpdate();
  }

  private closeRemoval = () => {
    this.confirmation.dismiss();
    this.removing = undefined;
    this.notice = undefined;
    this.requestUpdate();
  };

  private person(person: Person, own: boolean, divider: boolean) {
    return personRow({
      person,
      own,
      divider,
      admin: this.admin,
      busy: this.busy,
      standalone: this.settings?.standaloneFilament ?? false,
      grants: this.admin
        ? grantView(person, own, {
            drafts: this.grants,
            busy: this.busy,
            hasPrinters: this.hasPrinters,
            standaloneFilament: this.settings?.standaloneFilament ?? false,
            printers: this.printers.value,
            changed: () => this.requestUpdate(),
            save: (change) => void this.change(change),
          })
        : nothing,
      remove: (event) => this.ask(event, profileRemoval(person)),
      device: () => void this.change({ kind: "device" }),
      recovery: () => void this.change({ kind: "recovery", id: person.id }),
      passkeys: {
        editing: this.renaming,
        edit: (id, draft) => {
          if (draft === undefined) this.renaming.delete(id);
          else this.renaming.set(id, draft);
          this.requestUpdate();
        },
        rename: (id, label) => void this.change({ kind: "rename", id, label }),
        remove: (event, passkey) => this.ask(event, passkeyRemoval(person, passkey)),
      },
    });
  }

  private createInvite = () => {
    if (this.busy) return;
    this.inviteFocus = this.ownerDocument.activeElement;
    void this.change({ kind: "invite" });
  };

  private dismissCode = () => {
    this.code = undefined;
    this.requestUpdate();
  };

  private contents(list: Roster) {
    const { removing, notice, busy, invite, code } = this;
    return html`
      ${rosterRows(
        list,
        (p, i) => this.person(p, p.id === list.you, i > 0),
        (open) => this.openInvite(open, list),
      )}
      ${code ? issuedCode(code, this.dismissCode) : nothing}
      ${this.admin ? invites(this.createInvite, invite, busy) : nothing}
      ${
        removing
          ? askRemoval(
              this.confirmation,
              removing,
              { busy, notice, visible: this.settings?.visible ?? false },
              this.closeRemoval,
              () => void this.change({ kind: "remove", id: removing.id, target: removing.target, list }),
            )
          : nothing
      }`;
  }

  private openInvite(open: Invite, list: Roster) {
    return inviteRow(open, this.busy, () => void this.change({ kind: "remove", id: open.id, target: "invite", list }));
  }

  protected override render() {
    if (!this.lease) return nothing;
    const list = this.list;
    return html`<section class="settings-page-card people">
      ${heading(this.admin, this.settings?.standaloneFilament)}
      ${warning(!this.expired && this.roster.value?.status === "failed", !!list, this.removing ? undefined : this.notice)}
      ${list ? this.contents(list) : nothing}
    </section>`;
  }
}

customElements.define("settings-people", SettingsPeople);
