defmodule LinkShortener.Store do
  @moduledoc """
  Link storage on Mnesia, the database built into Erlang/OTP.

  Two tables:

    * `:link` — `{:link, id, url, created_at}`, a `:set` keyed by the short code,
      with a secondary index on `url` so the same long URL always maps to the
      same code;
    * `:link_hits` — `{:link_hits, id, count}`, kept apart so that counting a
      redirect is a single `dirty_update_counter/3` (an atomic increment with no
      transaction and no read of the link row).

  Writes (creating links) go through `:mnesia.transaction/1`, so code-collision
  checks and URL de-duplication are race-free. Reads on the redirect path use
  `dirty_read/2`: no locks and no transaction, just an ETS lookup on the local
  replica. That split — careful writes, cheap reads — is what makes the redirect
  path fast.

  Storage type is `:disc_copies` (ETS in RAM, plus a transaction log and periodic
  table dumps in the Mnesia directory, so data survives restarts) or `:ram_copies`
  (tests).
  """

  require Logger

  @table :link
  @hits :link_hits
  @max_attempts 8

  @type storage :: :disc_copies | :ram_copies

  # ---------------------------------------------------------------- setup

  @doc """
  Start Mnesia on this node and make sure both tables exist.

  Options:

    * `storage` — `:disc_copies` (default) or `:ram_copies`;
    * `dir` — the Mnesia directory, required for `:disc_copies`;
    * `join` — the name of a node already running the store. Instead of
      creating tables, this node joins that node's Mnesia cluster and adds its
      own replica of both tables. Only for a *fresh* node (an empty `dir`): a
      node that already has its own disc schema cannot merge into another.
  """
  @spec start(keyword()) :: :ok | {:error, term()}
  def start(opts) do
    storage = Keyword.get(opts, :storage, :disc_copies)
    join = Keyword.get(opts, :join)

    if storage == :disc_copies do
      dir = opts |> Keyword.fetch!(:dir) |> Path.expand()
      File.mkdir_p!(dir)
      # Must be set before Mnesia starts; it is read once at startup.
      Application.put_env(:mnesia, :dir, String.to_charlist(dir))
      # A joining node starts with a RAM schema and converts it after joining.
      unless join, do: :ok = ensure_schema()
    end

    :ok = ensure_started()

    if join do
      join_cluster(join, storage)
    else
      :ok = ensure_table(@table, storage, attributes: [:id, :url, :created_at], index: [:url])
      :ok = ensure_table(@hits, storage, attributes: [:id, :count])
      :mnesia.wait_for_tables([@table, @hits], 10_000)
    end
  end

  # A disc schema has to be created while Mnesia is stopped.
  defp ensure_schema do
    _ = :mnesia.stop()

    case :mnesia.create_schema([node()]) do
      :ok -> :ok
      {:error, {_, {:already_exists, _}}} -> :ok
    end
  end

  defp ensure_started do
    case :mnesia.start() do
      :ok -> :ok
      {:error, reason} -> raise "mnesia failed to start: #{inspect(reason)}"
    end
  end

  defp ensure_table(name, storage, opts) do
    case :mnesia.create_table(name, [{storage, [node()]}, {:type, :set} | opts]) do
      {:atomic, :ok} -> :ok
      {:aborted, {:already_exists, ^name}} -> :ok
    end
  end

  # Joining: tell Mnesia about the other node (it then copies the cluster's
  # schema to us), make our schema copy durable if we want disc tables, then
  # ask for a local replica of each table. From then on every committed write
  # is applied on all replicas, and dirty reads here are served locally.
  defp join_cluster(other, storage) do
    with {:ok, [_ | _]} <- :mnesia.change_config(:extra_db_nodes, [other]),
         :ok <- schema_storage(storage),
         :ok <- add_copy(@table, storage),
         :ok <- add_copy(@hits, storage) do
      :mnesia.wait_for_tables([@table, @hits], 10_000)
    else
      {:ok, []} -> {:error, {:unreachable, other}}
      {:error, _} = err -> err
    end
  end

  defp schema_storage(:ram_copies), do: :ok

  defp schema_storage(:disc_copies) do
    case :mnesia.change_table_copy_type(:schema, node(), :disc_copies) do
      {:atomic, :ok} -> :ok
      {:aborted, {:already_exists, :schema, _, :disc_copies}} -> :ok
      {:aborted, reason} -> {:error, reason}
    end
  end

  defp add_copy(table, storage) do
    case :mnesia.add_table_copy(table, node(), storage) do
      {:atomic, :ok} -> :ok
      {:aborted, {:already_exists, _, _}} -> :ok
      {:aborted, reason} -> {:error, reason}
    end
  end

  # ---------------------------------------------------------------- writes

  @doc """
  Store `url` (already validated) and return its code.

  Without an alias, a URL that is already stored returns its existing code
  (`:existing`); otherwise a fresh random code is generated (`:created`). With
  `alias: code` the given code is used, or `{:error, :alias_taken}`.
  """
  @spec create(String.t(), keyword()) ::
          {:ok, String.t(), :created | :existing} | {:error, :alias_taken | term()}
  def create(url, opts \\ []) do
    alias_code = Keyword.get(opts, :alias)
    now = System.system_time(:second)

    fun = fn ->
      if alias_code, do: insert_alias(alias_code, url, now), else: insert_dedup(url, now)
    end

    case :mnesia.transaction(fun) do
      {:atomic, {:ok, _code, :created} = ok} ->
        # A commit only *queues* the log write (disk_log in async mode): if the
        # VM dies in the next moment the link is gone, though the client was
        # told 201. sync_log/0 waits for the log to be written and fsynced.
        # One fsync per new link is cheap; redirects never pay it.
        :ok = sync_log()
        ok

      {:atomic, {:ok, _code, :existing} = ok} ->
        ok

      {:aborted, :alias_taken} ->
        {:error, :alias_taken}

      {:aborted, reason} ->
        {:error, reason}
    end
  end

  defp insert_alias(code, url, now) do
    case :mnesia.read(@table, code, :write) do
      [] -> write(code, url, now)
      [_] -> :mnesia.abort(:alias_taken)
    end
  end

  # index_read takes a read lock on the whole table. Two concurrent creates of
  # the same new URL both hold it, then both need a write lock: Mnesia restarts
  # one of them, and on the retry it finds the other's row. So a URL is stored
  # at most once without any extra locking here.
  defp insert_dedup(url, now) do
    case :mnesia.index_read(@table, url, :url) do
      [{@table, code, ^url, _} | _] -> {:ok, code, :existing}
      [] -> insert_random(url, now, @max_attempts)
    end
  end

  defp insert_random(_url, _now, 0), do: :mnesia.abort(:no_free_code)

  defp insert_random(url, now, attempts) do
    code = LinkShortener.ID.generate()

    case :mnesia.read(@table, code, :write) do
      [] -> write(code, url, now)
      [_] -> insert_random(url, now, attempts - 1)
    end
  end

  defp write(code, url, now) do
    :ok = :mnesia.write({@table, code, url, now})
    {:ok, code, :created}
  end

  # sync_log/0 only makes sense with a disc schema; on RAM-only nodes it is a no-op.
  defp sync_log do
    if :mnesia.table_info(:schema, :storage_type) == :disc_copies,
      do: :mnesia.sync_log(),
      else: :ok
  end

  @doc "Delete a link and its counter."
  @spec delete(String.t()) :: :ok
  def delete(code) do
    {:atomic, :ok} =
      :mnesia.transaction(fn ->
        :mnesia.delete({@table, code})
        :mnesia.delete({@hits, code})
      end)

    :ok
  end

  # ---------------------------------------------------------------- reads

  @doc "The redirect path: one lock-free read of the local replica."
  @spec lookup(String.t()) :: {:ok, String.t()} | :error
  def lookup(code) do
    case :mnesia.dirty_read(@table, code) do
      [{@table, ^code, url, _}] -> {:ok, url}
      [] -> :error
    end
  end

  @doc "Count one redirect. Atomic, creates the counter on first use."
  @spec hit(String.t()) :: non_neg_integer()
  def hit(code), do: :mnesia.dirty_update_counter(@hits, code, 1)

  @spec stats(String.t()) :: {:ok, map()} | :error
  def stats(code) do
    case :mnesia.dirty_read(@table, code) do
      [{@table, ^code, url, created_at}] ->
        hits =
          case :mnesia.dirty_read(@hits, code) do
            [{@hits, ^code, n}] -> n
            [] -> 0
          end

        {:ok, %{id: code, url: url, created_at: created_at, hits: hits}}

      [] ->
        :error
    end
  end

  @spec count() :: non_neg_integer()
  def count, do: :mnesia.table_info(@table, :size)

  @doc "Remove every link (tests and benchmarks)."
  @spec clear() :: :ok
  def clear do
    {:atomic, :ok} = :mnesia.clear_table(@table)
    {:atomic, :ok} = :mnesia.clear_table(@hits)
    :ok
  end
end
