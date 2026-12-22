-- TosMerl initial schema.
-- PostgreSQL 15+ required (UNIQUE ... NULLS NOT DISTINCT).
-- No extensions required: gen_random_uuid() is built in.

-- ---------------------------------------------------------------------------
-- users
-- ---------------------------------------------------------------------------
CREATE TABLE users (
    id                   uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    username             text        NOT NULL,
    role                 text        NOT NULL DEFAULT 'user',
    api_access_enabled   boolean     NOT NULL DEFAULT false,
    locale               text        NOT NULL DEFAULT 'en',
    theme                text        NOT NULL DEFAULT 'mocha',
    password_hash        text        NULL,
    must_change_password boolean     NOT NULL DEFAULT false,
    disabled_at          timestamptz NULL,
    last_login_at        timestamptz NULL,
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT users_username_chk CHECK (
        username = btrim(username)
        AND char_length(username) BETWEEN 3 AND 32
        AND username ~ '^[A-Za-z0-9_.-]{3,32}$'
    ),
    CONSTRAINT users_role_chk CHECK (role IN ('admin', 'user')),
    CONSTRAINT users_locale_chk CHECK (locale IN ('en', 'km')),
    CONSTRAINT users_theme_chk CHECK (
        theme IN ('latte', 'frappe', 'macchiato', 'mocha')
    ),
    CONSTRAINT users_password_hash_chk CHECK (
        password_hash IS NULL
        OR (char_length(password_hash) <= 512 AND password_hash LIKE '$argon2id$%')
    )
);
CREATE UNIQUE INDEX users_username_lower_key ON users (lower(username));
CREATE INDEX users_active_admins_idx
    ON users (id) WHERE role = 'admin' AND disabled_at IS NULL;

-- ---------------------------------------------------------------------------
-- sessions: website sessions and short-lived pre-auth handshake sessions
-- ---------------------------------------------------------------------------
CREATE TABLE sessions (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    kind            text        NOT NULL DEFAULT 'session',
    user_id         uuid        NULL REFERENCES users (id) ON DELETE CASCADE,
    token_hash      bytea       NOT NULL,
    csrf_token      text        NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    last_seen_at    timestamptz NOT NULL DEFAULT now(),
    expires_at      timestamptz NOT NULL,
    revoked_at      timestamptz NULL,
    CONSTRAINT sessions_token_hash_key UNIQUE (token_hash),
    CONSTRAINT sessions_token_hash_len_chk CHECK (octet_length(token_hash) = 32),
    CONSTRAINT sessions_csrf_token_chk CHECK (
        csrf_token = btrim(csrf_token) AND char_length(csrf_token) BETWEEN 16 AND 128
    ),
    CONSTRAINT sessions_kind_chk CHECK (kind IN ('session', 'preauth')),
    CONSTRAINT sessions_kind_user_chk CHECK (
        (kind = 'session' AND user_id IS NOT NULL)
        OR (kind = 'preauth' AND user_id IS NULL)
    ),
    CONSTRAINT sessions_expiry_chk CHECK (expires_at > created_at)
);
CREATE INDEX sessions_user_idx ON sessions (user_id, expires_at);
CREATE INDEX sessions_expiry_idx ON sessions (expires_at);

-- ---------------------------------------------------------------------------
-- titles: durable identity + nullable Simkl display metadata
-- ---------------------------------------------------------------------------
CREATE TABLE titles (
    id                  uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    type                text        NOT NULL,
    simkl_id            bigint      NOT NULL,
    title               text        NULL,
    overview            text        NULL,
    poster_url          text        NULL,
    fanart_url          text        NULL,
    release_year        smallint    NULL,
    release_date        date        NULL,
    runtime_minutes     integer     NULL,
    genres              jsonb       NOT NULL DEFAULT '[]'::jsonb,
    rating              double precision NULL,
    status              text        NULL,
    seasons             jsonb       NOT NULL DEFAULT '[]'::jsonb,
    watch_links         jsonb       NOT NULL DEFAULT '[]'::jsonb,
    imdb_id             text        NULL,
    tmdb_id             text        NULL,
    anilist_id          text        NULL,
    mal_id              text        NULL,
    tvdb_id             text        NULL,
    anidb_id            text        NULL,
    simkl_url           text        NULL,
    metadata_fetched_at timestamptz NULL,
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT titles_type_chk CHECK (type IN ('movie', 'tv', 'anime')),
    CONSTRAINT titles_simkl_id_chk CHECK (simkl_id > 0),
    CONSTRAINT titles_release_year_chk CHECK (
        release_year IS NULL OR release_year BETWEEN 1800 AND 2200
    ),
    CONSTRAINT titles_runtime_chk CHECK (runtime_minutes IS NULL OR runtime_minutes >= 0),
    CONSTRAINT titles_rating_chk CHECK (
        rating IS NULL OR (rating >= 0 AND rating <= 10)
    ),
    CONSTRAINT titles_genres_array_chk CHECK (jsonb_typeof(genres) = 'array'),
    CONSTRAINT titles_seasons_array_chk CHECK (jsonb_typeof(seasons) = 'array'),
    CONSTRAINT titles_watch_links_array_chk CHECK (jsonb_typeof(watch_links) = 'array')
);
CREATE UNIQUE INDEX titles_type_simkl_id_key ON titles (type, simkl_id);
CREATE INDEX titles_tmdb_idx ON titles (tmdb_id) WHERE tmdb_id IS NOT NULL;
CREATE INDEX titles_anilist_idx ON titles (anilist_id) WHERE anilist_id IS NOT NULL;
CREATE INDEX titles_imdb_idx ON titles (imdb_id) WHERE imdb_id IS NOT NULL;

