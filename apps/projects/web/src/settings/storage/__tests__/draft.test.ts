import { expect, test } from "bun:test";
import { connectionUpdate } from "../draft";

const draft = {
  name: " Cloud ",
  endpoint: "  ",
  bucket: " files ",
  region: " eu-west-1 ",
  access_key_id: " demo-id ",
  secret_access_key: " demo-secret ",
};

test("S3 trims the name and destination but preserves key bytes", () => {
  expect(connectionUpdate(draft)).toEqual({
    action: "add_s3",
    name: "Cloud",
    endpoint: null,
    bucket: "files",
    region: "eu-west-1",
    access_key_id: " demo-id ",
    secret_access_key: " demo-secret ",
  });
});

test.each(["name", "bucket", "region", "access_key_id", "secret_access_key"])(
  "S3 cannot be added with a blank %s",
  (field) => {
    expect(connectionUpdate({ ...draft, [field]: "   " })).toBeNull();
  },
);

test("rotation can never change a location’s name or destination and still needs both keys", () => {
  expect(connectionUpdate(draft, "existing")).toEqual({
    action: "rotate",
    id: "existing",
    access_key_id: " demo-id ",
    secret_access_key: " demo-secret ",
  });
  expect(connectionUpdate({ ...draft, access_key_id: "" }, "existing")).toBeNull();
  expect(connectionUpdate({ ...draft, secret_access_key: " " }, "existing")).toBeNull();
});
