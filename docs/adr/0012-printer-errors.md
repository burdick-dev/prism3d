# Describe printer errors in Prism3D's own messages and levels

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-10

## Context and Problem Statement

Each maker reports errors in its own way. Bambu sends HMS and `print_error` codes, PrusaLink says only that the printer needs attention or has an error, and Klipper sends a line of text. How should the card and the job record describe an error?

## Decision Drivers

- Every maker should get the same treatment.
- The text will be localised later (#109).
- The image Prism3D ships should not carry a copy of a maker's message catalogue.
- What a person has to do matters more than how the maker grades the error.
- An error is part of the job it happened in.

## Considered Options

- Download and bundle each maker's catalogue at build time, and show its text
- Prism3D's own messages and levels, with the maker's code beside them
- Show only the maker's raw code or text

## Decision Outcome

Chosen option: "Prism3D's own messages and levels, with the maker's code beside them", because it treats every maker the same, keeps the text in one place for localisation, and ships no maker's text.

- **Messages:** Prism3D has categories. Each category holds messages, and each message has an id such as `filament.ran_out`, a default level, and English text the service owns.
- **Mapping:** a table Prism3D owns maps each maker's code to a message. A code the table does not list gets its module's general message, or the printer message.
- **Codes:** the card always shows the maker's code, linked to the maker's page for it where there is one. Bambu's HMS help page is linked without the printer's serial.
- **Levels:** there are four, by what the print needs:
  - **Stop:** the print has to stop, or the printer has stopped it.
  - **Act:** the print waits for a person.
  - **Check:** something may be wrong.
  - **Info:** nothing is wrong.
- **Raising a level:** the printer's state can raise the most serious error's level, and nothing lowers it. A paused job makes it at least Act, and a job the printer ended on an error makes it Stop.
- **Job events:** each error is written to its job's events once, with the message, its level at that moment, and the printer's code or words.
- **Actions:**
  - Pause, Resume, Stop, the light, jogging and heaters live only in the card's controls, which follow the job's state rather than the error.
  - The error panel says what happened and what to do, and offers only actions that belong to that error, such as Retry or "Filament extruded, continue", once Prism3D can send them (#110).
  - Plate cleared stays the ended job's own prompt.

### Consequences

- Good, because a person reads the same message for the same problem, whichever printer raised it.
- Good, because localisation has one place to look up text by id.
- Bad, because the mapping table needs upkeep as makers add codes; an unlisted code still shows, but with a general message.

### Confirmation

- The service sends `errors` with `message`, `level`, `title`, `detail`, `code`, `link`, and `said`.
- No maker's message text appears in the repository.
- The error panel has no Pause, Resume, or Stop button.
- Error events in `job_events` have kind `error`.

## Pros and Cons of the Options

### Download and bundle each maker's catalogue at build time, and show its text

- Good, because every code has the maker's full text.
- Bad, because the card would read differently for each maker, and the image would carry and redistribute the maker's text.

### Show only the maker's raw code or text

- Good, because there is nothing to maintain.
- Bad, because a code tells a person nothing about what to do.

## More Information

- Decision and Figma updates: #89.
- Localisation: #109.
- Actions printers offer that Prism3D cannot send yet: #110.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

~~None.~~

### Amendment 1

- Date: 2026-12-10

This sentence is struck:

~~The service sends `errors` with `message`, `level`, `title`, `detail`, `code`, `link`, and `said`.~~

~~The service sends `errors` with `message`, `level`, `title`, `detail`, `code`, `link`, `said`, and `slot`.~~ (struck by Amendment 2) `slot` names the filament slot an error is about, by its unit's place and its number, when the printer says which, such as the slot a Bambu AMS runout names.

An open door is raised by Prism3D itself, not the maker's mapping: on a model with a door sensor, a door open while a job prints or is paused is `enclosure.door_open` at Check. Like any error, it is written to the job's events once, and a pause raises it to Act when it is the most serious error; if the printer also reports a more serious one, that one is raised and shown in the panel instead. The card also shows when the door opened, timed from the job's start if the door was already open.

### Amendment 2

- Date: 2026-12-10

This sentence, from Amendment 1, is struck:

~~The service sends `errors` with `message`, `level`, `title`, `detail`, `code`, `link`, `said`, and `slot`.~~

The service sends `errors` with `message`, `level`, `place`, `title`, `detail`, `code`, `link`, `said`, `slot`, `unit`, and `heater`. `unit` names a filament unit by its place in the card's list, and `heater` names a heater as the card's tiles do: a toolhead's label, `bed`, or `chamber`.

Each message has a place beside its level: the part of the card it is about, where it shows (#89).

- **Job:** the error panel, only while a job is running or has ended and is still on the plate. Once there is a print queue, a job message also shows before a queued job. On an idle printer with nothing queued, it is not shown.
- **Slot:** a caution mark on that slot in the filament section, whose details say what is wrong.
- **Filament unit:** a caution mark on the unit's header.
- **Heater:** on that temperature tile and in its panel, whether or not a job is running.
- **Camera:** on the camera view.
- **Door:** the Door chip, and the error panel once a pause raises it to Act, as Amendment 1 says.
- **Printer:** the notices list, opened from the notices chip, which counts the printer messages raised now and is hidden when there are none.

A message about a slot, unit, or heater the printer did not name shows on the unit it did name, or else in the notices list. A camera message on a printer whose card shows no camera is listed there too. The printer's state raises only a job or door message: a paused job makes the most serious of those at least Act.

Notices are only the printer's current messages. A job's events belong to its job record (#15), and a printer going offline or coming back is a metric, not a notice.

### Amendment 3

- Date: 2026-12-10

A message is also listed in notices when the card doesn't show the part it is about: a slot that is empty or not in the filament list, a unit when the card shows no slots, a heater with no tile, or a camera on a printer whose card shows none. An empty slot has no details to open, so its message would otherwise have nowhere to be read.

While a job prints, a Stop or Act message about any part makes the printer need attention, not only one about the job.

After a pause raises a job or door message, the messages are put back in order, most serious first.

### Amendment 4

- Date: 2026-12-10

This sentence, from the decision, is struck:

~~Pause, Resume, Stop, the light, jogging and heaters live only in the card's controls, which follow the job's state rather than the error.~~

Pause, Resume, Stop, the light, jogging and heaters live only in the card's controls, which follow the job's state. One error also limits them: while the printer reports a fault on a heater, Set temperature offers Off alone, because turning a faulty heater off is the one safe change. The service refuses any other target for that heater with `heater_fault`. Off can be sent even when the card doesn't know the heater's target, as with the bed.
