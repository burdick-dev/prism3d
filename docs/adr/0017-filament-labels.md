# The filament service draws catalog and library labels

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-11

## Context and Problem Statement

Step 5.5.4 of #123 prints two kinds of label, following 3D Filament Profiles' label options:

- A catalog label for a catalog color. Its QR code opens the color's page.
- A library label for a spool. Its QR code opens the spool's page.

The approved Figma frames (the Label card on a spool's page, 143:2402, and the Catalog label card on a color's page, 177:3471) draw one template, Classic 40 × 30 mm. Their controls are file type (PNG, SVG or PDF), RGB, slots 1–4, View and Download. View opens the label in a new tab to print. Download saves the file. Label printers print at 203 dpi, so the label is 320 × 240 dots, and the QR code scans only when its squares line up with whole dots.

Where are the labels drawn, and what can each control choose?

## Decision Drivers

- One template gives the same label in every file type.
- A QR code's squares are whole printer dots.
- The web bundle stays small.
- A label can be fetched by its address, so View and a later bulk or scanning step can use the same files.
- Labels open only Prism3D pages.

## Considered Options

- The filament service draws every label
- The browser draws every label

## Decision Outcome

Chosen option: "The filament service draws every label", because one Rust template produces the SVG, PNG and PDF alike, and the QR code is placed on whole dots before any file type is made.

- **Addresses.** `GET /api/filament/labels/colors/{id}.{png|svg|pdf}` draws a catalog label. `GET /api/filament/labels/spools/{code}.{png|svg|pdf}` draws a library label, which prints the spool's code. The preview of a new spool's label prints no code, as the spool gets its code when it is saved. The query names the choices: `rgb`, then `slot1` to `slot4`. `GET /api/filament/labels/places/{code}.{png|svg|pdf}` draws a place code: the place's kind and name over a QR code that opens `/filament/places/{code}`, at the place's three-character code ([ADR 0021](0021-public-filament-api.md)). It prints on the same Classic 40 × 30 mm roll as the other labels (Figma Place label 140:2001), and takes no choices. With `download`, the answer for any of the three asks the browser to save the file.
- **Size.** The label is 40 × 30 mm, drawn on a 320 × 240 grid of 203 dpi dots. The PNG is 320 × 240 pixels. The SVG and PDF keep the 40 × 30 mm size.
- **QR code.** It holds the full address of the color's page or the spool's page, built from `PRISM3D_PUBLIC_URL` on Compose and Helm. A [Home Assistant App](0004-oidc-sign-in.md#home-assistant-apps) needs a durable link through Home Assistant to the same code after authentication, not a temporary ingress URL or a credential. Check the destination after a new session and a restart. Each square is a whole number of dots.
- **RGB.** `hex` prints the color's hex, such as `#5EBDDB`. `rgb` prints its channels, such as `94, 189, 219`. `none` prints neither.
- **Slots.** Each slot shows one of: `nozzle`, `bed`, `dry`, `td`, `fan`, `chamber`, `max_flow`, `density`, or `empty`, which leaves the slot blank. A library label can also show `home`, the name of the spool's home, the place it lives (`spools.home_place_id`), not where it is now; a spool with no home prints the dash. A value the catalog lacks prints as a dash. Labels print only values that don't change as the spool is used or moved. Each slot's name prints whole: the name column is as wide as the label's widest slot name, up to half the room beside the QR code, and the value takes the rest.
- **Defaults.** A library label shows Nozzle, Bed, Dry and Chamber, on the spool page and on Add a spool and Add a custom spool, whose Label card previews the label the new spool will get (`GET /api/filament/labels/new/spool.{png|svg|pdf}`). A catalog label shows Nozzle, Bed, Dry and TD. Both print the hex.
- **Text.** The service carries the Figtree font (SIL Open Font License), so every file type uses the app's typeface.
- **Labelife.** Its image and native formats wait for a sample `.aml` file, because the format is not documented.

### Consequences

- Good, because every file type comes from one template, so a PNG, an SVG and a PDF of the same label match.
- Good, because tests can check a label's QR code and dots without a browser.
- Good, because the web app only builds addresses, so its bundle gains no QR or PDF library.
- Bad, because the filament service carries a QR encoder, an SVG renderer, a PDF writer and a font, which makes its image larger.
- Bad, because a new choice on a label needs a service change, not only a web change.

### Confirmation

- Label drawing lives in the filament service. The web app holds no QR or PDF library.
- A test decodes the QR code of a drawn PNG and finds the page's full address.
- A test checks that the QR code's squares start and end on whole dots.

## Pros and Cons of the Options

### The filament service draws every label

- Good, because one template serves all file types and later bulk printing.
- Good, because placing squares on whole dots is checked in Rust tests.
- Bad, because the service image grows by a font and three crates.

### The browser draws every label

- Good, because the service is unchanged.
- Bad, because the web bundle carries a QR library and a PDF library.
- Bad, because the PNG depends on the browser's canvas and fonts, so it can differ from the SVG.

## More Information

The decisions are on #123 (comment of 2026-12-11 on labels). 3D Filament Profiles' Labelife formats, its vertical templates and QR codes that open other websites are out of scope for #123.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
