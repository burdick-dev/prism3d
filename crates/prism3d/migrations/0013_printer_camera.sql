-- A printer's camera, as a person enters it: an RTSP or HTTP address that may carry the camera's
-- user name and password. Like the API key, it is never sent back to the browser.

alter table printers add column camera_url text;
