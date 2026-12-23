# Retired shared-workshop SQL

`0012` repaired old shared-workshop rows in both owners and is no longer run.
`0032` selected between a local view and a cross-owner join. Existing standalone
installations that already applied `0032` still validate its original checksum;
it is not executed on any maintained path. The replacement view is installed by
`0042` on every Filament database.
