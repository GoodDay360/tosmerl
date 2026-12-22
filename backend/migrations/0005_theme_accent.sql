-- Allow the system-following theme mode and add a selectable accent color.
ALTER TABLE users DROP CONSTRAINT users_theme_chk;
ALTER TABLE users
    ADD CONSTRAINT users_theme_chk CHECK (
        theme IN ('latte', 'frappe', 'macchiato', 'mocha', 'system')
    );

ALTER TABLE users
    ADD COLUMN accent text NOT NULL DEFAULT 'mauve';

ALTER TABLE users
    ADD CONSTRAINT users_accent_chk CHECK (
        accent IN (
            'rosewater', 'flamingo', 'pink', 'mauve', 'red', 'peach',
            'yellow', 'green', 'teal', 'sky', 'blue', 'lavender'
        )
    );
