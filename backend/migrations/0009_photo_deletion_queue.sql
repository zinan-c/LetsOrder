ALTER TABLE photos
ADD COLUMN deleted_at TEXT;

CREATE INDEX idx_photos_deleted_at ON photos(deleted_at);
