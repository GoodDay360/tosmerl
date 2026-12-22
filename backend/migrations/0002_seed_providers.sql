-- Built-in provider seeds. Adapter registry supplies capabilities/origins/types.
-- frameXTV is the operator-designated default general provider; YouTube, Vimeo,
-- and Internet Archive start disabled until an admin reviews rights and enables.
INSERT INTO providers (id, name, enabled, priority, rights_source)
VALUES
    ('framextv', 'frameXTV', true, 10, 'Operator-designated third-party embed API (https://framextv.app/api)'),
    ('youtube', 'YouTube', false, 20, NULL),
    ('vimeo', 'Vimeo', false, 30, NULL),
    ('internet_archive', 'Internet Archive', false, 40, NULL)
ON CONFLICT (id) DO NOTHING;
