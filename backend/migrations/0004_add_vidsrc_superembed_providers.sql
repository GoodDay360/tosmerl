-- Additional built-in embed providers, enabled by default after frameXTV.
-- frameXTV stays the default (priority 10); VidSrc and SuperEmbed follow.
INSERT INTO providers (id, name, enabled, priority, rights_source)
VALUES
    ('vidsrc', 'VidSrc', true, 15, 'Operator-designated third-party embed API (https://vidsrc.to/#api)'),
    ('superembed', 'SuperEmbed', true, 16, 'Operator-designated third-party embed API (https://www.superembed.stream/)')
ON CONFLICT (id) DO NOTHING;
