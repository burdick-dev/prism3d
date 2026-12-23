import { expect, test } from "bun:test";
import { waitingOf } from "../receipt";
import { destinationOf, receiptPlaces, startingSpot } from "../spot-choice";
import { ams, cabinet, holder, jade, ocean, other, places, shelf } from "./fixtures";

test("only orders from the same seller with the same number count as still waiting", () => {
  const sameNumber = { ...other, seller: "Polymaker", order_number: "BL-10482" };
  expect(waitingOf([jade, ocean, sameNumber], [ocean])).toBe(1);
  expect(waitingOf([jade, ocean, other], [other])).toBe(0);
});

test("a missing place does not become Holding; a partial shelf spot cannot be submitted", () => {
  expect(destinationOf([], startingSpot())).toEqual({ to: { place: null }, label: "Holding" });
  expect(destinationOf([], startingSpot(shelf.code))).toBeNull();
  const columnOnly = { ...startingSpot(shelf.code), column: 2 };
  expect(destinationOf(places, columnOnly)).toBeNull();
  expect(destinationOf(places, { ...columnOnly, row: 1 })).toEqual({
    to: { place: shelf.code, column: 2, row: 1 },
    label: "Shelf A · Column 2, row 1",
  });
});

test("one-column storage needs only a row and one AMS spool can name a position", () => {
  expect(destinationOf(places, { ...startingSpot(cabinet.code), row: 2 })).toMatchObject({
    to: { place: cabinet.code, row: 2 },
  });
  expect(destinationOf(places, { ...startingSpot(ams.code), position: 3 })).toEqual({
    to: { place: ams.code, position: 3 },
    label: "H2D Workshop A · Position 3",
  });
  expect(receiptPlaces(places, false, true)).toEqual([shelf, cabinet, ams]);
  expect(receiptPlaces(places, true, true)).toEqual([shelf, cabinet, ams, holder]);
  expect(receiptPlaces(places, true, false)).toEqual([shelf, cabinet]);
});
