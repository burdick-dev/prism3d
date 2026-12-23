# Retired shared-workshop SQL

These files are retained byte-for-byte for inspection and recovery of an older
deployment with its matching binary. They are not embedded in the maintained
workshop migrator. `0000_workshop.sql` initializes the separated workshop without
inventory tables or foreign keys to them. `0068_position_reports.sql` retains
the local columns from `0028` and `0050` without the peer notifications.

The separated binary refuses the former shared-workshop history rather than
rewriting checksums or opening it as an empty inventory. The deployment needs a
separate Filament database. This is the Machines–Filament cutover, not #539's
generalized owner baselines or a data conversion tool.
