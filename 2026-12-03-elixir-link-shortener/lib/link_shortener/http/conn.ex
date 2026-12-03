defmodule LinkShortener.HTTP.Conn do
  @moduledoc """
  One TCP connection: read requests, call the handler, write responses, repeat
  while the connection is kept alive.

  Limits: 8 KiB request target (414) and 8 KiB per header value (431), 64
  headers, any line over 64 KiB drops the connection (the VM parser's cap),
  16 KiB bodies (`Content-Length` only; chunked request bodies get 411), 10 s to
  receive a request once it starts, 15 s idle between keep-alive requests.
  """

  require Logger
  alias LinkShortener.HTTP.Request

  @max_line 8192
  @max_headers 64
  @max_body 16 * 1024
  @idle_timeout 15_000
  @request_timeout 10_000

  @type response :: {pos_integer(), [{String.t(), String.t()}], iodata()}

  @spec serve(:gen_tcp.socket(), (Request.t() -> response())) :: :ok
  def serve(sock, handler) do
    peer =
      case :inet.peername(sock) do
        {:ok, {ip, _port}} -> ip
        _ -> nil
      end

    loop(sock, handler, peer)
  end

  defp loop(sock, handler, peer) do
    case read_request(sock, peer) do
      {:ok, req} ->
        keep_alive = keep_alive?(req)
        {status, headers, body} = safe_call(handler, req)
        # HEAD gets the headers GET would get, Content-Length included, no body.
        len = IO.iodata_length(body)
        body = if req.method == "HEAD", do: "", else: body
        :ok = send_response(sock, status, headers, body, len, keep_alive) |> ok_or_closed()

        if keep_alive, do: loop(sock, handler, peer), else: :gen_tcp.close(sock)

      {:error, :closed} ->
        :gen_tcp.close(sock)

      {:error, {status, reason}} ->
        _ = send_response(sock, status, [{"content-type", "text/plain"}], reason, nil, false)
        :gen_tcp.close(sock)
    end

    :ok
  end

  defp ok_or_closed(:ok), do: :ok
  defp ok_or_closed({:error, _}), do: :ok

  defp safe_call(handler, req) do
    handler.(req)
  rescue
    e ->
      Logger.error("handler crashed: " <> Exception.format(:error, e, __STACKTRACE__))
      {500, [{"content-type", "text/plain"}], "internal server error\n"}
  end

  # ---------------------------------------------------------------- reading

  defp read_request(sock, peer) do
    case :gen_tcp.recv(sock, 0, @idle_timeout) do
      {:ok, {:http_request, method, target, version}} ->
        with {:ok, path, query} <- split_target(target),
             {:ok, headers} <- read_headers(sock, %{}, 0),
             :ok <- check_host(version, headers),
             {:ok, body} <- read_body(sock, headers) do
          {:ok,
           %Request{
             method: to_string(method),
             path: path,
             query: query,
             version: version,
             headers: headers,
             body: body,
             peer: peer
           }}
        end

      # A stray CRLF between pipelined requests is allowed (RFC 9112 §2.2).
      {:ok, {:http_error, line}} when line in ["\r\n", "\n"] ->
        read_request(sock, peer)

      {:ok, {:http_error, _}} ->
        {:error, {400, "bad request\n"}}

      {:error, _} ->
        {:error, :closed}
    end
  end

  defp split_target({:abs_path, target}) when byte_size(target) > @max_line,
    do: {:error, {414, "request target too long\n"}}

  defp split_target({:abs_path, target}) do
    case String.split(target, "?", parts: 2) do
      [path] -> {:ok, path, ""}
      [path, query] -> {:ok, path, query}
    end
  end

  defp split_target(:*), do: {:ok, "*", ""}
  defp split_target(_), do: {:error, {400, "unsupported request target\n"}}

  defp read_headers(_sock, _acc, n) when n > @max_headers,
    do: {:error, {431, "too many headers\n"}}

  defp read_headers(sock, acc, n) do
    case :gen_tcp.recv(sock, 0, @request_timeout) do
      {:ok, {:http_header, _, _name, _, value}} when byte_size(value) > @max_line ->
        {:error, {431, "header too long\n"}}

      {:ok, {:http_header, _, name, _, value}} ->
        key = name |> to_string() |> String.downcase()
        # Repeated headers are joined with ", " (RFC 9110 §5.3) — except
        # Content-Length, where two different values mean request smuggling.
        case {key, Map.fetch(acc, key)} do
          {"content-length", {:ok, prev}} when prev != value ->
            {:error, {400, "conflicting content-length\n"}}

          {"content-length", {:ok, _}} ->
            read_headers(sock, acc, n + 1)

          {_, {:ok, prev}} ->
            read_headers(sock, Map.put(acc, key, prev <> ", " <> value), n + 1)

          {_, :error} ->
            read_headers(sock, Map.put(acc, key, value), n + 1)
        end

      {:ok, :http_eoh} ->
        {:ok, acc}

      {:ok, {:http_error, _}} ->
        {:error, {400, "bad header\n"}}

      {:error, _} ->
        {:error, :closed}
    end
  end

  # HTTP/1.1 requests must carry Host (RFC 9112 §3.2).
  defp check_host({1, 1}, headers) do
    if Map.has_key?(headers, "host"), do: :ok, else: {:error, {400, "missing host header\n"}}
  end

  defp check_host(_, _), do: :ok

  defp read_body(sock, headers) do
    cond do
      Map.has_key?(headers, "transfer-encoding") ->
        {:error, {411, "length required\n"}}

      len = headers["content-length"] ->
        case Integer.parse(len) do
          {0, ""} ->
            {:ok, ""}

          {n, ""} when n > 0 and n <= @max_body ->
            # Switch the socket out of HTTP mode for exactly n raw bytes. Bytes
            # already buffered are re-read in the new mode, so nothing is lost.
            :ok = :inet.setopts(sock, packet: :raw)
            result = :gen_tcp.recv(sock, n, @request_timeout)
            :ok = :inet.setopts(sock, packet: :http_bin)

            case result do
              {:ok, body} -> {:ok, body}
              {:error, _} -> {:error, :closed}
            end

          {n, ""} when n > @max_body ->
            {:error, {413, "body too large\n"}}

          _ ->
            {:error, {400, "bad content-length\n"}}
        end

      true ->
        {:ok, ""}
    end
  end

  defp keep_alive?(%Request{version: version} = req) do
    conn = req |> Request.header("connection", "") |> String.downcase()

    case version do
      {1, 1} -> not String.contains?(conn, "close")
      {1, 0} -> String.contains?(conn, "keep-alive")
      _ -> false
    end
  end

  # ---------------------------------------------------------------- writing

  @reasons %{
    200 => "OK",
    201 => "Created",
    204 => "No Content",
    301 => "Moved Permanently",
    302 => "Found",
    303 => "See Other",
    400 => "Bad Request",
    404 => "Not Found",
    405 => "Method Not Allowed",
    409 => "Conflict",
    411 => "Length Required",
    413 => "Content Too Large",
    414 => "URI Too Long",
    415 => "Unsupported Media Type",
    422 => "Unprocessable Content",
    431 => "Request Header Fields Too Large",
    500 => "Internal Server Error"
  }

  defp send_response(sock, status, headers, body, len, keep_alive) do
    len = len || IO.iodata_length(body)

    head = [
      "HTTP/1.1 ",
      Integer.to_string(status),
      " ",
      Map.get(@reasons, status, "Unknown"),
      "\r\n",
      Enum.map(headers, fn {k, v} -> [k, ": ", v, "\r\n"] end),
      "content-length: ",
      Integer.to_string(len),
      "\r\n",
      if(keep_alive, do: "", else: "connection: close\r\n"),
      "\r\n"
    ]

    :gen_tcp.send(sock, [head, body])
  end
end
