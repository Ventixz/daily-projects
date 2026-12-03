defmodule Mix.Tasks.Shortener.Bench do
  @shortdoc "Load-test the redirect path over real TCP connections"
  @moduledoc """
  Starts the shortener on a random port with RAM tables, creates some links,
  then opens `--connections` keep-alive connections that each send
  `--requests` redirect requests one after another, timing every one.

      mix shortener.bench
      mix shortener.bench --connections 100 --requests 5000 --links 1000

  The client runs in the same VM as the server, so the numbers are a rough
  upper bound for one machine, not a production measurement.
  """

  use Mix.Task

  @switches [connections: :integer, requests: :integer, links: :integer]

  @impl true
  def run(argv) do
    {opts, _, _} = OptionParser.parse(argv, strict: @switches)
    conns = opts[:connections] || 50
    per_conn = opts[:requests] || 2_000
    n_links = opts[:links] || 1_000

    Application.put_env(:link_shortener, :storage, :ram_copies)
    Application.put_env(:link_shortener, :port, 0)
    Logger.configure(level: :warning)
    Mix.Task.run("app.start")

    alias LinkShortener.Store
    Store.clear()

    codes =
      for i <- 1..n_links do
        {:ok, code, :created} = Store.create("https://example.com/page/#{i}")
        code
      end
      |> List.to_tuple()

    port = LinkShortener.HTTP.Server.port()

    Mix.shell().info(
      "#{conns} connections × #{per_conn} requests over #{n_links} links, port #{port}"
    )

    started = System.monotonic_time()

    latencies =
      1..conns
      |> Task.async_stream(fn _ -> worker(port, codes, per_conn) end,
        max_concurrency: conns,
        timeout: :infinity
      )
      |> Enum.flat_map(fn {:ok, l} -> l end)

    elapsed_s =
      System.convert_time_unit(System.monotonic_time() - started, :native, :microsecond) / 1.0e6

    sorted = Enum.sort(latencies)
    total = length(sorted)
    hits = Enum.sum(for i <- 0..(n_links - 1), do: (Store.stats(elem(codes, i)) |> elem(1)).hits)

    Mix.shell().info("""
    requests:    #{total} (all 302: #{hits == total})
    elapsed:     #{Float.round(elapsed_s, 2)} s
    throughput:  #{round(total / elapsed_s)} req/s
    latency p50: #{pct(sorted, 0.50)} µs
    latency p99: #{pct(sorted, 0.99)} µs
    latency max: #{List.last(sorted)} µs
    """)
  end

  defp worker(port, codes, n) do
    {:ok, s} =
      :gen_tcp.connect(~c"127.0.0.1", port, [:binary, active: false, packet: :raw, nodelay: true])

    size = tuple_size(codes)

    lat =
      for _ <- 1..n do
        code = elem(codes, :rand.uniform(size) - 1)
        t0 = System.monotonic_time()
        :ok = :gen_tcp.send(s, ["GET /", code, " HTTP/1.1\r\nhost: bench\r\n\r\n"])
        read_302(s, "")
        System.convert_time_unit(System.monotonic_time() - t0, :native, :microsecond)
      end

    :gen_tcp.close(s)
    lat
  end

  # Responses are small; read until the full headers + Content-Length body arrived.
  defp read_302(s, buf) do
    with [head, body] <- :binary.split(buf, "\r\n\r\n"),
         "HTTP/1.1 302" <> _ <- head,
         [_, len] <- Regex.run(~r/content-length: (\d+)/, head),
         true <- byte_size(body) >= String.to_integer(len) do
      :ok
    else
      "HTTP/1.1 " <> _ ->
        raise "unexpected response: #{buf}"

      _ ->
        {:ok, data} = :gen_tcp.recv(s, 0, 5_000)
        read_302(s, buf <> data)
    end
  end

  defp pct(sorted, p), do: Enum.at(sorted, min(length(sorted) - 1, floor(length(sorted) * p)))
end
