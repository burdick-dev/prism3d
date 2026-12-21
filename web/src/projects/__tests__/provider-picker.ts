import { screen } from "@testing-library/react";
import type userEvent from "@testing-library/user-event";

export function providerPicker() {
  return screen.getByRole("button", { name: /^Search with:/ });
}

export async function chooseProvider(user: ReturnType<typeof userEvent.setup>, name: string) {
  const picker = providerPicker();
  if (picker.getAttribute("aria-expanded") === "false") await user.click(picker);
  await user.click(screen.getByRole("radio", { name: (label) => label.startsWith(`${name} ·`) }));
  await user.click(screen.getByRole("button", { name: "Done" }));
}
