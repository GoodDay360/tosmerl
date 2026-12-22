-- Optional per-provider hostname override (normalized https origin) editable
-- from the admin Providers page.
ALTER TABLE providers ADD COLUMN base_url text NULL;

ALTER TABLE providers
    ADD CONSTRAINT providers_base_url_chk CHECK (
        base_url IS NULL
        OR (
            base_url = btrim(base_url)
            AND char_length(base_url) BETWEEN 8 AND 255
            AND base_url LIKE 'https://%'
        )
    );