-- ---------------------------------------------------------------------------
-- providers (adapter registry supplies static capabilities/origins)
-- ---------------------------------------------------------------------------
CREATE TABLE providers (
    id            text        PRIMARY KEY,
    name          text        NOT NULL,
    enabled       boolean     NOT NULL DEFAULT false,
    priority      integer     NOT NULL DEFAULT 100,
    rights_source text        NULL,
    rights_url    text        NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    updated_at    timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT providers_id_chk CHECK (
        id = btrim(id) AND char_length(id) BETWEEN 1 AND 64
    ),
    CONSTRAINT providers_name_chk CHECK (
        name = btrim(name) AND char_length(name) BETWEEN 1 AND 100
    ),
    CONSTRAINT providers_priority_chk CHECK (priority >= 0),
    CONSTRAINT providers_rights_source_chk CHECK (
        rights_source IS NULL
        OR (rights_source = btrim(rights_source)
            AND char_length(rights_source) BETWEEN 3 AND 1024)
    ),
    CONSTRAINT providers_rights_url_chk CHECK (
        rights_url IS NULL OR char_length(rights_url) <= 2048
    )
);
CREATE INDEX providers_enabled_priority_idx ON providers (enabled, priority, id);

-- ---------------------------------------------------------------------------
-- provider_mappings (explicit admin mappings; frameXTV resolves from title IDs)
-- ---------------------------------------------------------------------------
CREATE TABLE provider_mappings (
    id             uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    provider_id    text        NOT NULL REFERENCES providers (id) ON DELETE RESTRICT,
    title_id       uuid        NOT NULL REFERENCES titles (id) ON DELETE RESTRICT,
    season_number  integer     NULL,
    episode_number integer     NULL,
    video_id       text        NOT NULL,
    url            text        NULL,
    source_type    text        NOT NULL DEFAULT 'direct',
    rights_source  text        NOT NULL,
    rights_url     text        NULL,
    label          text        NULL,
    is_trailer     boolean     NOT NULL DEFAULT false,
    enabled        boolean     NOT NULL DEFAULT true,
    created_at     timestamptz NOT NULL DEFAULT now(),
    updated_at     timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT provider_mappings_slot_chk CHECK (
        (season_number IS NULL) = (episode_number IS NULL)
    ),
    CONSTRAINT provider_mappings_season_chk CHECK (
        season_number IS NULL OR season_number BETWEEN 0 AND 9999
    ),
    CONSTRAINT provider_mappings_episode_chk CHECK (
        episode_number IS NULL OR episode_number BETWEEN 1 AND 99999
    ),
    CONSTRAINT provider_mappings_video_id_chk CHECK (
        video_id = btrim(video_id) AND char_length(video_id) BETWEEN 1 AND 256
    ),
    CONSTRAINT provider_mappings_url_chk CHECK (
        url IS NULL OR char_length(url) <= 2048
    ),
    CONSTRAINT provider_mappings_source_type_chk CHECK (
        source_type IN ('direct', 'torrent')
    ),
    CONSTRAINT provider_mappings_rights_source_chk CHECK (
        rights_source = btrim(rights_source)
        AND char_length(rights_source) BETWEEN 3 AND 1024
    ),
    CONSTRAINT provider_mappings_rights_url_chk CHECK (
        rights_url IS NULL OR char_length(rights_url) <= 2048
    ),
    CONSTRAINT provider_mappings_label_chk CHECK (
        label IS NULL OR (label = btrim(label) AND char_length(label) BETWEEN 1 AND 100)
    )
);
-- source_type='torrent' is accepted by the schema for the disabled future
-- interface; service/adapter code rejects it in this build.
CREATE UNIQUE INDEX provider_mappings_unique_key
    ON provider_mappings (provider_id, title_id, season_number, episode_number, video_id, is_trailer)
    NULLS NOT DISTINCT;
