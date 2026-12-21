CREATE TABLE install_hours (
  install_id TEXT NOT NULL,
  hour INTEGER NOT NULL,
  n INTEGER NOT NULL,
  PRIMARY KEY (install_id, hour)
);
