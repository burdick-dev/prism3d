-- Publish the saved address and its source identity, not the credential or settings revision.
create view home_assistant_source as
select url, source_id from home_assistant_connection;
