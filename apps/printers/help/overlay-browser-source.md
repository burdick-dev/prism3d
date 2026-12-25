---
id: printers.overlay-browser-source
title: Add the Browser source to OBS
---

After an Admin [creates an overlay link](help:printers.overlay-preview), **Browser source** shows the URL once. Copy it before choosing **Done**, changing the overlay, switching tabs or opening a different page.

> [!WARNING]
> Anyone with this URL can view the shared information without signing in. Keep it out of screenshots, chat and recordings.

1. Choose **Copy URL**. If copying fails, copy the selected text manually.
2. In OBS Studio, add a **Browser** source. Paste the entire URL, including the part after `#`.
3. Set the width and height to match [Source](help:printers.overlay-source). Check that the expected video or readings appear.

If the output is blank, check that OBS can reach this installation and that you copied the complete URL. Use HTTPS outside a trusted local network.

Prism3D cannot show you the URL again. If you lost it or shared it by mistake, [revoke the link](help:printers.overlay-tokens) and make a new one. In the app’s Help, **Open Settings** from this article takes an Admin to Overlay tokens.
