import Config

# Tests run against RAM tables on a random free port; the persistence and
# replication tests start their own peer nodes with disc tables.
config :link_shortener,
  port: 0,
  base_url: "http://sho.rt",
  storage: :ram_copies

config :logger, level: :warning
