# Design tokens

The colors, type, spacing and radius come from the Foundations page in the Prism3D design file. [`shared/web/foundation-tokens.css`](../../shared/web/foundation-tokens.css) defines them as custom properties, except for the page background in [`shared/web/appearance-canvas.css`](../../shared/web/appearance-canvas.css). Both and the tables below are generated from the [Figma export](figma-export.md): change a token in Figma and export it, not here. The Host inlines the canvas stylesheet in each packaged entry so the canvas already has the chosen color before the bundles load. Stylesheets use the property, never the hex value.

## Color

<!-- tokens:color:start -->

| Token | Light | Dark | Use |
| --- | --- | --- | --- |
| `--bg` | `#f6f1e7` | `#1f242c` | Page background |
| `--surface` | `#fffdf8` | `#272d37` | Cards, the sidebar, panels |
| `--sunken` | `#efe8da` | `#313844` | Wells inside a surface: readings, secondary buttons |
| `--ink` | `#23262d` | `#eceef1` | Text, and the nozzle in the mark |
| `--muted` | `#5f646e` | `#a4abb7` | Secondary text. At least 4.5:1 on bg, surface, and sunken |
| `--line` | `#ddd3c1` | `#3d4552` | Borders and dividers. Decorative, not for controls |
| `--accent` | `#2e3440` | `#e6e9ee` | The main button, progress, the current place |
| `--on-accent` | `#ffffff` | `#1f242c` | Text on the accent |
| `--danger` | `#b42318` | `#f2807a` | Stop, remove, errors |
| `--danger-bg` | `#fbe9e6` | `#3a2a2d` | Behind an error message |
| `--field` | `#8a8172` | `#7d8796` | A text field's border. At least 3:1 |
| `--status-printing` | `#1f6fb8` | `#6ca8ee` | Printing |
| `--status-paused` | `#a15c07` | `#f0b45a` | Paused |
| `--status-finished` | `#2c7a4b` | `#5dc98a` | Finished, and a printer that can be reached |
| `--status-failed` | `#b42318` | `#f2807a` | Failed |
| `--status-offline` | `#6b6f78` | `#8e95a1` | Offline |
| `--thermal-heat` | `#c2410c` | `#f59a5b` | Heating, a target above the reading, recirculating air |
| `--thermal-cool` | `#0b6fa4` | `#62b6e6` | Cooling, exhausting air |
| `--spectrum-red` | `#e5484d` | same | The logo only |
| `--spectrum-orange` | `#f76b15` | same | The logo only |
| `--spectrum-yellow` | `#ffc53d` | same | The logo only |
| `--spectrum-green` | `#30a46c` | same | The logo only |
| `--spectrum-blue` | `#0090ff` | same | The logo only |
| `--spectrum-violet` | `#8e4ec6` | same | The logo only |
| `--scrim` | `#23262d` | same | Behind dialogs and menus, and behind controls over a camera picture. Dark in either theme; each use sets its own opacity |
| `--light-on` | `#ffce57` | same | Fill of the lit chamber bulb on the card or camera |
| `--on-scrim` | `#fffdf8` | same | Text and icons on the scrim |
| `--on-band-light` | `#23262d` | same | Dark text on a light filament color band |
| `--family-red` | `#e5484d` | same | The filament catalog's color filter dot for red |
| `--family-orange` | `#f76b15` | same | The filament catalog's color filter dot for orange |
| `--family-yellow` | `#ffc53d` | same | The filament catalog's color filter dot for yellow |
| `--family-green` | `#30a46c` | same | The filament catalog's color filter dot for green |
| `--family-blue` | `#0090ff` | same | The filament catalog's color filter dot for blue |
| `--family-purple` | `#8e4ec6` | same | The filament catalog's color filter dot for purple |
| `--family-black` | `#111111` | same | The filament catalog's color filter dot for black |
| `--family-white` | `#f4f4f4` | same | The filament catalog's color filter dot for white |
| `--accent-hover` | `#414d60` | `#d0d7e1` | Hover on a primary action or checked control. Also the pressed track of an off switch. |
| `--accent-pressed` | `#515f74` | `#b6c1d0` | Pressed primary action or checked control. Also the hover track of an off switch. |

<!-- tokens:color:end -->

A status color always comes with its word ("Printing", "Paused"), never on its own. The spectrum is not a status palette or a chart palette.

