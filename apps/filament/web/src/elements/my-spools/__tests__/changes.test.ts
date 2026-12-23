import { expect, test } from "bun:test";
import { open, placeForTest, screen, waitFor } from "../../../__tests__/fixture";
import { navigate } from "../../../data/location";
import { shelf } from "../../../my-spools/__tests__/fixtures";

const path = "/filament/spools";
const SHELF = "GET /api/filament/spools";
const counted = (spools: number) => ({ ...shelf, counts: { ...shelf.counts, spools } });
const tile = (spools: number) => screen.findByRole("button", { name: `Spools ${spools}` });

async function watchShelf() {
  let stream: ReturnType<Awaited<ReturnType<typeof open>>["api"]["stream"]> | undefined;
  const { api } = await open(
    path,
    { [SHELF]: { body: shelf } },
    {
      narrow: false,
      beforeMount: (api) => {
        stream = api.stream("/api/filament/events");
      },
    },
  );
  await tile(3);
  if (!stream) throw new Error("Expected a Filament change stream");
  stream.open();
  return { api, stream };
}

test("a spool changed elsewhere shows on the page without a reload", async () => {
  const { api, stream } = await watchShelf();
  api.route(SHELF, { body: counted(4) });
  stream.send("spools", { ids: ["K7Q2M"] });
  expect((await tile(4)).getAttribute("aria-pressed")).toBe("true");
});

test("while it is open, coming back to a page reads nothing again", async () => {
  const { api } = await watchShelf();
  await placeForTest("filament-your-spools", (node) => node.setAttribute("filament-id", "polymaker-polyterra-pla"));
  await screen.findByRole("region", { name: "Your spools" });
  navigate("/filament/catalog");
  await screen.findByRole("searchbox", { name: "Search the catalog" });
  const before = api.sent("GET", "/api/filament/spools").length;
  api.route(SHELF, { body: counted(9) });
  navigate(path);
  await tile(3);
  expect(api.sent("GET", "/api/filament/spools")).toHaveLength(before);
});

test("while the stream is down, every visit reads again", async () => {
  const { api, stream } = await watchShelf();
  stream.drop();
  api.route(SHELF, { body: counted(5) });
  navigate("/filament/catalog");
  await screen.findByRole("searchbox", { name: "Search the catalog" });
  navigate(path);
  expect((await tile(5)).getAttribute("aria-pressed")).toBe("true");
});

test("when the stream opens again, the page reads again: a change may have been missed meanwhile", async () => {
  const { api, stream } = await watchShelf();
  stream.drop();
  api.route(SHELF, { body: counted(6) });
  stream.open();
  await tile(6);
  expect(screen.queryByRole("button", { name: "Spools 3" })).toBeNull();
});

test("a reset reads the page again: the service missed what changed", async () => {
  const { api, stream } = await watchShelf();
  api.route(SHELF, { body: counted(7) });
  stream.send("reset", {});
  await tile(7);
  await waitFor(() => expect(screen.queryByRole("button", { name: "Spools 3" })).toBeNull());
});
