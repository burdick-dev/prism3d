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
- **Places:** each message has a place beside its level: the part of the card it is about, where it shows (#89).
  - **Job:** the error panel, only while a job is running or has ended and is still on the plate. Once there is a print queue, a job message also shows before a queued job. On an idle printer with nothing queued, it is not shown.
  - **Slot:** a caution mark on that slot in the filament section, whose details say what is wrong.
  - **Filament unit:** a caution mark on the unit's header.
  - **Heater:** on that temperature tile and in its panel, whether or not a job is running.
  - **Camera:** on the camera view.
  - **Door:** the Door chip, and the error panel once a pause raises it to Act, as the open door rule below says.
  - **Printer:** the notices list, opened from the notices chip, which counts the printer messages raised now and is hidden when there are none.
- **Where the card lacks the part:** a message about a slot, unit, or heater the printer did not name shows on the unit it did name, or else in the notices list. A message is also listed in notices when the card doesn't show the part it is about: a slot that is empty or not in the filament list, a unit when the card shows no slots, a heater with no tile, or a camera on a printer whose card shows none. An empty slot has no details to open, so its message would otherwise have nowhere to be read.
- **Notices:** notices are only the printer's current messages. A job's events belong to its job record (#15), and a printer going offline or coming back is a metric, not a notice.
- **Open door:** an open door is raised by Prism3D itself, not the maker's mapping. On a model with a door sensor, a door open while a job prints or is paused is `enclosure.door_open` at Check. Like any error, it is written to the job's events once, and a pause raises it to Act when it is the most serious error; if the printer also reports a more serious one, that one is raised and shown in the panel instead. The card also shows when the door opened, timed from the job's start if the door was already open.
- **Raising a level:** the printer's state raises only a job or door message, and nothing lowers a level. A paused job makes the most serious of those at least Act, and a job the printer ended on an error makes it Stop. After a pause raises a job or door message, the messages are put back in order, most serious first.
- **Attention:** while a job prints, a Stop or Act message about any part makes the printer need attention, not only one about the job.
- **Job events:** each error is written to its job's events once, with the message, its level at that moment, and the printer's code or words.
- **Actions:**
  - Pause, Resume, Stop, the light, jogging and heaters live only in the card's controls, which follow the job's state. One error also limits them: while the printer reports a fault on a heater, Set temperature offers Off alone, because turning a faulty heater off is the one safe change. The service refuses any other target for that heater with `heater_fault`. Off can be sent even when the card doesn't know the heater's target, as with the bed.
  - The error panel says what happened and what to do, and offers only actions that belong to that error, such as Retry or "Filament extruded, continue", once Prism3D can send them (#110).
  - Plate cleared stays the ended job's own prompt.

### Consequences

- Good, because a person reads the same message for the same problem, whichever printer raised it.
- Good, because localisation has one place to look up text by id.
- Bad, because the mapping table needs upkeep as makers add codes; an unlisted code still shows, but with a general message.

### Confirmation

- The service sends `errors` with `message`, `level`, `place`, `title`, `detail`, `code`, `link`, `said`, `slot`, `unit`, and `heater`. `slot` names the filament slot an error is about, by its unit's place and its number, when the printer says which, such as the slot a Bambu AMS runout names. `unit` names a filament unit by its place in the card's list, and `heater` names a heater as the card's tiles do: a toolhead's label, `bed`, or `chamber`.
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

### Bambu print-error guidance (#112)

Original: ~~**Codes:** the card always shows the maker's code, linked to the maker's page for it where there is one. Bambu's HMS help page is linked without the printer's serial.~~

Replacement: **Codes:** show the maker's code beside Prism3D's own explanation and next step. Bambu HMS codes keep their existing help links. Eight-digit Bambu `print_error` codes get a separately labeled link to a relevant troubleshooting guide where verified, or to the [Bambu error-code reference](https://wiki.bambulab.com/en/hms/error-code). A reference does not imply that every code has an entry. An undocumented code keeps the general job message. `link_label`, when present, describes the destination without replacing the raw code. These links carry no printer identifier; Prism3D does not fetch the maker's catalog at runtime.

### Recover a paused Bambu print (#110)

Original: ~~The error panel says what happened and what to do, and offers only actions that belong to that error, such as Retry or "Filament extruded, continue", once Prism3D can send them (#110).~~

Replacement: The error panel says what happened and what to do, then shows only the fault-specific actions the server currently offers. For Bambu, Prism3D owns a reviewed allowlist of **exact model, serial prefix, print error and action** combinations. Confirm the action in the panel after the physical remedy and with hands clear. Generic Pause, Resume and Stop stay in Controls; alarm silencing, overrides and reminder suppression are not fault actions.

The offer is scoped to the live session, the native paused job, and the exact fault and slot evidence. Guessed job identities, missing or stale telemetry, unverified Developer Mode, a door that isn't known to be closed, and incompatible or ambiguous prompts fail closed. An observed job requires the workshop's Admin permission; a valid signed-in session alone isn't a grant. At dispatch, get a full report and serialize the authorization and binding rechecks with enqueue. Bambu's AMS commands do not carry the fault or job identity on the wire: Prism3D checks both immediately before enqueue, but cannot serialize against a person operating the physical printer.

Enqueue is not success. Subsequent device reports can show that the same print resumed or that the printer moved on from the prompt. An unchanged report or timeout cannot unlock another send. A correlated rejection or a newly observed prompt can allow a new confirmation. **Check printer now** asks for status without sending another action. While the service is running, an uncertain attempt survives MQTT reconnects and printer session replacement for the same saved printer and serial. Offers themselves never survive either kind of reconnect or a service restart. After a service restart, check the printer before attempting any action whose result was uncertain. The printer's own controls remain the fallback for cases Prism3D cannot verify.
