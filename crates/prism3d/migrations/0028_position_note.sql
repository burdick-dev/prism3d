-- A note about a position that the printer's report cannot settle (#181): an H3C's PrintTool 1
-- reads the same whether its spool is in slot 1's bypass or on the external holder, so its
-- position says the spool may be on the external holder. A code the filament service passes on
-- and the app words; null for most positions.

alter table printer_positions add column note text;
