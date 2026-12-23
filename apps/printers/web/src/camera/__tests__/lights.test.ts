import { expect, test } from "bun:test";
import { printerFixture as printer } from "../../fleet-data/__tests__/printer-fixture";
import { CameraLights, type SwitchLight } from "../lights";

const tick = () => new Promise<void>((done) => setImmediate(done));

test("an accepted light-on is released before a reopened camera can turn it on again", async () => {
  const firstOn = Promise.withResolvers<boolean>();
  const turnOff = Promise.withResolvers<boolean>();
  const commands: [string, boolean][] = [];
  const switchLight: SwitchLight = async (_printer, control, leaving) => {
    commands.push([control, leaving]);
    if (commands.length === 1) return firstOn.promise;
    if (control === "light_off") return turnOff.promise;
    return false;
  };
  const lights = new CameraLights(switchLight);
  const watched = printer({ light_on: false });
  lights.turnOn(watched);
  await tick();
  lights.releaseAll(true);
  lights.turnOn(watched);
  await tick();
  expect(commands).toEqual([["light_on", false]]);
  firstOn.resolve(true);
  await tick();
  expect(commands).toEqual([
    ["light_on", false],
    ["light_off", true],
  ]);
  turnOff.resolve(true);
  await tick();
  expect(commands).toEqual([
    ["light_on", false],
    ["light_off", true],
    ["light_on", false],
  ]);
  lights.releaseAll();
});

test("a rejected light-on or an already-on light does not earn a light-off", async () => {
  const commands: string[] = [];
  const lights = new CameraLights(async (_printer, control) => {
    commands.push(control);
    return false;
  });
  const on = printer({ id: "already-on", light_on: true });
  const off = printer({ id: "off", light_on: false });
  lights.turnOn(on);
  lights.turnOn(off);
  await tick();
  lights.releaseAll();
  await tick();
  expect(commands).toEqual(["light_on"]);
});
