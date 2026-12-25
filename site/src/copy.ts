export async function copyCode(
  button: HTMLButtonElement,
  content: string,
  clipboard: Pick<Clipboard, "writeText"> | undefined,
) {
  if (!clipboard) {
    button.dataset["copy"] = "unavailable";
    button.textContent = "Select and copy manually";
    return;
  }
  button.disabled = true;
  try {
    await clipboard.writeText(content);
    button.dataset["copy"] = "copied";
    button.textContent = "Copied";
  } catch {
    button.dataset["copy"] = "failed";
    button.textContent = "Copy failed. Try again";
  } finally {
    button.disabled = false;
  }
}
