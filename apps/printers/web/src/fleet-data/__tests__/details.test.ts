import { expect, test } from "bun:test";
import { facts, noDetails, nozzleSize, plateAndLayer } from "../details";

test("the card displays only complete layer counts and preserves independently known plate numbers", () => {
  expect(plateAndLayer(noDetails)).toBeNull();
  expect(plateAndLayer({ ...noDetails, layer: 42 })).toBeNull();
  expect(plateAndLayer({ ...noDetails, plate: 3, layer: 42 })).toBe("Plate 3");
  expect(plateAndLayer({ ...noDetails, layer: 42, total_layers: 160 })).toBe("Layer 42 of 160");
  expect(plateAndLayer({ ...noDetails, plate: 3, layer: 42, total_layers: 160 })).toBe("Plate 3 · layer 42 of 160");
});

test("missing facts stay absent; reported signal and door remain visible apart from notice count", () => {
  expect(facts(noDetails)).toEqual([]);
  expect(facts({ ...noDetails, wifi_dbm: -64, door_open: false }, false, 1)).toEqual([
    { kind: "wifi", label: "Wi-Fi signal −64 dBm", text: "−64 dBm" },
    { kind: "door", open: false, label: "Door closed", text: "Closed" },
    { kind: "notices", text: "1 notice", short: "1", label: "1 notice from the printer" },
  ]);
  expect(facts({ ...noDetails, door_open: true }, false, 2)).toEqual([
    { kind: "door", open: true, warn: false, label: "Door open", text: "Open" },
    { kind: "notices", text: "2 notices", short: "2", label: "2 notices from the printer" },
  ]);
  expect(facts({ ...noDetails, door_open: true }, true)).toEqual([
    { kind: "door", open: true, warn: true, label: "Door open", text: "Door open" },
  ]);
});

test("a machine that does not report its nozzle size never gets an inferred diameter", () => {
  expect(nozzleSize(null)).toBe("—");
  expect(nozzleSize(0.4)).toBe("0.4");
  expect(nozzleSize(0.275)).toBe("0.28");
});
