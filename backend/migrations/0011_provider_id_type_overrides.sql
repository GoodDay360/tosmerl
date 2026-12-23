-- Per-provider external ID type overrides edited from the admin dashboard.
-- Applied on top of the installed provider catalog and cleared whenever the
-- admin syncs a new provider catalog.
CREATE TABLE provider_id_type_overrides (
    provider_id text        PRIMARY KEY REFERENCES providers(id) ON DELETE CASCADE,
    overrides   jsonb       NOT NULL DEFAULT '{}'::jsonb,
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT provider_id_type_overrides_object_chk CHECK (jsonb_typeof(overrides) = 'object')
);

CREATE TRIGGER provider_id_type_overrides_set_updated_at
BEFORE UPDATE ON provider_id_type_overrides
FOR EACH ROW EXECUTE FUNCTION set_updated_at();
