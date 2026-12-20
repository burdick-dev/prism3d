-- xAI joins the native AI providers (ADR 0027): reached at its own address with a key, connected once.
alter table ai_providers
    drop constraint ai_providers_kind_check,
    add constraint ai_providers_kind_check
        check (kind in ('anthropic', 'openai', 'gemini', 'xai', 'openai_compatible'));

alter table ai_model_choices
    drop constraint ai_model_choices_kind_check,
    add constraint ai_model_choices_kind_check
        check (kind in ('anthropic', 'openai', 'gemini', 'xai', 'openai_compatible'));
