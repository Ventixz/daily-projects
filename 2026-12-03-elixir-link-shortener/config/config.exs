import Config

# Defaults for `mix run --no-halt`. PORT, BASE_URL and MNESIA_DIR override these
# at boot (see LinkShortener.Application).
config :link_shortener,
  port: 4000,
  base_url: "http://localhost:4000",
  storage: :disc_copies,
  mnesia_dir: "priv/mnesia",
  acceptors: 16

config :logger, level: :info

import_config "#{config_env()}.exs"
