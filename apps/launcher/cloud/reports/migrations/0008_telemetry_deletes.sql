-- A delete's mark for telemetry (src/telemetry-store.js). One row per install ID with the time its delete finished:
-- a telemetry batch whose request started at or before that time is refused, so no row of a batch in flight when the
-- delete answered can land after it. `deleting` is 1 while a delete runs (every batch is refused meanwhile), so the only
-- thing that can leave rows behind is a delete that answered 204. A later batch, from a new install ID or the same one
-- after the player opts back in, has a later received_at and is stored as before.
CREATE TABLE telemetry_deletes (
  install_id TEXT PRIMARY KEY,
  deleted_at INTEGER NOT NULL,     -- epoch ms of the last delete's answer; received_at at or before it is refused
  deleting INTEGER NOT NULL        -- 1 while that delete runs, 0 once it has answered
);
