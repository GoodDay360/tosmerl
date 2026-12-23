-- Separate default provider per media type. Resolution uses the configured
-- default when it is available, otherwise it falls back to priority order.
CREATE TABLE provider_type_defaults (
    media_type text PRIMARY KEY CHECK (media_type IN ('movie', 'tv', 'anime')),
    provider_id text NOT NULL REFERENCES providers(id) ON DELETE RESTRICT,
    updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE TRIGGER provider_type_defaults_set_updated_at
BEFORE UPDATE ON provider_type_defaults
FOR EACH ROW EXECUTE FUNCTION set_updated_at();

INSERT INTO provider_type_defaults (media_type, provider_id)
VALUES
    ('movie', 'framextv'),
    ('tv', 'framextv'),
    ('anime', 'framextv')
ON CONFLICT (media_type) DO NOTHING;
