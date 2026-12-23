import { afterEach, expect, jest, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { cleanup, render, screen } from "../../__tests__/as-member";
import { OriginalDigest } from "../library/original-digest";

afterEach(() => {
  cleanup();
  jest.restoreAllMocks();
});

test("a browser that refuses the clipboard leaves the SHA-256 to copy by hand", async () => {
  const user = userEvent.setup();
  jest.spyOn(navigator.clipboard, "writeText").mockRejectedValue(new Error("denied"));
  render(<OriginalDigest sha256="ab12" />);
  await user.click(screen.getByText("SHA-256"));
  await user.click(screen.getByRole("button", { name: "Copy SHA-256" }));
  expect(screen.getByText("ab12")).toBeTruthy();
  expect(screen.getByRole("status").getAttribute("data-state")).toBe("failed");
});
