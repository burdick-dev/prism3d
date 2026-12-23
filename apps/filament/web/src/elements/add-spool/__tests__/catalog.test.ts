import { afterEach, expect, test } from "bun:test";
import { screen, waitFor, within } from "../../../__tests__/fixture";
import { labelPopup, restoreLabelPopup } from "../../../add-spool/__tests__/tab";
import { today } from "../../../add-spool/form";
import { polyterra } from "../../../catalog/__tests__/fixtures";
import { MY_SPOOLS, rememberSearch } from "../../../data/remembered-search";
import { addPath, filamentPath, mountAdd } from "./fixture";

afterEach(restoreLabelPopup);

test("Add a spool offers invoice and catalog choices and preserves the remembered stock address", async () => {
  rememberSearch(MY_SPOOLS, "?q=jade");
  const { user } = await mountAdd("");
  const start = within(await screen.findByRole("region", { name: "How would you like to start?" }));
  const invoice = start.getByRole("link", { name: /^Add from invoice/ });
  expect(invoice.getAttribute("href")).toBe("/filament/invoice");
  expect(invoice.getAttribute("data-accepts")).toBe("images");
  expect(start.getByRole("link", { name: "Back to My spools" }).getAttribute("href")).toBe("/filament/spools?q=jade");
  expect(screen.getByRole("complementary", { name: "Add now or when it arrives" }).tagName).toBe("ASIDE");
  await user.click(start.getByRole("link", { name: /^Choose from catalog/ }));
  expect(window.location.pathname).toBe("/filament/catalog");
});

test("a catalog spool starts ready to save in Holding", async () => {
  await mountAdd();
  await screen.findByRole("heading", { level: 1, name: "Add a spool" });
  expect(screen.getByRole("button", { name: "1 kg", pressed: true }).tagName).toBe("BUTTON");
  expect(screen.getByRole("button", { name: "Spool", pressed: true }).tagName).toBe("BUTTON");
  expect(screen.getByRole("status", { name: "Catalog empty spool weight" }).tagName).toBe("P");
  expect(screen.getByRole("textbox", { name: "Starting weight" })).toHaveProperty("value", "1000 g");
  expect(screen.getByRole("textbox", { name: "Place" })).toHaveProperty("value", "Holding");
  expect(screen.getByLabelText("Purchased on")).toHaveProperty("value", today());
  expect(
    within(screen.getByRole("region", { name: "Filament" }))
      .getByRole("link", { name: "Change" })
      .getAttribute("href"),
  ).toBe("/filament/catalog/polymaker-polyterra-pla");
});

test("saving a purchased spool sends its purchase fields and opens its code", async () => {
  const { api, user } = await mountAdd();
  await user.type(await screen.findByRole("textbox", { name: "Price" }), "$24.99");
  await user.type(screen.getByRole("textbox", { name: "Purchased from" }), "Polymaker");
  await user.type(screen.getByRole("textbox", { name: "Purchase order number" }), " 112-4471 ");
  await user.type(screen.getByRole("textbox", { name: "Lot" }), "PM2411-07");
  await user.type(screen.getByRole("textbox", { name: "NFC tag" }), "04:A2:5B");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools/K7Q2M"));
  expect(api.sent("POST", addPath)[0]?.body).toEqual({
    color_id: "polyterra-black",
    count: 1,
    starting_weight_grams: 1000,
    bought_as: "spool",
    empty_spool_weight_grams: 145,
    size: { weight: 1000, diameter: 1.75, refill: false },
    bought_on: today(),
    price: 24.99,
    currency: "USD",
    seller: "Polymaker",
    order_number: "112-4471",
    lot: "PM2411-07",
    nfc_tag: "04:A2:5B",
  });
});

test("several refills have no empty spool weight and open My spools", async () => {
  const { api, user } = await mountAdd(undefined, {
    [`POST ${addPath}`]: { status: 201, body: { spools: [{ code: "K7Q2M" }, { code: "J4DWT" }] } },
  });
  await user.click(await screen.findByRole("button", { name: "Refill" }));
  expect(screen.queryByRole("status", { name: "Catalog empty spool weight" })).toBeNull();
  const count = screen.getByRole("textbox", { name: "How many" });
  await user.clear(count);
  await user.type(count, "2");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(window.location.pathname).toBe("/filament/spools"));
  expect(api.sent("POST", addPath)[0]?.body).toEqual({
    color_id: "polyterra-black",
    bought_as: "refill",
    count: 2,
    starting_weight_grams: 1000,
    size: { weight: 1000, diameter: 1.75, refill: true },
    bought_on: today(),
  });
});

test("an invalid count is blocked locally and a corrected form can show a service refusal", async () => {
  const { api, user } = await mountAdd(undefined, {
    [`POST ${addPath}`]: { status: 409, body: { error: "That NFC tag is already on another spool." } },
  });
  const count = await screen.findByRole("textbox", { name: "How many" });
  await user.clear(count);
  await user.type(count, "1.5");
  const save = screen.getByRole("button", { name: "Save" });
  await user.click(save);
  expect(count.getAttribute("aria-invalid")).toBe("true");
  expect(api.sent("POST", addPath)).toEqual([]);
  await user.clear(count);
  await user.type(count, "1");
  await user.click(save);
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("add-refused");
  expect(save).toHaveProperty("disabled", false);
});