CREATE INDEX provider_mappings_title_idx ON provider_mappings (title_id, enabled);
CREATE INDEX provider_mappings_provider_idx ON provider_mappings (provider_id);

-- ---------------------------------------------------------------------------
-- provider_title_blocks (rights/takedown block for derived providers)
-- ---------------------------------------------------------------------------
CREATE TABLE provider_title_blocks (
    provider_id text        NOT NULL REFERENCES providers (id) ON DELETE CASCADE,
    title_id    uuid        NOT NULL REFERENCES titles (id) ON DELETE CASCADE,
    reason      text        NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (provider_id, title_id),
    CONSTRAINT provider_title_blocks_reason_chk CHECK (
        reason = btrim(reason) AND char_length(reason) BETWEEN 3 AND 1024
    )
);
CREATE INDEX provider_title_blocks_title_idx ON provider_title_blocks (title_id);

-- ---------------------------------------------------------------------------
-- favorites
-- ---------------------------------------------------------------------------
CREATE TABLE favorites (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id    uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    title_id   uuid        NOT NULL REFERENCES titles (id) ON DELETE RESTRICT,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT favorites_user_title_key UNIQUE (user_id, title_id),
    CONSTRAINT favorites_id_user_key UNIQUE (id, user_id)
);
CREATE INDEX favorites_user_updated_idx ON favorites (user_id, updated_at, id);
CREATE INDEX favorites_title_idx ON favorites (title_id);

-- ---------------------------------------------------------------------------
-- favorite_categories
-- ---------------------------------------------------------------------------
CREATE TABLE favorite_categories (
    id         uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id    uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name       text        NOT NULL,
    is_default boolean     NOT NULL DEFAULT false,
    sort_order integer     NOT NULL DEFAULT 0,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT favorite_categories_name_chk CHECK (
        name = btrim(name) AND char_length(name) BETWEEN 1 AND 50
    ),
    CONSTRAINT favorite_categories_sort_order_chk CHECK (
        sort_order BETWEEN 0 AND 100000
    ),
    CONSTRAINT favorite_categories_id_user_key UNIQUE (id, user_id)
);
CREATE UNIQUE INDEX favorite_categories_user_name_ci_key
    ON favorite_categories (user_id, lower(name));
CREATE UNIQUE INDEX favorite_categories_one_default_key
    ON favorite_categories (user_id) WHERE is_default;
CREATE INDEX favorite_categories_user_sort_idx
    ON favorite_categories (user_id, sort_order, created_at, id);

-- ---------------------------------------------------------------------------
-- favorite_category_items
-- ---------------------------------------------------------------------------
CREATE TABLE favorite_category_items (
    id          uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    favorite_id uuid        NOT NULL,
    category_id uuid        NOT NULL,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT favorite_category_items_pair_key UNIQUE (favorite_id, category_id),
    CONSTRAINT favorite_category_items_favorite_fk
        FOREIGN KEY (favorite_id, user_id)
        REFERENCES favorites (id, user_id) ON DELETE CASCADE,
    CONSTRAINT favorite_category_items_category_fk
        FOREIGN KEY (category_id, user_id)
        REFERENCES favorite_categories (id, user_id) ON DELETE CASCADE
);
CREATE INDEX favorite_category_items_category_idx
    ON favorite_category_items (category_id, favorite_id);
CREATE INDEX favorite_category_items_user_updated_idx
    ON favorite_category_items (user_id, updated_at, id);

