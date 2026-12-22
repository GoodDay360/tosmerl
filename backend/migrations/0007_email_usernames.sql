-- Allow email addresses as login identifiers (legacy usernames remain valid).
ALTER TABLE users DROP CONSTRAINT users_username_chk;
ALTER TABLE users
    ADD CONSTRAINT users_username_chk CHECK (
        username = btrim(username)
        AND char_length(username) BETWEEN 3 AND 254
        AND (
            username ~ '^[A-Za-z0-9_.-]{3,32}$'
            OR username ~ '^[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+$'
        )
    );