test("label preview reflects weight and opens the saved spool's label", async () => {
  const tabs = labelPopup();
  const { user } = await mountAdd();
  const preview = await screen.findByRole("img", { name: "Label preview" });
  const starting = screen.getByRole("textbox", { name: "Starting weight" });
  await user.clear(starting);
  await user.type(starting, "750");
  expect(preview.getAttribute("src")).toBe("/api/filament/labels/new/spool.png?color=polyterra-black&grams=750");
  await user.click(screen.getByRole("button", { name: "Save and print label" }));
  await waitFor(() =>
    expect(tabs[0]?.location.href).toBe(
      "/api/filament/labels/spools/K7Q2M.png?rgb=hex&slot1=nozzle&slot2=bed&slot3=dry&slot4=chamber",
    ),
  );
});

test("a refused save closes the print tab", async () => {
  const tabs = labelPopup();
  const { user } = await mountAdd(undefined, {
    [`POST ${addPath}`]: { status: 422, body: { error: "That color is not in the catalog." } },
  });
  await user.click(await screen.findByRole("button", { name: "Save and print label" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("add-refused");
  expect(tabs[0]?.closed).toBe(true);
});

test("an unknown color offers the custom-spool route instead of Save", async () => {
  await mountAdd("?filament=polymaker-polyterra-pla&color=missing");
  expect((await screen.findByRole("heading", { level: 1, name: "Color not found" })).tagName).toBe("H1");
  expect(screen.getByRole("link", { name: "Add a custom spool" }).getAttribute("href")).toBe(
    "/filament/spools/new?custom",
  );
  expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
});

test("an expired save closes its label tab and keeps the return to the same spool form", async () => {
  const tabs = labelPopup();
  const { api, user } = await mountAdd(undefined, { [`POST ${addPath}`]: { status: 401 } });
  await user.click(await screen.findByRole("button", { name: "Save and print label" }));
  await waitFor(() => expect(tabs[0]?.closed).toBe(true));
  const destination = new URL(api.navigations()[0] ?? "/", location.origin);
  expect(destination.pathname).toBe("/login");
  expect(destination.searchParams.get("next")).toBe(location.pathname + location.search);
});

test("a new color address releases the older in-flight catalog read", async () => {
  let signal: AbortSignal | null | undefined;
  const stale = Promise.withResolvers<{ body: typeof polyterra }>();
  const { api, element } = await mountAdd(undefined, {
    [`GET ${filamentPath}`]: (_, init) => {
      signal = init?.signal;
      return stale.promise;
    },
  });
  await screen.findByRole("status", { name: "Loading spool form" });
  await waitFor(() => expect(api.sent("GET", filamentPath)).toHaveLength(1));
  element.setAttribute("search", "?filament=new-filament&color=missing");
  await screen.findByRole("heading", { name: "Color not found" });
  expect(signal?.aborted).toBe(true);
  stale.resolve({ body: polyterra });
  expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
});

test("a late Save and print result cannot navigate or write a label for a replacement draft", async () => {
  const tabs = labelPopup();
  const save = Promise.withResolvers<{ status: number; body: { spools: { code: string }[] } }>();
  const { api, element, user } = await mountAdd(undefined, { [`POST ${addPath}`]: () => save.promise });
  await user.click(await screen.findByRole("button", { name: "Save and print label" }));
  await waitFor(() => expect(api.sent("POST", addPath)).toHaveLength(1));
  element.setAttribute("search", "?filament=polymaker-polyterra-pla&color=missing");
  await screen.findByRole("heading", { name: "Color not found" });
  save.resolve({ status: 201, body: { spools: [{ code: "K7Q2M" }] } });
  await waitFor(() => expect(tabs[0]?.closed).toBe(true));
  expect(tabs[0]?.location.href).toBe("");
  expect(window.location.pathname).toBe("/filament/spools/new");
});

test("ingress hosts the catalog read, label preview and save under the same prefix", async () => {
  const prefix = "/api/hassio_ingress/fixture";
  const { api, user } = await mountAdd(
    undefined,
    {
      [`GET ${prefix}${filamentPath}`]: { body: polyterra },
      [`POST ${prefix}${addPath}`]: { status: 201, body: { spools: [{ code: "K7Q2M" }] } },
    },
    { ingress: prefix, standalone: true },
  );
  const preview = await screen.findByRole("img", { name: "Label preview" });
  expect(preview.getAttribute("src")).toBe(
    `${prefix}/api/filament/labels/new/spool.png?color=polyterra-black&grams=1000`,
  );
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(window.location.pathname).toBe(`${prefix}/filament/spools/K7Q2M`));
  expect(api.sent("POST", `${prefix}${addPath}`)[0]?.headers.get("X-Filament-If-Profile")).toBe("ada");
});
