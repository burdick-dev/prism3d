import { expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import { inComposition } from "../../__tests__/lit-document";
import { LitSpool } from "../spool";

test("a missing publication reports an unavailable spool without a misleading link", async () => {
  await inComposition(
    { apps: [{ id: "filament", apiBase: "/api/filament/", sidebar: [], settingsSections: [], elements: [] }] },
    async () => {
      const view = render(<LitSpool code="K7Q2M" />);
      await screen.findByRole("alert", { name: "Filament unavailable" });
      expect(screen.queryByRole("link")).toBeNull();
      expect(screen.queryByLabelText("Remaining weight")).toBeNull();
      view.unmount();
    },
  );
});
