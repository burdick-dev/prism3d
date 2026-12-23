alter table discover_settings
    add column default_provider text
    check (default_provider in ('searxng', 'brave', 'tavily', 'serper'));
