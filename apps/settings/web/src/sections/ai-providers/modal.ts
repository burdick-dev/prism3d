/** A hidden Settings pane keeps its dialog draft without leaving a modal on the top layer. */
export class ProviderModal {
  private dialog: HTMLDialogElement | undefined;
  private opener: HTMLElement | undefined;

  sync(host: HTMLElement, visible: boolean) {
    const current = host.querySelector<HTMLDialogElement>("dialog.settings-page-ai-dialog") ?? undefined;
    if (current !== this.dialog) {
      this.close(visible, host);
      this.dialog = current;
      this.opener = undefined;
    }
    if (!current) return;
    if (!visible) {
      this.close(false, host);
      return;
    }
    if (current.open) return;
    const active = host.ownerDocument.activeElement;
    if (!this.opener && active instanceof HTMLElement && host.contains(active)) this.opener = active;
    current.showModal();
    current.querySelector<HTMLElement>("[autofocus], [data-ai-focus]")?.focus();
  }

  close(restore: boolean, host: HTMLElement) {
    if (!this.dialog?.open) return;
    this.dialog.close();
    if (!restore) return;
    const target = this.opener?.isConnected ? this.opener : host.querySelector<HTMLElement>("#ai-providers");
    target?.focus();
  }
}
