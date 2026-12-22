# Observe and guide drying without operating the dryer

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-21

## Context and Problem Statement

How can a person track drying in a basic appliance that reports only power draw? A thermostat cycles its heater. A smart plug cannot tell us the selected program, the temperature, whether the filament is dry or whether the dryer can safely lose power.

## Decision Drivers

- A dryer remains a [place](0019-physical-places.md). Moving a spool does not prove it was dried.
- A session may span a service restart, network outage or a change of spools.
- Both [Filament hosts](0022-filament-product.md) need the same history, even without a sensor.

## Considered Options

- Record historical entries only.
- Observe automatic sessions and guide assisted sessions.
- Manage the appliance program or switch power on a schedule.

## Decision Outcome

Choose **Automatic and Assisted**. Filament owns one session and records each spool's participation. The person operates the physical dryer. Keep manual historical entry and existing AMS reports. Do not introduce a Managed mode, program interface or automatic power commands.

**Automatic.** Use sustained power draw in watts from a [bound power meter](0011-settings.md#device-providers). Home Assistant supplies those readings today. Filament owns the detector regardless of provider. Confirm start and end over configurable intervals for that dryer. Ignore brief spikes and bridge thermostat cycles. Record elapsed session time, not the sum of heater-on intervals. Cumulative energy in kWh is an optional measurement, not a power threshold.

**Assisted.** A person chooses the spools and confirms target temperature and duration. Suggest settings only when supported by material guidance; flag incompatible or missing guidance. Start and finish manually without sensors, or attach detected activity to the same session. Reaching the target duration is a reminder, not a stop signal. An early finish or overrun changes the actual duration, not the plan.

**History and recovery.** Keep targets separate from measured values. Leave unknown measurements absent. A spool added or removed mid-run gets only its time in the dryer. Allow review of unassigned sessions and correction of false detections.

Filament consumes [ordered readings and outages](0013-sampled-readings.md#inputs-to-automations) from Observations, not downsampled graphs. Save detector progress and the input cursor with the resulting session and spool history. Resume from that cursor without an open browser. A missing reading is not zero power. If the interval cannot be established, ask for review rather than inventing a finish time.

### Consequences

- Ordinary dryers work with a meter, and assisted timing works with no integration.
- Detection needs per-dryer configuration and a way to resolve uncertain sessions.

### Confirmation

Use recorded readings and [disposable databases](0005-testing-trophy.md). Exercise standby, cycling, interrupted readings, restart, duplicate observations, changing contents and an empty dryer. Check manual and observed assisted runs, conflicting material guidance, early finish and overrun. Verify that no observation, timer or recovery path issues an appliance command.

## Pros and Cons of the Options

### Historical entries only

- Simple, but a person has to remember the times and which rolls were inside.

### Automatic and Assisted

- Supports both monitored and unconnected dryers without assuming a controllable appliance.
- Requires distinguishing targets, observations and gaps in coverage.

### Managed

- Could automate compatible equipment, but a plug does not implement program selection or a safe shutdown sequence. Out of scope.

## More Information

[#495](https://github.com/burdick-dev/prism3d/issues/495) covers detection and history; [#496](https://github.com/burdick-dev/prism3d/issues/496) covers assisted sessions.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
