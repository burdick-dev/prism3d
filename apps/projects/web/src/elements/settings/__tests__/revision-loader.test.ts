import { afterEach, expect, test } from "bun:test";
import { BrowserRuntime } from "@prism3d/shared/runtime";
import { fireEvent, screen } from "@testing-library/dom";
import { LitElement } from "lit";
import { RevisionPolicies } from "../../../settings/revisions/panel";
import { admin, cleanup, disclosure } from "./revision-fixture";

afterEach(cleanup);

test("a failed lazy editor load stays confined to its disclosure until the document is reloaded", async () => {
  const module = Promise.withResolvers<never>();
  let loads = 0;
  const requests: string[] = [];
  const runtime = new BrowserRuntime({
    installed: [{ id: "projects", apiBase: "/api/projects/" }],
    fetch: async (url) => {
      requests.push(url);
      return new Response(null, { status: 404 });
    },
  });
  runtime.setSession(admin);

  class RevisionHost extends LitElement {
    private readonly panel = new RevisionPolicies(this, () => {
      loads += 1;
      return module.promise;
    });

    protected override createRenderRoot() {
      return this;
    }

    protected override willUpdate() {
      this.panel.use(runtime);
    }

    protected override render() {
      return this.panel.render([]);
    }
  }
  customElements.define("projects-revision-loader-test", RevisionHost);
  const host = new RevisionHost();
  document.body.append(host);
  const button = await screen.findByRole("button", disclosure);
  expect(loads).toBe(0);
  fireEvent.click(button);
  await screen.findByRole("status", { name: "Loading revision policies…" });
  module.reject(new TypeError("The editor module could not be loaded."));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("editor_unavailable");
  expect(screen.queryByRole("form", disclosure)).toBeNull();

  fireEvent.click(button);
  await host.updateComplete;
  expect(screen.queryByRole("alert")).toBeNull();
  fireEvent.click(button);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("editor_unavailable");
  expect(loads).toBe(1);
  expect(requests).toEqual([]);
  runtime.setSession(null);
});
