-- Added as a second migration, the way the course does it, so the runner has
-- to handle a schema that already holds data.
CREATE TABLE users (
  username            varchar     PRIMARY KEY,
  hashed_password     varchar     NOT NULL,
  full_name           varchar     NOT NULL,
  email               varchar     NOT NULL,
  password_changed_at timestamptz NOT NULL DEFAULT '0001-01-01 00:00:00Z',
  created_at          timestamptz NOT NULL DEFAULT now()
);

-- Emails are compared case-insensitively.
CREATE UNIQUE INDEX users_email_key ON users (lower(email));

ALTER TABLE accounts ADD CONSTRAINT accounts_owner_fkey
  FOREIGN KEY (owner) REFERENCES users (username);

-- A user has at most one account per currency.
ALTER TABLE accounts ADD CONSTRAINT accounts_owner_currency_key
  UNIQUE (owner, currency);
