-- Publish the canonical address, not the credential, for place climate binding saves.
create view home_assistant_source as
select url from home_assistant_connection;
