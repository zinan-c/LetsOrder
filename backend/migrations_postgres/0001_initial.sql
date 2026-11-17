-- PostgreSQL baseline for new CloudBase environments. UUIDs remain TEXT to
-- preserve the existing API and data migration format.
CREATE TABLE users (
    id TEXT PRIMARY KEY,
    username TEXT NOT NULL UNIQUE,
    display_name TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('admin', 'user')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE gatherings (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    description TEXT,
    invite_code TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL CHECK (status IN ('draft', 'active', 'locked', 'archived')),
    is_locked BOOLEAN NOT NULL DEFAULT false,
    starts_at TIMESTAMPTZ,
    expires_at TIMESTAMPTZ NOT NULL,
    locked_at TIMESTAMPTZ,
    archived_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE participants (
    id TEXT PRIMARY KEY,
    gathering_id TEXT NOT NULL REFERENCES gatherings(id),
    user_id TEXT REFERENCES users(id),
    display_name TEXT NOT NULL,
    role TEXT NOT NULL CHECK (role IN ('host', 'participant')),
    access_token_hash TEXT NOT NULL,
    last_menu_activity_at TIMESTAMPTZ,
    joined_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_participants_gathering_id ON participants(gathering_id);
CREATE INDEX idx_participants_user_id ON participants(user_id);
CREATE UNIQUE INDEX idx_participants_gathering_user ON participants(gathering_id, user_id) WHERE user_id IS NOT NULL;

CREATE TABLE menu_items (
    id TEXT PRIMARY KEY,
    gathering_id TEXT NOT NULL REFERENCES gatherings(id),
    created_by TEXT NOT NULL REFERENCES participants(id),
    updated_by TEXT REFERENCES participants(id),
    name TEXT NOT NULL,
    category TEXT,
    quantity BIGINT NOT NULL DEFAULT 1 CHECK (quantity > 0),
    unit TEXT,
    owner_name TEXT,
    reference_url TEXT,
    note TEXT,
    status TEXT NOT NULL CHECK (status IN ('planned', 'prepared', 'done', 'cancelled')),
    revision BIGINT NOT NULL DEFAULT 1,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_menu_items_gathering_id ON menu_items(gathering_id);

CREATE TABLE menu_item_ratings (
    id TEXT PRIMARY KEY,
    menu_item_id TEXT NOT NULL REFERENCES menu_items(id),
    participant_id TEXT NOT NULL REFERENCES participants(id),
    rating BIGINT NOT NULL CHECK (rating BETWEEN 1 AND 5),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE(menu_item_id, participant_id)
);
CREATE INDEX idx_menu_item_ratings_menu_item_id ON menu_item_ratings(menu_item_id);

CREATE TABLE photos (
    id TEXT PRIMARY KEY,
    gathering_id TEXT NOT NULL REFERENCES gatherings(id),
    uploaded_by TEXT NOT NULL REFERENCES participants(id),
    file_url TEXT NOT NULL,
    thumbnail_url TEXT,
    caption TEXT,
    taken_at TIMESTAMPTZ,
    deleted_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_photos_gathering_id ON photos(gathering_id);
CREATE INDEX idx_photos_deleted_at ON photos(deleted_at);

CREATE TABLE activity_logs (
    id TEXT PRIMARY KEY,
    gathering_id TEXT NOT NULL REFERENCES gatherings(id),
    actor_id TEXT REFERENCES participants(id),
    actor_name TEXT,
    action TEXT NOT NULL,
    target_type TEXT NOT NULL,
    target_id TEXT,
    detail TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX idx_activity_logs_gathering_id ON activity_logs(gathering_id);

CREATE TABLE auth_sessions (
    token TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ
);
CREATE INDEX idx_auth_sessions_user_id ON auth_sessions(user_id);

CREATE TABLE websocket_tickets (
    ticket TEXT PRIMARY KEY,
    user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    expires_at TIMESTAMPTZ NOT NULL
);
CREATE INDEX idx_websocket_tickets_expires_at ON websocket_tickets(expires_at);
