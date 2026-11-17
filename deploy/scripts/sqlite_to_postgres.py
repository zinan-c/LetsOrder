#!/usr/bin/env python3
"""Export a fully migrated LetsOrder SQLite DB as PostgreSQL INSERT statements.

Usage: python3 deploy/scripts/sqlite_to_postgres.py old.db > import.sql
       psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f import.sql

The target PostgreSQL database must have the M2 schema and no business rows.
Photo binaries must be copied separately to the private upload mount.
"""

import sqlite3
import sys
from pathlib import Path


TABLES = {
    "users": ("id", "username", "display_name", "password_hash", "role", "created_at", "updated_at"),
    "gatherings": ("id", "title", "description", "invite_code", "status", "is_locked", "starts_at", "expires_at", "locked_at", "archived_at", "created_at", "updated_at"),
    "participants": ("id", "gathering_id", "user_id", "display_name", "role", "access_token_hash", "last_menu_activity_at", "joined_at", "created_at", "updated_at"),
    "menu_items": ("id", "gathering_id", "created_by", "updated_by", "name", "category", "quantity", "unit", "owner_name", "reference_url", "note", "status", "revision", "created_at", "updated_at"),
    "menu_item_ratings": ("id", "menu_item_id", "participant_id", "rating", "created_at", "updated_at"),
    "photos": ("id", "gathering_id", "uploaded_by", "file_url", "thumbnail_url", "caption", "taken_at", "deleted_at", "created_at", "updated_at"),
    "activity_logs": ("id", "gathering_id", "actor_id", "action", "target_type", "target_id", "detail", "created_at"),
    "auth_sessions": ("token", "user_id", "created_at", "expires_at"),
    "websocket_tickets": ("ticket", "user_id", "expires_at"),
}


def literal(value: object, boolean: bool = False) -> str:
    if value is None:
        return "NULL"
    if boolean:
        return "TRUE" if value else "FALSE"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, str):
        if "\x00" in value:
            raise ValueError("PostgreSQL text cannot contain NUL")
        return "'" + value.replace("'", "''") + "'"
    raise ValueError(f"unsupported SQLite value type: {type(value).__name__}")


def export(path: Path) -> None:
    if not path.is_file():
        raise SystemExit(f"SQLite source does not exist: {path}")
    db = sqlite3.connect(f"file:{path.resolve()}?mode=ro", uri=True)
    db.row_factory = sqlite3.Row
    for table, columns in TABLES.items():
        actual = {row[1] for row in db.execute(f"PRAGMA table_info({table})")}
        missing = set(columns) - actual
        if missing:
            raise SystemExit(f"{table} lacks columns {sorted(missing)}; apply all legacy SQLite migrations first")

    print("BEGIN;")
    print("SET LOCAL TIME ZONE 'UTC';")
    for table, columns in TABLES.items():
        print(f"DO $$ BEGIN IF EXISTS (SELECT 1 FROM {table} LIMIT 1) THEN RAISE EXCEPTION 'target {table} is not empty'; END IF; END $$;")
        names = ", ".join(columns)
        for row in db.execute(f"SELECT {names} FROM {table}"):
            values = ", ".join(literal(row[name], table == "gatherings" and name == "is_locked") for name in columns)
            print(f"INSERT INTO {table} ({names}) VALUES ({values});")
    print("COMMIT;")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: sqlite_to_postgres.py SOURCE_SQLITE_DB")
    export(Path(sys.argv[1]))