-- ---------------------------------------------------------------------------
-- watch_progress (user + title + season + episode, independent of provider)
-- ---------------------------------------------------------------------------
CREATE TABLE watch_progress (
    id                uuid             PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id           uuid             NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    title_id          uuid             NOT NULL REFERENCES titles (id) ON DELETE RESTRICT,
    season            integer          NULL,
    episode           integer          NULL,
    position_seconds  double precision NULL,
    duration_seconds  double precision NULL,
    watched           boolean          NOT NULL DEFAULT false,
    watched_at        timestamptz      NULL,
    last_provider_id  text             NULL,
    client_updated_at timestamptz      NOT NULL,
    created_at        timestamptz      NOT NULL DEFAULT now(),
    updated_at        timestamptz      NOT NULL DEFAULT now(),
    CONSTRAINT watch_progress_slot_chk CHECK ((season IS NULL) = (episode IS NULL)),
    CONSTRAINT watch_progress_season_chk CHECK (
        season IS NULL OR season BETWEEN 0 AND 9999
    ),
    CONSTRAINT watch_progress_episode_chk CHECK (
        episode IS NULL OR episode BETWEEN 1 AND 99999
    ),
    CONSTRAINT watch_progress_position_chk CHECK (
        position_seconds IS NULL OR position_seconds >= 0
    ),
    CONSTRAINT watch_progress_duration_chk CHECK (
        duration_seconds IS NULL OR duration_seconds > 0
    ),
    CONSTRAINT watch_progress_duration_position_chk CHECK (
        duration_seconds IS NULL OR position_seconds IS NOT NULL
    ),
    CONSTRAINT watch_progress_position_not_past_duration_chk CHECK (
        position_seconds IS NULL OR duration_seconds IS NULL
        OR position_seconds <= duration_seconds + 1.0
    ),
    CONSTRAINT watch_progress_watched_state_chk CHECK (
        (watched AND watched_at IS NOT NULL)
        OR (NOT watched AND watched_at IS NULL)
    ),
    CONSTRAINT watch_progress_last_provider_chk CHECK (
        last_provider_id IS NULL
        OR (last_provider_id = btrim(last_provider_id)
            AND char_length(last_provider_id) BETWEEN 1 AND 64)
    )
);
CREATE UNIQUE INDEX watch_progress_user_title_slot_key
    ON watch_progress (user_id, title_id, season, episode) NULLS NOT DISTINCT;
CREATE INDEX watch_progress_user_updated_idx
    ON watch_progress (user_id, updated_at, id);
CREATE INDEX watch_progress_user_watched_idx
    ON watch_progress (user_id, watched, updated_at DESC, id);
CREATE INDEX watch_progress_user_title_idx ON watch_progress (user_id, title_id);

-- ---------------------------------------------------------------------------
-- api_tokens
-- ---------------------------------------------------------------------------
CREATE TABLE api_tokens (
    id              uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id         uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name            text        NOT NULL,
    token_hash      bytea       NOT NULL,
    display_prefix  text        NOT NULL,
    expires_at      timestamptz NOT NULL,
    revoked_at      timestamptz NULL,
    last_used_at    timestamptz NULL,
    request_count   bigint      NOT NULL DEFAULT 0,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT api_tokens_name_chk CHECK (
        name = btrim(name) AND char_length(name) BETWEEN 1 AND 50
    ),
    CONSTRAINT api_tokens_hash_len_chk CHECK (octet_length(token_hash) = 32),
    CONSTRAINT api_tokens_hash_key UNIQUE (token_hash),
    CONSTRAINT api_tokens_prefix_chk CHECK (
        display_prefix = btrim(display_prefix)
        AND char_length(display_prefix) BETWEEN 1 AND 16
    ),
    CONSTRAINT api_tokens_expiry_chk CHECK (expires_at > created_at),
    CONSTRAINT api_tokens_request_count_chk CHECK (request_count >= 0)
);
CREATE INDEX api_tokens_user_idx ON api_tokens (user_id, created_at DESC);
CREATE INDEX api_tokens_active_user_idx
    ON api_tokens (user_id) WHERE revoked_at IS NULL;
CREATE INDEX api_tokens_expiry_idx ON api_tokens (expires_at);

-- ---------------------------------------------------------------------------
-- api_token_scopes
-- ---------------------------------------------------------------------------
CREATE TABLE api_token_scopes (
    token_id uuid NOT NULL REFERENCES api_tokens (id) ON DELETE CASCADE,
    scope    text NOT NULL,
    PRIMARY KEY (token_id, scope),
    CONSTRAINT api_token_scopes_scope_chk CHECK (
        scope IN (
            'profile:read',
            'favorites:read', 'favorites:write',
            'categories:read', 'categories:write',
            'progress:read', 'progress:write'
        )
    )
);
CREATE INDEX api_token_scopes_scope_idx ON api_token_scopes (scope);

