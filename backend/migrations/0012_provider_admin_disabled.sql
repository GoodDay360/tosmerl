-- Track providers explicitly disabled by an admin so catalog syncs do not
-- re-enable them automatically.
ALTER TABLE providers
    ADD COLUMN admin_disabled boolean NOT NULL DEFAULT false;
