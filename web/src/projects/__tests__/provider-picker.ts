import { screen } from "@testing-library/react";
import type userEvent from "@testing-library/user-event";

export function providerPicker() {
  return screen.getByRole<HTMLSelectElement>("combobox", { name: "Search with" });
}

export async function chooseProvider(user: ReturnType<typeof userEvent.setup>, name: string) {
  const option = screen.getByRole("option", { name: (label) => label.split(" · ")[0] === name });
  await user.selectOptions(providerPicker(), option);
}
