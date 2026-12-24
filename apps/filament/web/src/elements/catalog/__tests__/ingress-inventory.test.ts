import { expect, test } from "bun:test";
import { open, screen } from "../../../__tests__/fixture";
import { card, overview, page, polyterra } from "../../../catalog/__tests__/fixtures";
import { shelf } from "../../../my-spools/__tests__/fixtures";

test("deep links, catalog filters and browser history stay under ingress; source links stay external", async () => {
  const ingress = "/api/hassio_ingress/fixture";
  const api = `${ingress}/api/filament`;
  const path = `${ingress}/filament/catalog`;
  const id = polyterra.filament.id;
  const { user } = await open(
    "/filament/catalog?material=PLA",
    {
      [`GET ${api}/catalog`]: { body: overview },
      [`GET ${api}/catalog/filaments`]: ({ query }) => ({
        body: page(new URLSearchParams(query).get("material") === "PLA" ? [card(id, "PolyTerra PLA")] : []),
      }),
      [`GET ${api}/catalog/filaments/${id}`]: { body: polyterra },
      [`GET ${api}/spools`]: { body: shelf },
    },
    { ingress },
  );
  const item = await screen.findByRole("link", { name: "PolyTerra PLA" });
  expect(item.getAttribute("href")).toBe(`${path}/${id}`);
  expect(screen.getByRole("link", { name: "Catalog" }).getAttribute("href")).toBe(`${path}?material=PLA`);
  await user.click(item);
  await screen.findByRole("heading", { level: 1, name: "PolyTerra PLA" });
  expect(window.location.pathname).toBe(`${path}/${id}`);
  expect(screen.getByRole("link", { name: "← Catalog" }).getAttribute("href")).toBe(`${path}?material=PLA`);
  expect(screen.getByRole("link", { name: "Data sheet" }).getAttribute("href")).toBe(
    "https://example.com/polyterra.pdf",
  );
  window.history.back();
  await screen.findByRole("link", { name: "PolyTerra PLA" });
  expect(window.location.pathname + window.location.search).toBe(`${path}?material=PLA`);
  window.history.forward();
  await screen.findByRole("heading", { level: 1, name: "PolyTerra PLA" });
  expect(window.location.pathname).toBe(`${path}/${id}`);
});
