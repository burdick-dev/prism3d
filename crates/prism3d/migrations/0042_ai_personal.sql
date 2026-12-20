-- AI connections belong to the profile that made them (ADR 0027): a hosted provider, a key or a
-- subscription is used and seen only by its owner. Only a confirmed local service with no key, such
-- as a household Ollama, belongs to the workshop, with no owner, for every profile to use.
-- Connections saved before were for the whole server and have no owner to give them, so they, the
-- sign-ins started for them and the model choices made from them are cleared. A shipped migration
-- is never edited.

delete from ai_model_choices;
delete from ai_chatgpt_sign_ins;
delete from ai_providers;

alter table ai_providers
    add column owner_id uuid references profiles (id) on delete cascade,
    add constraint ai_providers_workshop check (
        (owner_id is null)
        = (kind = 'openai_compatible' and confirmed_host is not null and sealed_key is null)
    );

-- One connection to a provider at one address for each owner, and one for the workshop.
drop index ai_providers_once;
create unique index ai_providers_once on ai_providers (owner_id, kind, address) nulls not distinct;

-- Only the profile that started a sign-in finishes it.
alter table ai_chatgpt_sign_ins
    add column profile_id uuid not null references profiles (id) on delete cascade;

-- A choice names the workshop's provider or the person's own, never one for the other.
alter table ai_model_choices add column shared boolean not null;
