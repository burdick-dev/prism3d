# Place spools where they physically are, and let printers record the moves they see

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-12

## Context and Problem Statement

Places today are shelves, dryers and printers (`0003_places.sql`). A shelf can hold boxes one level deep, a printer is one place, and a spool records only which place it is in. That cannot say a spool sits in an AMS at position 3, on an external holder, or in row 2 of a cube shelf. It also cannot tell what changes a place: a person, or a printer's report.

The printer service now reports each slot's RFID tag (#160), and #12 asks the filament service to keep spools' places in step with the AMS. Printers differ:

- An H2D can have several AMS units and two external spools, and its filament track switch can change which toolhead an AMS feeds in the middle of a job.
- A Snapmaker U1 has four external spools, one per toolhead, read by RFID.
- An X1C has one external spool; a Prusa MK4 without an MMU or a plain Klipper printer reports none.
- An AMS can be unplugged from one printer and plugged into another.

What is a place, where in it can a spool be, and who may change it?

## Decision Drivers

- A place is where a spool physically is. Only a person moves a spool or an AMS. Software may record a move a printer saw; it never guesses one.
- One writer for each table (ADR 0010, ADR 0015).
- A shipped migration is never edited (ADR 0007).
- Simple first; real users' feedback decides whether more is needed.

## Considered Options

- Physical places with a spot inside them, and printers' reports recorded as moves
- Keep places as they are and add a free-text spot to a spool
- Make the printer a spool's place and record the toolhead feeding it

## Decision Outcome

Chosen option: "Physical places with a spot inside them, and printers' reports recorded as moves", because it says where a spool is in the words a person uses to find it, and it lets a printer record only what it saw.

### Places

| Kind | What it records | Who changes it |
|---|---|---|
| Shelf | Columns × rows, editable; a climate reading | A person |
| Cabinet | Columns × rows, editable; whether it has an active dehumidifier; a climate reading | A person |
| Dryer | Optional climate and power readings for [drying sessions](0028-drying-sessions.md) | A person places the spools; a meter never moves them |
| AMS | Its positions (1–4, or 1–2 for an AMS HT), the printer it is attached to now | Added when a printer first reports it; a person can rename it |
| External holder | Part of a printer, as the printer reports it | Added from the printer's report |

