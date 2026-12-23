-- Installed runtime provider catalog (one row) synced from the remote
-- providers.json document by an admin. Provider-owned editable settings remain
-- in the providers table and are never overwritten by a sync.
CREATE TABLE provider_catalog (
    id          boolean     PRIMARY KEY DEFAULT true,
    version     text        NOT NULL,
    providers   jsonb       NOT NULL DEFAULT '{}'::jsonb,
    source_url  text        NULL,
    synced_at   timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT provider_catalog_singleton_chk CHECK (id = true),
    CONSTRAINT provider_catalog_version_chk CHECK (
        version = btrim(version) AND char_length(version) BETWEEN 1 AND 64
    ),
    CONSTRAINT provider_catalog_providers_chk CHECK (jsonb_typeof(providers) = 'object'),
    CONSTRAINT provider_catalog_source_url_chk CHECK (
        source_url IS NULL OR char_length(source_url) <= 2048
    )
);

CREATE TRIGGER provider_catalog_set_updated_at
BEFORE UPDATE ON provider_catalog
FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- Providers removed by an admin stay removed across catalog syncs.
CREATE TABLE provider_catalog_tombstones (
    provider_id text        PRIMARY KEY,
    deleted_at  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT provider_catalog_tombstones_id_chk CHECK (
        provider_id = btrim(provider_id) AND char_length(provider_id) BETWEEN 1 AND 64
    )
);
