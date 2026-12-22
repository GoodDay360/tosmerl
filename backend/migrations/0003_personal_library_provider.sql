-- Built-in personal library provider: admin-mapped direct HTML5 media URLs.
-- Starts disabled like the other mapping providers until an admin attests rights.
INSERT INTO providers (id, name, enabled, priority, rights_source)
VALUES ('personal_library', 'Personal Library', false, 50, NULL)
ON CONFLICT (id) DO NOTHING;
