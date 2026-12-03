defmodule LinkShortener.HTTP.Server do
  @moduledoc """
  A small HTTP/1.1 server on `:gen_tcp`, written for this project instead of
  Phoenix/Cowboy (no dependencies can be fetched in the build environment).

  Structure, the same shape as Ranch (Cowboy's acceptor library):

    * this GenServer opens the listening socket and owns it;
    * `acceptors` processes each sit in `:gen_tcp.accept/1` on that one socket
      (the kernel hands each new connection to one of them);
    * every accepted connection is handed to a fresh process running
      `LinkShortener.HTTP.Conn.serve/2`, so one slow client never holds up others.

  The socket is opened with `packet: :http_bin`, which makes the Erlang VM's
  built-in HTTP parser (`erlang:decode_packet/3`) split the request line and
  headers for us.
  """

  use GenServer
  require Logger

  alias LinkShortener.HTTP.Conn

  def start_link(opts), do: GenServer.start_link(__MODULE__, opts, name: __MODULE__)

  @doc "The port actually bound (useful when started with port 0)."
  @spec port() :: :inet.port_number()
  def port, do: :persistent_term.get({__MODULE__, :port})

  @impl true
  def init(opts) do
    Process.flag(:trap_exit, true)
    handler = Keyword.fetch!(opts, :handler)
    port = Keyword.get(opts, :port, 4000)
    acceptors = Keyword.get(opts, :acceptors, 16)

    listen_opts = [
      :binary,
      packet: :http_bin,
      # Hard cap on one request/header line. Past it the VM reports :emsgsize
      # *and closes the socket*, so no error response is possible; Conn
      # therefore enforces its own, smaller limits (with 414/431) below this.
      packet_size: 65_536,
      active: false,
      reuseaddr: true,
      nodelay: true,
      backlog: 1024
    ]

    case :gen_tcp.listen(port, listen_opts) do
      {:ok, lsock} ->
        {:ok, bound} = :inet.port(lsock)
        :persistent_term.put({__MODULE__, :port}, bound)
        Logger.info("listening on port #{bound}")
        pids = for _ <- 1..acceptors, do: spawn_acceptor(lsock, handler)
        {:ok, %{lsock: lsock, handler: handler, acceptors: MapSet.new(pids)}}

      {:error, reason} ->
        {:stop, {:listen_failed, port, reason}}
    end
  end

  defp spawn_acceptor(lsock, handler) do
    spawn_link(fn -> accept_loop(lsock, handler) end)
  end

  defp accept_loop(lsock, handler) do
    case :gen_tcp.accept(lsock) do
      {:ok, sock} ->
        pid = spawn(fn -> receive(do: (:go -> Conn.serve(sock, handler))) end)

        case :gen_tcp.controlling_process(sock, pid) do
          :ok -> send(pid, :go)
          {:error, _} -> :gen_tcp.close(sock) && Process.exit(pid, :kill)
        end

        accept_loop(lsock, handler)

      {:error, :closed} ->
        exit(:normal)

      {:error, reason} ->
        # e.g. :emfile under fd exhaustion: back off instead of spinning.
        Logger.warning("accept failed: #{inspect(reason)}")
        Process.sleep(50)
        accept_loop(lsock, handler)
    end
  end

  # Keep the pool full if an acceptor ever dies.
  @impl true
  def handle_info({:EXIT, pid, reason}, %{acceptors: accs} = state) do
    if MapSet.member?(accs, pid) do
      if reason != :normal, do: Logger.error("acceptor crashed: #{inspect(reason)}")
      new = spawn_acceptor(state.lsock, state.handler)
      {:noreply, %{state | acceptors: accs |> MapSet.delete(pid) |> MapSet.put(new)}}
    else
      {:noreply, state}
    end
  end

  @impl true
  def terminate(_reason, %{lsock: lsock}) do
    :gen_tcp.close(lsock)
    :persistent_term.erase({__MODULE__, :port})
    :ok
  end
end