-- ---------------------------------------------------------------------------
-- idempotency_keys
-- ---------------------------------------------------------------------------
CREATE TABLE idempotency_keys (
    id                  uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id             uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    api_token_id        uuid        NOT NULL REFERENCES api_tokens (id) ON DELETE CASCADE,
    idempotency_key     text        NOT NULL,
    method              text        NOT NULL DEFAULT 'POST',
    request_path        text        NOT NULL,
    request_fingerprint bytea       NOT NULL,
    state               text        NOT NULL DEFAULT 'pending',
    response_status     smallint    NULL,
    response_body       jsonb       NULL,
    created_at          timestamptz NOT NULL DEFAULT now(),
    completed_at        timestamptz NULL,
    expires_at          timestamptz NOT NULL,
    CONSTRAINT idempotency_keys_key_chk CHECK (
        idempotency_key = btrim(idempotency_key)
        AND char_length(idempotency_key) BETWEEN 1 AND 128
    ),
    CONSTRAINT idempotency_keys_method_chk CHECK (method = 'POST'),
    CONSTRAINT idempotency_keys_fingerprint_len_chk CHECK (
        octet_length(request_fingerprint) = 32
    ),
    CONSTRAINT idempotency_keys_state_chk CHECK (state IN ('pending', 'completed')),
    CONSTRAINT idempotency_keys_response_chk CHECK (
        (state = 'pending'
            AND response_status IS NULL
            AND response_body IS NULL
            AND completed_at IS NULL)
        OR
        (state = 'completed'
            AND response_status IS NOT NULL
            AND response_body IS NOT NULL
            AND completed_at IS NOT NULL)
    ),
    CONSTRAINT idempotency_keys_expiry_chk CHECK (expires_at > created_at),
    CONSTRAINT idempotency_keys_scope_key
        UNIQUE (user_id, method, request_path, idempotency_key)
);
CREATE INDEX idempotency_keys_expiry_idx ON idempotency_keys (expires_at);
CREATE INDEX idempotency_keys_user_idx ON idempotency_keys (user_id, created_at DESC);

-- ---------------------------------------------------------------------------
-- sync_tombstones
-- ---------------------------------------------------------------------------
CREATE TABLE sync_tombstones (
    id          bigserial   PRIMARY KEY,
    user_id     uuid        NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    entity_type text        NOT NULL,
    entity_id   uuid        NOT NULL,
    entity_key  text        NOT NULL,
    deleted_at  timestamptz NOT NULL DEFAULT clock_timestamp(),
    payload     jsonb       NOT NULL DEFAULT '{}'::jsonb,
    CONSTRAINT sync_tombstones_entity_type_chk CHECK (
        entity_type IN (
            'favorite', 'favorite_category',
            'favorite_category_item', 'watch_progress'
        )
    ),
    CONSTRAINT sync_tombstones_entity_key_chk CHECK (
        entity_key = btrim(entity_key) AND char_length(entity_key) BETWEEN 1 AND 256
    ),
    CONSTRAINT sync_tombstones_identity_key
        UNIQUE (user_id, entity_type, entity_key),
    CONSTRAINT sync_tombstones_payload_object_chk CHECK (
        jsonb_typeof(payload) = 'object'
    )
);
CREATE INDEX sync_tombstones_user_deleted_idx
    ON sync_tombstones (user_id, deleted_at, id);
CREATE INDEX sync_tombstones_type_user_deleted_idx
    ON sync_tombstones (entity_type, user_id, deleted_at);

-- ---------------------------------------------------------------------------
-- simkl_cache
-- ---------------------------------------------------------------------------
CREATE TABLE simkl_cache (
    cache_key        text        PRIMARY KEY,
    endpoint         text        NOT NULL,
    user_id          uuid        NULL REFERENCES users (id) ON DELETE CASCADE,
    subject_type     text        NULL,
    subject_simkl_id bigint      NULL,
    payload          jsonb       NULL,
    is_negative      boolean     NOT NULL DEFAULT false,
    payload_version  smallint    NOT NULL DEFAULT 1,
    fetched_at       timestamptz NOT NULL DEFAULT now(),
    fresh_until      timestamptz NOT NULL,
    stale_until      timestamptz NOT NULL,
    last_accessed_at timestamptz NOT NULL DEFAULT now(),
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT simkl_cache_key_chk CHECK (
        cache_key = btrim(cache_key) AND char_length(cache_key) BETWEEN 1 AND 1024
    ),
    CONSTRAINT simkl_cache_endpoint_chk CHECK (
        endpoint = btrim(endpoint) AND char_length(endpoint) BETWEEN 1 AND 512
    ),
    CONSTRAINT simkl_cache_subject_pair_chk CHECK (
        (subject_type IS NULL) = (subject_simkl_id IS NULL)
    ),
    CONSTRAINT simkl_cache_subject_type_chk CHECK (
        subject_type IS NULL OR subject_type IN ('movie', 'tv', 'anime')
    ),
    CONSTRAINT simkl_cache_subject_id_chk CHECK (
        subject_simkl_id IS NULL OR subject_simkl_id > 0
    ),
    CONSTRAINT simkl_cache_payload_chk CHECK (
        (is_negative AND payload IS NULL)
        OR (NOT is_negative AND payload IS NOT NULL)
    ),
    CONSTRAINT simkl_cache_version_chk CHECK (payload_version > 0),
    CONSTRAINT simkl_cache_fresh_chk CHECK (fresh_until >= fetched_at),
    CONSTRAINT simkl_cache_stale_chk CHECK (stale_until >= fresh_until)
);
CREATE INDEX simkl_cache_fresh_idx ON simkl_cache (fresh_until);
CREATE INDEX simkl_cache_stale_idx ON simkl_cache (stale_until);
CREATE INDEX simkl_cache_last_accessed_idx ON simkl_cache (last_accessed_at);
CREATE INDEX simkl_cache_subject_idx
    ON simkl_cache (subject_type, subject_simkl_id)
    WHERE subject_simkl_id IS NOT NULL;
