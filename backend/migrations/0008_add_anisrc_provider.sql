-- Anime-only external embed provider with explicit SUB/DUB URL suffixes.
INSERT INTO providers (id, name, enabled, priority, rights_source)
VALUES ('anisrc', 'AniSrc', true, 11, 'Operator-designated third-party embed API (https://anisrc.ru/docs)')
ON CONFLICT (id) DO NOTHING;
