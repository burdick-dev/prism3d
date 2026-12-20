ALTER TABLE printers
    ADD COLUMN connection_revision uuid NOT NULL DEFAULT gen_random_uuid(),
    ADD COLUMN developer_mode text NOT NULL DEFAULT 'unverified',
    ADD COLUMN bambu_manual boolean NOT NULL DEFAULT false;

ALTER TABLE printers ADD CONSTRAINT bambu_developer_mode CHECK (
    developer_mode IN ('on', 'off', 'unverified')
    AND (NOT bambu_manual OR (protocol = 'bambu' AND developer_mode = 'unverified'))
);
