-- Money is stored as bigint minor units (cents). Never float.
CREATE TABLE accounts (
  id         bigserial PRIMARY KEY,
  owner      varchar     NOT NULL,
  balance    bigint      NOT NULL CHECK (balance >= 0),
  currency   varchar(3)  NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now()
);

-- One row per balance change. sum(entries.amount) for an account always
-- equals its balance; the tests check that invariant.
CREATE TABLE entries (
  id         bigserial PRIMARY KEY,
  account_id bigint      NOT NULL REFERENCES accounts (id),
  amount     bigint      NOT NULL CHECK (amount <> 0),
  created_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE transfers (
  id              bigserial PRIMARY KEY,
  from_account_id bigint      NOT NULL REFERENCES accounts (id),
  to_account_id   bigint      NOT NULL REFERENCES accounts (id),
  amount          bigint      NOT NULL CHECK (amount > 0),
  created_at      timestamptz NOT NULL DEFAULT now(),
  CHECK (from_account_id <> to_account_id)
);

CREATE INDEX ON accounts (owner);
CREATE INDEX ON entries (account_id);
CREATE INDEX ON transfers (from_account_id);
CREATE INDEX ON transfers (to_account_id);
CREATE INDEX ON transfers (from_account_id, to_account_id);