- A shelf or cabinet is one or more columns side by side, like bookcases in a library, and each column has rows. A shelf with one column is a single bookcase.
- A spool's spot is its place, plus a column (when the place has more than one) and a row on a shelf or cabinet, or a position in an AMS. A spool on a shelf is never placed at a point along a row.
- A spool can be on a shelf or cabinet with no column or row yet. A place has one code, not one per spot. After a person scans a place's code, each spool they scan goes into that place, and they are asked for its column and row. They can skip the question, and the spool stays in the place with no spot until someone sets one.
- Places do not nest. Boxes inside shelves go away; a bin is its own cabinet or shelf.
- A shelf or cabinet's size can be edited. Shrinking it is refused while spools sit in, or have their home in, the columns or rows it would remove, naming them.
- A climate reading is one humidity and temperature per shelf or cabinet, not per row, from an external sensor (#8).
- A dryer has no positions.
- An AMS is its own place, so it can move between printers with its spools. It is named after its printer and Bambu's unit letter, such as "H2D A" or "X1C A", unique in the workshop, and keeps its name when it moves until a person renames it. It is recognized by its serial number when the printer reports one. An AMS first reported without a serial number keeps its place when the printer reports one later: the place takes the serial, unless another place already has it.
- External holders are named as the printer reports them, such as "H2D External left" or "U1 External 2". A printer that reports none has one "External" holder, so a spool can be placed on it by hand.
- A printer itself is never a spool's place. A spool never records a toolhead; the printer card shows which toolhead is feeding, live.

### Moves

- A spool's home is its exact spot on a shelf or cabinet, column and row included when it has them. Return puts it back there.
- When a printer reports a tagged spool in a position, the spool is moved there and its history says the printer saw it. A spool the filament service had in that position before becomes not placed.
- When a printer reports a position empty, the spool the filament service had there, tagged or not, becomes not placed. Its history names the position it left, and Return is offered.
- When a printer reports a different material or color in a position than the untagged spool placed there, the position shows the mismatch and nothing moves.
- An AMS that stops being reported (its printer is offline or removed, or it was unplugged) keeps its place and its spools. Its card says it is not attached, or that its printer is offline. Plugged in again, on this printer or another, it picks up where it was.

### Who writes what

The printer service writes what it sees: each AMS unit, each position and external holder, and what each reports, in a table it owns. The filament service reads that table, as it reads `printers` today (ADR 0015), and is the only writer of places and spools. It turns a change in what a printer reports into the moves above.

Each report records when the printer saw it. The filament service applies a report to a position only when the spool it would move was placed before the printer saw it. A move a person records after that wins, and the report is skipped.

### Consequences

- Good, because a spool's place reads the way a person finds it: "Cube shelf, column 3, row 2" or "H2D A, position 3".
- Good, because an AMS moved between printers keeps its spools, and a switched-off printer loses nothing.
- Good, because a printer never moves a spool it did not see move.
- Bad, because a spool taken out of an AMS is not placed until someone returns or moves it.
- Bad, because existing boxes become places of their own, and the migration moves their spools with them.
- Bad, because the printer service gains a table, and the filament service must apply its changes once each.

### Confirmation

- No spool row holds a toolhead.
- Only the filament service writes `places` and `spools`; the printer service writes only its own slot table.
- A move recorded from a printer's report names the printer in the spool's history.
- Integration tests cover a tagged spool moving in, a position reported empty, an untagged mismatch, an AMS that stops being reported, and a report seen before a person's later move.

## Pros and Cons of the Options

### Physical places with a spot inside them, and printers' reports recorded as moves

- Good, because every location is one place plus at most a column and row or a position.
- Good, because moves are recorded the same way whether a person or a printer saw them.
- Bad, because it needs a migration of places and spools, and Figma changes.

### Keep places as they are and add a free-text spot to a spool

- Good, because it needs the least change.
- Bad, because "Top" on one spool and "row 1" on another never match, and nothing can draw the shelf.
- Bad, because an AMS still cannot move between printers with its spools.

### Make the printer a spool's place and record the toolhead feeding it

- Good, because it matches the printer card.
- Bad, because the filament track switch can change the toolhead in the middle of a job, so the record goes stale.
- Bad, because an AMS moved between printers loses its spools.

## More Information

- Decisions of 2026-12-12, in #123 step 7 and #12.
- Bambu Studio and the printer's screen letter AMS units A, B, C and D; the default names follow them.
- Whether each Bambu printer reports an AMS serial number is checked when the printer service's table is built. Without one, an AMS is recognized by its printer and unit number, and that is trusted only while it stays plugged in. When such an AMS stops being reported while its printer is online, the next AMS without a serial number that a printer reports, in that port or anywhere else, is not applied until a person says on the printer card whether it is that AMS or a new one. A printer that went offline and came back is not asked.
- Look again when users ask for places inside places, positions in a dryer, or a climate reading per row, or when real use shows how often an AMS without a serial number moves.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

~~None.~~

~~A climate reading is one humidity and temperature per shelf or cabinet, not per row, from an external sensor (#8).~~

A physical place, including a dryer, may bind an external temperature sensor, an external humidity sensor, or both. Show these once per place, not per row or per spool, and separately from any climate sensor built into an AMS. Whether a cabinet has a dehumidifier is descriptive; it does not imply a sensor binding, live readings from the dehumidifier, or that it is running.

~~A spool the filament service had in that position before becomes not placed.~~

The app calls this state **Holding**. It is the default for in-stock spools without a destination and keeps the previous home for Return. A new, unclaimed tag of the same kind rules out a differently tagged occupant, which moves to Holding, but does not identify a replacement. Color and material alone still never cause a move. Linking a tag is an explicit placement at the slot that reads it, not a replay of an older report.
