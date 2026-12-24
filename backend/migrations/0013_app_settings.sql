-- Instance-wide settings toggled from the admin dashboard. Missing rows fall
-- back to the application defaults.
CREATE TABLE app_settings (
    key        text        PRIMARY KEY,
    value      jsonb       NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT app_settings_key_chk CHECK (
        key = btrim(key) AND char_length(key) BETWEEN 1 AND 128
    )
);

CREATE TRIGGER app_settings_set_updated_at
BEFORE UPDATE ON app_settings
FOR EACH ROW EXECUTE FUNCTION set_updated_at();
