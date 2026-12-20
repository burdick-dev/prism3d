-- A model choice belongs to the connection it was chosen on (ADR 0027). Removing the connection,
-- or moving it to another address, removes the choices on it, rather than keeping them for the
-- same provider to return. Choices made before named the provider by kind and address, so they
-- are cleared. A shipped migration is never edited.

truncate table ai_model_choices;

alter table ai_model_choices
    drop constraint ai_model_choices_address,
    drop column kind,
    drop column address,
    drop column shared,
    add column provider_id uuid not null references ai_providers (id) on delete cascade;

create index ai_model_choices_provider on ai_model_choices (provider_id);
