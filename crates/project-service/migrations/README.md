# Project migrations

The project service applies these migrations before it listens, with history in
`_project_migrations`. It does not require the printer or filament migrations.
`discover_settings` owns each profile’s search provider, encrypted credential
and custom communities. It does not store queries or search results.
