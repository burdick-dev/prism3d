-- The test catalog: rows for the tables of crates/filament/src/catalog/schema.sql, the schema the
-- published catalog.sqlite has (ADR 0018). `catalog()` in src/catalog.rs loads the schema, then
-- these rows. Ids are as the catalog gives them: the Open Filament Database's own, OpenPrintTag's
-- UUIDs, and UUIDv5s for the rest; color_aliases keeps other sources' ids for a color.
insert into sources values ('ofdb', 'Open Filament Database', 'MIT', 'https://openfilamentdatabase.org', 'the Open Filament Database (SimplyPrint, MIT, https://openfilamentdatabase.org)');
insert into sources values ('maker', 'Makers'' technical data sheets', 'MIT', 'https://github.com/burdick-dev/prism3d-filament-catalog', 'makers'' own technical data sheets, each linked from its filament (gathered by burdick-dev, MIT, https://github.com/burdick-dev/prism3d-filament-catalog)');
insert into sources values ('openprinttag', 'OpenPrintTag', 'MIT', 'https://openprinttag.org', 'OpenPrintTag (Prusa Research, MIT, https://openprinttag.org)');
insert into sources values ('filamentcolors', 'FilamentColors.xyz', 'CC BY 4.0', 'https://filamentcolors.xyz', 'FilamentColors.xyz (CC BY 4.0, https://filamentcolors.xyz)');
insert into brands values ('35548d60-534c-589c-b1fc-77fbde19daf2', 'Elegoo', 'filamentcolors', NULL);
insert into brands values ('brand-bambu', 'Bambu Lab', 'ofdb', NULL);
insert into brands values ('brand-prusa', 'Prusament', 'ofdb', NULL);
insert into brands values ('dec1d3b8-8039-58f8-b26d-fd2737915d32', 'Polymaker', 'openprinttag', NULL);
insert into filaments values ('bambu-pla-basic', 'brand-bambu', 'PLA Basic', 'PLA', 'ofdb', '[1.75,2.85]', 0.02, 1.26, 190.0, 230.0, 35.0, 45.0, 15.0, 35.0, 55.0, 8.0, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'D', 83.0, 'https://example.test/pla-basic.pdf', NULL, 0, '{"bed":"ofdb","chamber":"openprinttag","data_sheet_url":"ofdb","density":"ofdb","diameter_tolerance":"openprinttag","drying":"ofdb","nozzle":"ofdb","shore_hardness":"openprinttag"}', NULL);
insert into colors values ('0f6c2f6e-0001-4000-8000-000000000001', 'bambu-pla-basic', 'Red', '#C12E1F', NULL, 'ofdb', '[]', '["red"]', 1.6, 45.1, 58.2, 41.7, 'RAL 3020', '7626 C', '["matte"]', '#C3301F', 1.4, 'https://filamentcolors.xyz/media/bambu-red-front.jpg', 'https://filamentcolors.xyz/media/bambu-red-back.jpg', 'https://filamentcolors.xyz/swatch/101/', 0, '{"hex":"ofdb","lab":"openprinttag","measured":"filamentcolors","pantone":"filamentcolors","ral":"filamentcolors","traits":"openprinttag","transmission_distance":"ofdb"}');
insert into color_aliases values ('7a1d0c2e-0002-4000-8000-000000000001', '0f6c2f6e-0001-4000-8000-000000000001', 'openprinttag', NULL);
insert into color_aliases values ('da6c35de-e35d-5b83-8bff-9fe845b5eb5c', '0f6c2f6e-0001-4000-8000-000000000001', 'filamentcolors', NULL);
insert into sizes values ('0f6c2f6e-0001-4000-8000-000000000001', 1.75, 0, 1000.0, 250.0, '6975337030128', '10200', NULL, NULL, NULL, '{"barcode":"ofdb","empty_spool_weight":"ofdb","sku":"openprinttag"}', NULL);
insert into store_links values ('0f6c2f6e-0001-4000-8000-000000000001', 1.75, 0, 1000.0, 'Bambu Lab Store', 'https://example.test/bambu/red', NULL, 'ofdb');
insert into sizes values ('0f6c2f6e-0001-4000-8000-000000000001', 1.75, 1, 1000.0, NULL, NULL, NULL, NULL, NULL, NULL, '{}', NULL);
insert into colors values ('0f6c2f6e-0001-4000-8000-000000000002', 'bambu-pla-basic', 'Jade White', '#FFFFFF', NULL, 'ofdb', '[]', '["white"]', NULL, NULL, NULL, NULL, NULL, NULL, '[]', NULL, NULL, NULL, NULL, NULL, 0, '{"hex":"ofdb"}');
insert into sizes values ('0f6c2f6e-0001-4000-8000-000000000002', 1.75, 0, 1000.0, NULL, '6975337030135', NULL, NULL, NULL, NULL, '{"barcode":"ofdb"}', NULL);
insert into store_links values ('0f6c2f6e-0001-4000-8000-000000000002', 1.75, 0, 1000.0, 'Bambu Lab Store', 'https://example.test/bambu/jade', NULL, 'ofdb');
insert into store_links values ('0f6c2f6e-0001-4000-8000-000000000002', 1.75, 0, 1000.0, 'Other Shop', 'https://example.test/other/jade', NULL, 'ofdb');
insert into sizes values ('0f6c2f6e-0001-4000-8000-000000000002', 1.75, 1, 1000.0, NULL, NULL, NULL, NULL, NULL, NULL, '{}', NULL);
insert into sizes values ('0f6c2f6e-0001-4000-8000-000000000002', 2.85, 0, 1000.0, NULL, NULL, NULL, NULL, NULL, NULL, '{}', NULL);
insert into colors values ('7a1d0c2e-0002-4000-8000-000000000002', 'bambu-pla-basic', 'Cyan', '#0086D6', NULL, 'openprinttag', '[]', '["blue"]', NULL, NULL, NULL, NULL, NULL, NULL, '[]', NULL, NULL, NULL, NULL, NULL, 0, '{"hex":"openprinttag"}');
insert into colors values ('43928319-ff9d-56d8-8c09-826fa9f8f23e', 'bambu-pla-basic', 'Mint', '#A5DAC2', NULL, 'openprinttag', '[]', '["green"]', NULL, NULL, NULL, NULL, NULL, NULL, '[]', NULL, NULL, NULL, NULL, NULL, 0, '{"hex":"openprinttag"}');
insert into filaments values ('bambu-pla-silk', 'brand-bambu', 'PLA Silk+', 'PLA', 'ofdb', '[1.75]', NULL, 1.32, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 1, '{"density":"ofdb"}', NULL);
insert into colors values ('0f6c2f6e-0001-4000-8000-000000000003', 'bambu-pla-silk', 'Gold', '#E4BD68', NULL, 'ofdb', '[]', '["yellow"]', NULL, NULL, NULL, NULL, NULL, NULL, '["silk"]', NULL, NULL, NULL, NULL, NULL, 0, '{"hex":"ofdb","traits":"ofdb"}');
insert into sizes values ('0f6c2f6e-0001-4000-8000-000000000003', 1.75, 0, 1000.0, NULL, NULL, NULL, NULL, NULL, NULL, '{}', NULL);
insert into colors values ('0f6c2f6e-0001-4000-8000-000000000004', 'bambu-pla-silk', 'Blue Purple', '#2850E0', NULL, 'ofdb', '["#2850E0","#8E3FC8"]', '["blue","purple"]', NULL, NULL, NULL, NULL, NULL, NULL, '["coextruded","silk"]', NULL, NULL, NULL, NULL, NULL, 1, '{"hex":"ofdb","hexes":"ofdb","traits":"ofdb"}');
insert into filaments values ('2b918e7f-a640-583d-a88a-1f3c4d01dd2d', '35548d60-534c-589c-b1fc-77fbde19daf2', 'PLA', 'PLA', 'filamentcolors', '[]', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 0, '{}', NULL);
insert into colors values ('348f8e56-321a-525a-bfd2-a7939099d900', '2b918e7f-a640-583d-a88a-1f3c4d01dd2d', 'Sky Blue', '#7EC8E3', NULL, 'filamentcolors', '[]', '["blue"]', NULL, NULL, NULL, NULL, NULL, NULL, '[]', '#7EC8E3', 3.1, NULL, NULL, 'https://filamentcolors.xyz/swatch/103/', 0, '{"hex":"filamentcolors","measured":"filamentcolors"}');
insert into filaments values ('d21a7b92-1449-50cd-a5a5-6765c1c91bc9', 'dec1d3b8-8039-58f8-b26d-fd2737915d32', 'PLA', 'PLA', 'openprinttag', '[]', NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 50.0, 8.0, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 0, '{"drying":"openprinttag"}', NULL);
insert into colors values ('8332fb5a-5b94-5556-8d54-8d80180d4eeb', 'd21a7b92-1449-50cd-a5a5-6765c1c91bc9', 'PolyTerra Charcoal', '#333333', NULL, 'openprinttag', '[]', '["gray"]', NULL, NULL, NULL, NULL, 'RAL 7021', NULL, '[]', NULL, NULL, NULL, NULL, NULL, 0, '{"hex":"openprinttag","ral":"openprinttag"}');
insert into filaments values ('prusa-petg', 'brand-prusa', 'PETG', 'PETG', 'ofdb', '[1.75]', NULL, 1.28, 230.0, 250.0, 70.0, 90.0, NULL, NULL, 65.0, 4.0, 0.0, 50.0, NULL, NULL, 200.0, NULL, 0.25, NULL, NULL, 'https://example.test/maker/prusament-petg-tds.pdf', NULL, 0, '{"bed":"ofdb","data_sheet_url":"maker","datasheet":"maker","density":"maker","drying":"maker","fan":"maker","min_nozzle":"maker","nozzle":"maker","print_speed":"maker"}', NULL);
insert into measurements values ('prusa-petg', 0, 'tensile_strength', 'XY', 50.0, 1.5, 'MPa', 'ISO 527', 'maker');
insert into measurements values ('prusa-petg', 1, 'heat_deflection_045', NULL, 74.0, NULL, '°C', 'ISO 75 0.45 MPa', 'maker');
insert into measurements values ('prusa-petg', 2, 'vicat_softening', NULL, 85.0, NULL, '°C', 'ISO 306', 'ofdb');
insert into measurements values ('prusa-petg', 3, 'melt_flow_rate', NULL, 20.0, NULL, 'g/10 min', 'ISO 1133', 'ofdb');
insert into colors values ('0f6c2f6e-0001-4000-8000-000000000005', 'prusa-petg', 'Prusa Orange', '#FF6A13', NULL, 'ofdb', '[]', '["orange"]', NULL, NULL, NULL, NULL, NULL, '1585 C', '[]', '#FF6A10', NULL, NULL, NULL, 'https://filamentcolors.xyz/swatch/104/', 0, '{"hex":"ofdb","measured":"filamentcolors","pantone":"filamentcolors"}');
insert into color_aliases values ('868521e4-3d15-525d-87eb-dcc86fc4c9ce', '0f6c2f6e-0001-4000-8000-000000000005', 'openprinttag', NULL);
insert into sizes values ('0f6c2f6e-0001-4000-8000-000000000005', 1.75, 0, 1000.0, 193.0, NULL, NULL, NULL, NULL, NULL, '{"empty_spool_weight":"ofdb"}', NULL);