[Settings → Appearance](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=451-365) shows three labeled choices side by side: Light (sun), Dark (moon), and System (monitor). System is the default and follows the device's `prefers-color-scheme` live. Light and Dark override it immediately. The choice is saved in this browser and applies to the workshop, sign-in, Filament and Projects screens on the same origin. Both palettes use the same layouts and the Foundations page's tokens.

## Type

Figtree, self-hosted from `@fontsource-variable/figtree`, so the workshop needs no font service. Readings use Figtree too, with tabular figures (`font-variant-numeric: tabular-nums`) so digits line up; there is no monospace face.

<!-- tokens:type:start -->

| Token | Weight | Size / line | Use |
| --- | --- | --- | --- |
| `--type-page-title` | 700 | 28 / 34 | The page heading |
| `--type-headline` | 700 | 20 / 26 | A section or panel heading. Also the card's main fact, such as '1 h 30 m left' |
| `--type-card-title` | 600 | 18 / 24 | A printer's name on its card |
| `--type-body-strong` | 500 | 14 / 20 | The job name, emphasized body text |
| `--type-body` | 400 | 14 / 20 | Body text |
| `--type-secondary` | 400 | 12 / 16 | Captions, the model line. Use the muted color |
| `--type-label` | 600 | 11 / 14 | Labels, uppercase with 0.06em tracking |
| `--type-reading` | 600 | 22 / 26 | A temperature or other reading |
| `--type-reading-small` | 600 | 16 / 20 | A reading in a dense card |
| `--type-checkbox-label` | 400 | 14 / 17 | Checkbox labels beside an 18px box. |
| `--type-secondary-bold` | 700 | 12 / 16 | Selected fleet status labels in tiles and pills. |

<!-- tokens:type:end -->

Each is a `font` shorthand: `font: var(--type-body);`.

## Spacing

Use these for padding, margin and gaps. Like type, the steps scale with the reader's root font size. The name gives the number of pixels at a 16px root.

<!-- tokens:space:start -->

| Token | Figma (px) | CSS | Use |
| --- | --- | --- | --- |
| `--space-2` | 2 | `0.125rem` | Hairline gap. Between a label and its value in a tight tile. |
| `--space-4` | 4 | `0.25rem` | Tight gap. Between an icon or dot and its text. |
| `--space-6` | 6 | `0.375rem` | Small gap. Between items in a compact row. |
| `--space-8` | 8 | `0.5rem` | Default gap inside a control. Padding of small tiles and chips. |
| `--space-10` | 10 | `0.625rem` | Vertical padding of buttons and fields. |
| `--space-12` | 12 | `0.75rem` | Gap between parts of a card. Padding of small cards. |
| `--space-16` | 16 | `1rem` | Card padding. Horizontal padding of buttons. |
| `--space-20` | 20 | `1.25rem` | Gap between sections of a page. |
| `--space-24` | 24 | `1.5rem` | Page padding. Gap between cards in a grid. |
| `--space-32` | 32 | `2rem` | Padding of page sections. Gap between groups on a page. |
| `--space-40` | 40 | `2.5rem` | Outer padding of a page on desktop. |
| `--space-48` | 48 | `3rem` | Largest page padding. Space above and below a page footer. |

<!-- tokens:space:end -->

## Radius

Use these for rounded corners. Only the pill stays in pixels so its ends stay round even at small font sizes.

<!-- tokens:radius:start -->

| Token | Figma (px) | CSS | Use |
| --- | --- | --- | --- |
| `--radius-sm` | 6 | `0.375rem` | Chips, badges, and small inline parts. |
| `--radius-md` | 8 | `0.5rem` | Tiles, fields, and menu items. |
| `--radius-lg` | 10 | `0.625rem` | Buttons and inset panels. |
| `--radius-xl` | 14 | `0.875rem` | Cards, dialogs, and sheets. |
| `--radius-pill` | 999 | `999px` | Fully rounded ends. Pills, toggles, and round buttons. |

<!-- tokens:radius:end -->

## Logo

The mark is a nozzle laying down the spectrum. [`shared/web/src/brand-mark.ts`](../../shared/web/src/brand-mark.ts) defines its shapes and the frame draws the nozzle in the current text color, so it works on either background. [`shared/web/favicon.svg`](../../shared/web/favicon.svg) is the same mark with the nozzle in ink, light ink when the system is dark. The wordmark is the mark beside "Prism3D" in Figtree SemiBold.
