defmodule LinkShortener.Application do
  @moduledoc false
  use Application

  @impl true
  def start(_type, _args) do
    env = Application.get_all_env(:link_shortener)

    port = env_int("PORT", env[:port])

    base_url =
      System.get_env("BASE_URL") ||
        if(System.get_env("PORT"), do: "http://localhost:#{port}", else: env[:base_url])

    dir = System.get_env("MNESIA_DIR") || env[:mnesia_dir]
    Application.put_env(:link_shortener, :base_url, base_url)

    # JOIN=other@host replicates the tables from a running node (see Store).
    join = if j = System.get_env("JOIN"), do: String.to_atom(j)
    :ok = LinkShortener.Store.start(storage: env[:storage], dir: dir, join: join)

    children = [
      {LinkShortener.HTTP.Server,
       port: port, acceptors: env[:acceptors] || 16, handler: &LinkShortener.Router.handle/1}
    ]

    Supervisor.start_link(children, strategy: :one_for_one, name: LinkShortener.Supervisor)
  end

  @impl true
  def stop(_state) do
    # Flush the transaction log so a clean shutdown never needs log replay.
    :mnesia.stop()
    :ok
  end

  defp env_int(name, default) do
    case System.get_env(name) do
      nil -> default
      v -> String.to_integer(v)
    end
  end
end
