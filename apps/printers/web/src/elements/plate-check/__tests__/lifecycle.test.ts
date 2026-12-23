import { expect, spyOn, test } from "bun:test";
import { waitFor } from "@testing-library/dom";
import { admin, calibrated, mount, path, post, preview, result, status, visit } from "./fixture";

test("a slow calibration read is released on a printer switch and cannot overwrite the current printer", async () => {
  const late = Promise.withResolvers<Response>();
  const plate = mount({
    [`GET ${path}`]: () => late.promise,
    "GET /api/printers/other%2F1/plate-check": () =>
      Response.json({ ...calibrated, references: [calibrated.references[0]] }),
  });
  await plate.actionStatus("loading");
  expect(plate.ui.queryByRole("button", { name: "Check now" })).toBeNull();
  const first = plate.traffic[0]?.signal;
  expect(first?.aborted).toBe(false);
  plate.check.setAttribute("printer-id", "other/1");
  await plate.ui.findByRole("heading", { name: "Empty references (1/5)" });
  expect(first?.aborted).toBe(true);
  late.resolve(Response.json(calibrated));
  await settle();
  plate.ui.getByRole("heading", { name: "Empty references (1/5)" });
  expect(plate.ui.queryByRole("button", { name: "View Enclosure light" })).toBeNull();
  expect(plate.sent(post)).toEqual([]);
});

test("a comparison from the old printer cannot publish after the identifier changes", async () => {
  const plate = await visit();
  const late = Promise.withResolvers<Response>();
  plate.route(post, () => late.promise);
  await plate.click("Check now");
  await plate.actionStatus("working");
  plate.reply("GET /api/printers/other/plate-check", {
    ...calibrated,
    name: "Other",
    references: [calibrated.references[0]],
  });
  plate.check.setAttribute("printer-id", "other");
  await plate.ui.findByRole("heading", { name: "Empty references (1/5)" });
  late.resolve(Response.json(result));
  await settle();
  expect(plate.ui.queryByRole("region", { name: "Comparison result" })).toBeNull();
  expect(plate.ui.queryByRole("img", { name: "Current plate photo" })).toBeNull();
  expect(plate.button("Check now").disabled).toBe(false);
});

test("disconnect discards a pending capture; reattaching starts with no inspection", async () => {
  const plate = await visit();
  const late = Promise.withResolvers<Response>();
  plate.route(post, () => late.promise);
  await plate.click("Calibration");
  await plate.click("Take new photo");
  await plate.actionStatus("working");
  plate.check.remove();
  late.resolve(Response.json(preview));
  await settle();
  plate.doc.body.append(plate.check);
  await plate.ui.findByRole("button", { name: "Check now" });
  await plate.click("Calibration");
  expect(plate.ui.queryByRole("img", { name: "New plate photo" })).toBeNull();
  expect(plate.confirm().disabled).toBe(true);
  expect(plate.nameField().value).toBe("");
});

test("the runtime drops old pixels when access changes and does not ask the API for members", async () => {
  const plate = await visit();
  const late = Promise.withResolvers<Response>();
  plate.route(post, () => late.promise);
  await plate.click("Check now");
  await plate.actionStatus("working");
  const request = plate.traffic.find((call) => call.target === post);
  expect(request?.signal?.aborted).toBe(false);
  const before = plate.traffic.length;
  plate.runtime.setSession({
    epoch: 2,
    access: { role: "member", profile: "fixture", version: 1, printer_ids: ["atlas"] },
  });
  expect((await plate.ui.findByRole("alert")).getAttribute("data-error")).toBe("forbidden");
  expect(request?.signal?.aborted).toBe(true);
  expect(plate.traffic).toHaveLength(before);
  plate.runtime.setSession(null);
  await waitFor(() => expect(plate.ui.getByRole("alert").getAttribute("data-error")).toBe("signed_out"));
  plate.runtime.setSession({ ...admin, epoch: 3 });
  await plate.ui.findByRole("button", { name: "Check now" });
  late.resolve(Response.json(result));
  await settle();
  expect(plate.ui.queryByRole("img", { name: "Current plate photo" })).toBeNull();
});

test("the ingress prefix applies to the breadcrumb and camera API without starting a sign-in flow", async () => {
  const ingress = "/ingress";
  const plate = mount(
    {
      [`GET ${ingress}${path}`]: () => Response.json(calibrated),
      [`POST ${ingress}${path}`]: () => status(401),
    },
    ingress,
  );
  using assign = spyOn(plate.view.location, "assign").mockImplementation(() => {});
  await plate.ui.findByRole("button", { name: "Check now" });
  expect(plate.ui.getByRole("link", { name: "Back to Printers" }).getAttribute("href")).toBe(`${ingress}/`);
  await plate.click("Check now");
  expect((await plate.ui.findByRole("alert")).getAttribute("data-error")).toBe("signed_out");
  expect(plate.sent(`POST ${ingress}${path}`)).toEqual([{ action: "check", revision: "second" }]);
  expect(assign).not.toHaveBeenCalled();
});

test("malformed success responses cannot be used as calibration or as a camera image", async () => {
  const plate = mount({ [`GET ${path}`]: () => Response.json({ ...calibrated, area: [[0, 0]] }) });
  expect((await plate.ui.findByRole("alert")).getAttribute("data-error")).toBe("unavailable");
  expect(plate.ui.queryByRole("button", { name: "Check now" })).toBeNull();
  plate.reply(`GET ${path}`, calibrated);
  await plate.click("Reload");
  await plate.ui.findByRole("button", { name: "Check now" });

  plate.reply(post, { ...result, image: "/elsewhere.jpg" });
  await plate.click("Check now");
  expect((await plate.ui.findByRole("alert")).getAttribute("data-error")).toBe("unavailable");
  expect(plate.ui.queryByRole("img", { name: "Current plate photo" })).toBeNull();
  plate.reply(post, result);
  await plate.click("Check now");
  expect((await plate.ui.findByRole<HTMLImageElement>("img", { name: "Current plate photo" })).src).toBe(result.image);
});

test.each([
  {
    ...calibrated,
    area: [
      [0.2, 0.3],
      [0.8, 0.3],
      [0.9, 0.8],
      [1.1, 0.8],
    ],
  },
  { ...calibrated, references: [{ id: "bad", name: "Invalid reference", image: "/not-a-jpeg" }] },
])("unusable reference library or out-of-bounds outline cannot enable capture: %#", async (body) => {
  const plate = mount({ [`GET ${path}`]: () => Response.json(body) });
  expect((await plate.ui.findByRole("alert")).getAttribute("data-error")).toBe("unavailable");
  expect(plate.ui.queryByRole("button", { name: "Take new photo" })).toBeNull();
  expect(plate.ui.queryByRole("button", { name: "Check now" })).toBeNull();
});

const settle = () => new Promise<void>((resolve) => setImmediate(resolve));