CREATE INDEX simkl_cache_user_idx
    ON simkl_cache (user_id) WHERE user_id IS NOT NULL;

-- ---------------------------------------------------------------------------
-- audit_logs
-- ---------------------------------------------------------------------------
CREATE TABLE audit_logs (
    id             bigserial   PRIMARY KEY,
    actor_type     text        NOT NULL,
    actor_user_id  uuid        NULL REFERENCES users (id) ON DELETE SET NULL,
    actor_label    text        NOT NULL,
    action         text        NOT NULL,
    target_type    text        NULL,
    target_user_id uuid        NULL REFERENCES users (id) ON DELETE SET NULL,
    target_label   text        NULL,
    target_id      text        NULL,
    metadata       jsonb       NOT NULL DEFAULT '{}'::jsonb,
    ip             inet        NULL,
    created_at     timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT audit_logs_actor_type_chk CHECK (actor_type IN ('user', 'cli', 'system')),
    CONSTRAINT audit_logs_action_chk CHECK (
        action = btrim(action) AND char_length(action) BETWEEN 1 AND 128
    ),
    CONSTRAINT audit_logs_actor_label_chk CHECK (
        actor_label = btrim(actor_label) AND char_length(actor_label) BETWEEN 1 AND 128
    ),
    CONSTRAINT audit_logs_target_label_chk CHECK (
        target_label IS NULL
        OR (target_label = btrim(target_label)
            AND char_length(target_label) BETWEEN 1 AND 128)
    ),
    CONSTRAINT audit_logs_target_id_chk CHECK (
        target_id IS NULL OR char_length(target_id) <= 128
    ),
    CONSTRAINT audit_logs_metadata_object_chk CHECK (
        jsonb_typeof(metadata) = 'object'
    )
);
CREATE INDEX audit_logs_created_idx ON audit_logs (created_at DESC, id DESC);
CREATE INDEX audit_logs_actor_idx ON audit_logs (actor_user_id, created_at DESC);
CREATE INDEX audit_logs_target_user_idx ON audit_logs (target_user_id, created_at DESC);
CREATE INDEX audit_logs_action_idx ON audit_logs (action, created_at DESC);

-- ===========================================================================
-- Functions and triggers
-- ===========================================================================

CREATE OR REPLACE FUNCTION set_updated_at() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    -- Monotonic per row and independent of client timestamps.
    NEW.updated_at := GREATEST(
        clock_timestamp(),
        COALESCE(OLD.updated_at, '-infinity'::timestamptz) + interval '1 microsecond'
    );
    RETURN NEW;
END;
$$;

CREATE TRIGGER users_set_updated_at
BEFORE UPDATE ON users FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER titles_set_updated_at
BEFORE UPDATE ON titles FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER providers_set_updated_at
BEFORE UPDATE ON providers FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER provider_mappings_set_updated_at
BEFORE UPDATE ON provider_mappings FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER provider_title_blocks_set_updated_at
BEFORE UPDATE ON provider_title_blocks FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER favorites_set_updated_at
BEFORE UPDATE ON favorites FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER favorite_categories_set_updated_at
BEFORE UPDATE ON favorite_categories FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER favorite_category_items_set_updated_at
BEFORE UPDATE ON favorite_category_items FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER watch_progress_set_updated_at
BEFORE UPDATE ON watch_progress FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER api_tokens_set_updated_at
BEFORE UPDATE ON api_tokens FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER simkl_cache_set_updated_at
BEFORE UPDATE ON simkl_cache FOR EACH ROW EXECUTE FUNCTION set_updated_at();

-- Every user, including admins, gets exactly one Default category.
CREATE OR REPLACE FUNCTION create_default_favorite_category() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO favorite_categories (user_id, name, is_default, sort_order)
    VALUES (NEW.id, 'Default', true, 0);
    RETURN NULL;
END;
$$;
CREATE TRIGGER users_create_default_category
AFTER INSERT ON users
FOR EACH ROW EXECUTE FUNCTION create_default_favorite_category();

