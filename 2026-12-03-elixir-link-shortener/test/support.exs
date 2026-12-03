defmodule LinkShortener.TestPeer do
  @moduledoc "Start a separate BEAM node (OTP's :peer) with this project's code loaded."

  def start(opts \\ %{}) do
    paths = Enum.flat_map(:code.get_path(), &[~c"-pa", &1])

    {:ok, pid, node} =
      :peer.start_link(
        Map.merge(
          %{connection: :standard_io, args: [~c"-setcookie", ~c"shortener_test" | paths]},
          opts
        )
      )

    {pid, node}
  end

  def call(pid, m, f, a), do: :peer.call(pid, m, f, a, 30_000)

  def tmp_dir(name) do
    dir = Path.join(System.tmp_dir!(), "shortener-#{name}-#{System.unique_integer([:positive])}")
    File.rm_rf!(dir)
    dir
  end
end

defmodule LinkShortener.TestHTTP do
  @moduledoc "A raw TCP HTTP client, so tests see exactly what goes on the wire."

  def port, do: LinkShortener.HTTP.Server.port()

  def connect do
    {:ok, s} = :gen_tcp.connect(~c"127.0.0.1", port(), [:binary, active: false, packet: :raw])
    s
  end

  @doc "Send raw bytes on a fresh connection and read until the server closes it."
  def raw(bytes) do
    s = connect()
    :ok = :gen_tcp.send(s, bytes)
    read_all(s, "")
  end

  def read_all(s, acc) do
    case :gen_tcp.recv(s, 0, 5_000) do
      {:ok, data} -> read_all(s, acc <> data)
      {:error, :closed} -> acc
    end
  end

  @doc "Read exactly one response off a socket (Content-Length framing)."
  def read_response(s, buf \\ "") do
    case parse(buf) do
      {:ok, resp, rest} ->
        {resp, rest}

      :more ->
        {:ok, data} = :gen_tcp.recv(s, 0, 5_000)
        read_response(s, buf <> data)
    end
  end

  def parse(buf, opts \\ []) do
    case :binary.split(buf, "\r\n\r\n") do
      [head, rest] ->
        [status_line | lines] = String.split(head, "\r\n")
        ["HTTP/1.1", code | _] = String.split(status_line, " ")

        headers =
          for l <- lines, into: %{} do
            [k, v] = String.split(l, ": ", parts: 2)
            {String.downcase(k), v}
          end

        len = String.to_integer(headers["content-length"] || "0")
        len = if opts[:head], do: 0, else: len

        if byte_size(rest) >= len do
          <<body::binary-size(len), rest::binary>> = rest
          {:ok, %{status: String.to_integer(code), headers: headers, body: body}, rest}
        else
          :more
        end

      [_] ->
        :more
    end
  end

  def request(method, path, headers \\ [], body \\ "") do
    s = connect()
    req = build(method, path, [{"connection", "close"} | headers], body)
    :ok = :gen_tcp.send(s, req)
    {:ok, resp, _} = parse(read_all(s, ""), head: method == "HEAD")
    resp
  end

  def build(method, path, headers, body) do
    hs = [{"host", "localhost"} | headers]

    hs =
      if body != "", do: hs ++ [{"content-length", Integer.to_string(byte_size(body))}], else: hs

    [
      method,
      " ",
      path,
      " HTTP/1.1\r\n",
      Enum.map(hs, fn {k, v} -> [k, ": ", v, "\r\n"] end),
      "\r\n",
      body
    ]
  end
end
