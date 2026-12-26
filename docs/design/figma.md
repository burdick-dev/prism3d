# Working in Figma

Start with [which designs to use](README.md#which-designs-to-use) and the issue. Open the
[Prism3D design index](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=474-6051)
in the current file, not the Design Archive. Follow the issue's links to the actual
desktop and phone frames. Check the page, section, state and incoming links, not just
the frame name. If the link is stale or two designs disagree, ask which one to use.

## Start read-only

For a question, audit or implementation comparison, leave the file alone. Compare the
live frames and interactions with the relevant [mandates](README.md), [ADRs](../adr/README.md)
and issue. Report differences with node links. A design can lead the code, and a note
in a frame can lag a decision. Neither changes the scope of an implementation issue.

Use the Figma access available to you and follow its session and permission requirements.
If you cannot inspect the file, say so. The [tokens](tokens.md) and
[component spec](../../shared/web/figma-components.json) describe the last committed
export, not the live screens. Ask for a frame link, render, export or access as needed;
do not reconstruct a missing state from the archive.

## Iterate in the real flow

1. Before editing, save a named file version that identifies the work. If you cannot
   make a restore point, ask the file owner to make one first. Record the target node
   IDs and, for shared changes, the variants, instance counts and representative renders.
2. Edit in place. For example, put a new General setting inside Settings with its real
   heading, tabs and navigation. Do not make a separate proposal page, section or
   shortcut, or add “Proposal”, “not yet approved”, “superseded” or “do not build” labels.
   Describe the **current design** and the choices still open, not a draft awaiting sign-off.
3. Reuse the shell, component instances, auto layout, Color and Size variables and text
   styles. Preserve master and variant IDs, overrides and named parts used by the
   [component export](figma-export.md#component-spec). The Printer card set lives on
   Printers to preserve its prototype links. Do not move it to Components.
4. Wire the states into the existing walkthrough. Follow the entry, action, cancel or
   error path and return on each affected layout. Preserve linked frame IDs where
   possible. If replacement is necessary, redirect incoming interactions and update
   references in docs and issues. Once authorized to remove the old frames, delete only
   those replaced, rather than keeping hidden copies or moving them to the archive.

Use fictional data. For [connected accounts](../development/community-accounts.md) and
[AI connections](../adr/0027-one-ai-provider.md), distinguish **Your profile** from
**Workshop**. Accounts, hosted connections, credentialed model endpoints and model
choices are personal. Never reveal another profile's connection names, status or pending
sign-ins, or add a sharing switch. Local printers are workshop resources. A shared model
service must be deliberately configured, confirmed local and credential-free. An empty
key field does not make a hosted service shared.

## Check the result

- Inspect renders at desktop and phone widths for wrapping, clipping, overlaps and
  focus visibility. For shared controls, check Light and Dark on both `bg` and `surface`.
  Verify the actual paints as well as the bindings: a correct binding can still render
  with a stale color.
- Compare affected instances and variants with the before state. Check fixed and
  content-sized instances, including long labels. A stable instance count does not
  prove the layout stayed intact. Remove temporary inspection frames you created.
- Leave these differences alone unless the task explicitly addresses them. Recheck the
  live master first; `text: null` in the export means no assigned style, not permission
  to pick the nearest one.

  | Master | What to preserve |
  | --- | --- |
  | [Checkbox](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=393-258) | Labels use Figtree Regular 14 with automatic line height. Applying Body (14/20) raises the control height from 18 to 20 px. |
  | [Fleet status](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1235-1076) | Selected labels use Bold 12/16. Secondary has the same size and line height but is Regular. |
  | Action, Field, Toggle and Checkbox | The drawn states are default, focus and disabled. Do not invent hover or pressed variants as part of cleanup. |

## Hand off the change

Link the affected frames and name the restore point. Say what changed, which paths and
themes you inspected visually, what you only measured and what remains unchecked.
Call out any unresolved choices without asking for a blanket approval.

Always flag changes to **Color, Size or text styles**, including descriptions, and to
**shared masters or variants**, even if they look unchanged. The first set is Action,
Field, Toggle, Checkbox, Chip, Badge, Status chip, Reading tile, Printer card and Fleet
status. The export also inventories other Components masters.

Moving or reusing instances on a screen without changing their masters or tokens
needs neither an export nor a [ratchet](../development/ci.md#ratchet) entry. When
implementing a design, fix new differences in the code. Remove the budget entries
for differences you fixed; do not add or replace entries to match a new design.

For design-only work, name the exports that need refreshing. For implementation, follow
[Exporting from Figma](figma-export.md), tokens first if both changed. Include exports,
generated files and matching code in the same pull request. Run the affected
[local checks](../development/ci.md#local-preflight). They read committed data, not live
Figma. [Appearance tests](../development/testing.md#appearance) compare mapped controls,
not whole screens against screenshot baselines.