-- Default is immutable and cannot be deleted while its user exists.
CREATE OR REPLACE FUNCTION guard_default_favorite_category() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.is_default AND EXISTS (SELECT 1 FROM users WHERE id = OLD.user_id) THEN
            RAISE EXCEPTION 'CATEGORY_DEFAULT_IMMUTABLE'
                USING ERRCODE = 'check_violation';
        END IF;
        RETURN OLD;
    END IF;

    IF NEW.is_default IS DISTINCT FROM OLD.is_default
       OR NEW.user_id IS DISTINCT FROM OLD.user_id
       OR (OLD.is_default AND (
            NEW.name IS DISTINCT FROM OLD.name
            OR NEW.sort_order IS DISTINCT FROM OLD.sort_order
       )) THEN
        RAISE EXCEPTION 'CATEGORY_DEFAULT_IMMUTABLE'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER favorite_categories_guard_default
BEFORE UPDATE OR DELETE ON favorite_categories
FOR EACH ROW EXECUTE FUNCTION guard_default_favorite_category();

-- Maximum 100 active categories per user, including Default.
CREATE OR REPLACE FUNCTION enforce_favorite_category_limit() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    category_count integer;
BEGIN
    PERFORM 1 FROM users WHERE id = NEW.user_id FOR UPDATE;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'USER_NOT_FOUND' USING ERRCODE = 'foreign_key_violation';
    END IF;

    SELECT count(*) INTO category_count
    FROM favorite_categories
    WHERE user_id = NEW.user_id;
    IF category_count >= 100 THEN
        RAISE EXCEPTION 'CATEGORY_LIMIT_REACHED'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER favorite_categories_enforce_limit
BEFORE INSERT ON favorite_categories
FOR EACH ROW EXECUTE FUNCTION enforce_favorite_category_limit();

-- Last active admin cannot be deleted, demoted, or disabled.
CREATE OR REPLACE FUNCTION protect_last_active_admin() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    remaining integer;
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.role = 'admin' AND OLD.disabled_at IS NULL THEN
            PERFORM pg_advisory_xact_lock(hashtextextended('tosmerl:last_active_admin', 0));
            SELECT count(*) INTO remaining
            FROM users
            WHERE id <> OLD.id AND role = 'admin' AND disabled_at IS NULL;
            IF remaining = 0 THEN
                RAISE EXCEPTION 'LAST_ACTIVE_ADMIN'
                    USING ERRCODE = 'check_violation';
            END IF;
        END IF;
        RETURN OLD;
    END IF;

    IF OLD.role = 'admin' AND OLD.disabled_at IS NULL
       AND (NEW.role <> 'admin' OR NEW.disabled_at IS NOT NULL) THEN
        PERFORM pg_advisory_xact_lock(hashtextextended('tosmerl:last_active_admin', 0));
        SELECT count(*) INTO remaining
        FROM users
        WHERE id <> OLD.id AND role = 'admin' AND disabled_at IS NULL;
        IF remaining = 0 THEN
            RAISE EXCEPTION 'LAST_ACTIVE_ADMIN'
                USING ERRCODE = 'check_violation';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER users_protect_last_active_admin
BEFORE UPDATE OR DELETE ON users
FOR EACH ROW EXECUTE FUNCTION protect_last_active_admin();

-- Maximum 5 active (unrevoked, unexpired) API tokens per user.
CREATE OR REPLACE FUNCTION enforce_api_token_active_limit() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    active_count integer;
    new_is_active boolean := NEW.revoked_at IS NULL AND NEW.expires_at > now();
BEGIN
    IF NOT new_is_active THEN
        RETURN NEW;
    END IF;

    PERFORM 1 FROM users WHERE id = NEW.user_id FOR UPDATE;
    SELECT count(*) INTO active_count
    FROM api_tokens
    WHERE user_id = NEW.user_id
      AND revoked_at IS NULL
      AND expires_at > now()
      AND id <> NEW.id;
    IF active_count >= 5 THEN
        RAISE EXCEPTION 'TOKEN_LIMIT_REACHED'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER api_tokens_enforce_active_limit
BEFORE INSERT OR UPDATE OF revoked_at, expires_at, user_id ON api_tokens
FOR EACH ROW EXECUTE FUNCTION enforce_api_token_active_limit();

-- frameXTV is a derived provider and must carry a rights_source while enabled.
CREATE OR REPLACE FUNCTION validate_provider_rights_source() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.id = 'framextv' AND NEW.enabled
       AND (NEW.rights_source IS NULL OR char_length(btrim(NEW.rights_source)) < 3) THEN
        RAISE EXCEPTION 'PROVIDER_RIGHTS_SOURCE_REQUIRED'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END;
