import { expect, test } from "bun:test";
import { html, LitElement } from "lit";
import { screen } from "../../__tests__/fixture";
import type { Changed } from "../../data/spool-changes";
import { taskProblem } from "../markup";
import { Task } from "../task";

class Editor extends LitElement {
  readonly task = new Task(this);
  action: () => Promise<Changed<string>> = async () => ({ ok: true, value: "Saved" });
  private result = "";

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    return html`<button type="button" ?disabled=${this.task.busy} @click=${this.save}>Save</button>
      ${taskProblem(this.task)} <output role="status">${this.result}</output>`;
  }

  private async save() {
    await this.task.run(this.action, (value) => {
      this.result = value;
    });
  }
}

customElements.define("filament-task-fixture", Editor);

test("an unexpected editor error ends the pending state and a retry can complete", async () => {
  const shown = new Editor();
  shown.action = async () => {
    throw new TypeError("Disconnected");
  };
  document.body.append(shown);
  const save = await screen.findByRole<HTMLButtonElement>("button", { name: "Save" });
  save.click();
  expect((await screen.findByRole("alert")).tagName).toBe("P");
  expect(save.disabled).toBe(false);
  shown.action = async () => ({ ok: true, value: "Saved" });
  save.click();
  await screen.findByText("Saved");
  expect(screen.queryByRole("alert")).toBeNull();
});