$$;
CREATE TRIGGER providers_validate_rights_source
BEFORE INSERT OR UPDATE ON providers
FOR EACH ROW EXECUTE FUNCTION validate_provider_rights_source();

-- Deletes become durable tombstones; skip when the owner row is already gone.
CREATE OR REPLACE FUNCTION record_sync_tombstone() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    tombstone_type text;
    tombstone_key text;
    tombstone_payload jsonb;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM users WHERE id = OLD.user_id) THEN
        RETURN OLD;
    END IF;

    CASE TG_TABLE_NAME
        WHEN 'favorites' THEN
            tombstone_type := 'favorite';
            tombstone_key := OLD.title_id::text;
            tombstone_payload := jsonb_build_object('title_id', OLD.title_id);
        WHEN 'favorite_categories' THEN
            tombstone_type := 'favorite_category';
            tombstone_key := OLD.id::text;
            tombstone_payload := jsonb_build_object(
                'name', OLD.name, 'is_default', OLD.is_default
            );
        WHEN 'favorite_category_items' THEN
            tombstone_type := 'favorite_category_item';
            tombstone_key := OLD.favorite_id::text || ':' || OLD.category_id::text;
            tombstone_payload := jsonb_build_object(
                'favorite_id', OLD.favorite_id, 'category_id', OLD.category_id
            );
        WHEN 'watch_progress' THEN
            tombstone_type := 'watch_progress';
            tombstone_key := OLD.id::text;
            tombstone_payload := jsonb_build_object(
                'title_id', OLD.title_id,
                'season', OLD.season,
                'episode', OLD.episode
            );
        ELSE
            RAISE EXCEPTION 'UNKNOWN_TOMBSTONE_TABLE: %', TG_TABLE_NAME;
    END CASE;

    INSERT INTO sync_tombstones (user_id, entity_type, entity_id, entity_key, deleted_at, payload)
    VALUES (OLD.user_id, tombstone_type, OLD.id, tombstone_key, clock_timestamp(), tombstone_payload)
    ON CONFLICT (user_id, entity_type, entity_key) DO UPDATE
        SET entity_id = EXCLUDED.entity_id,
            deleted_at = EXCLUDED.deleted_at,
            payload = EXCLUDED.payload;
    RETURN OLD;
END;
$$;
CREATE TRIGGER favorites_record_tombstone
AFTER DELETE ON favorites
FOR EACH ROW EXECUTE FUNCTION record_sync_tombstone();
CREATE TRIGGER favorite_categories_record_tombstone
AFTER DELETE ON favorite_categories
FOR EACH ROW EXECUTE FUNCTION record_sync_tombstone();
CREATE TRIGGER favorite_category_items_record_tombstone
AFTER DELETE ON favorite_category_items
FOR EACH ROW EXECUTE FUNCTION record_sync_tombstone();
CREATE TRIGGER watch_progress_record_tombstone
AFTER DELETE ON watch_progress
FOR EACH ROW EXECUTE FUNCTION record_sync_tombstone();

-- Re-adding an active entity removes its old tombstone for the same natural key.
CREATE OR REPLACE FUNCTION clear_favorite_tombstone() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM sync_tombstones
    WHERE user_id = NEW.user_id
      AND entity_type = 'favorite'
      AND entity_key = NEW.title_id::text;
    RETURN NEW;
END;
$$;
CREATE TRIGGER favorites_clear_tombstone
AFTER INSERT ON favorites
FOR EACH ROW EXECUTE FUNCTION clear_favorite_tombstone();

CREATE OR REPLACE FUNCTION clear_favorite_category_item_tombstone() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM sync_tombstones
    WHERE user_id = NEW.user_id
      AND entity_type = 'favorite_category_item'
      AND entity_key = NEW.favorite_id::text || ':' || NEW.category_id::text;
    RETURN NEW;
END;
$$;
CREATE TRIGGER favorite_category_items_clear_tombstone
AFTER INSERT ON favorite_category_items
FOR EACH ROW EXECUTE FUNCTION clear_favorite_category_item_tombstone();

-- Category membership changes make GET /favorites?updated_since see the favorite.
CREATE OR REPLACE FUNCTION touch_favorite_updated_at() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        UPDATE favorites SET updated_at = clock_timestamp() WHERE id = OLD.favorite_id;
        RETURN OLD;
    END IF;
    UPDATE favorites SET updated_at = clock_timestamp() WHERE id = NEW.favorite_id;
    RETURN NEW;
END;
$$;
CREATE TRIGGER favorite_category_items_touch_favorite
AFTER INSERT OR UPDATE OR DELETE ON favorite_category_items
FOR EACH ROW EXECUTE FUNCTION touch_favorite_updated_at();
