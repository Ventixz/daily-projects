defmodule LinkShortener.HTTPTest do
  @moduledoc "The real server over real TCP sockets."
  use ExUnit.Case, async: false
  import LinkShortener.TestHTTP
  alias LinkShortener.{JSON, Store}

  setup do
    Store.clear()
    :ok
  end

  defp create(url) do
    resp =
      request(
        "POST",
        "/api/links",
        [{"content-type", "application/json"}],
        JSON.encode(%{url: url})
      )

    {:ok, %{"id" => code}} = JSON.decode(resp.body)
    code
  end

  test "create and follow a link over TCP" do
    code = create("https://example.com/tcp")
    resp = request("GET", "/" <> code)
    assert resp.status == 302
    assert resp.headers["location"] == "https://example.com/tcp"
    assert resp.headers["connection"] == "close"
  end

  test "HEAD gets GET's headers and Content-Length but no body" do
    get = request("GET", "/")
    s = connect()
    :ok = :gen_tcp.send(s, build("HEAD", "/", [{"connection", "close"}], ""))
    raw = read_all(s, "")
    [head, body] = :binary.split(raw, "\r\n\r\n")
    assert body == ""
    assert head =~ "content-length: #{byte_size(get.body)}"
  end

  test "keep-alive: several requests on one connection" do
    code = create("https://example.com/ka")
    s = connect()

    for _ <- 1..5 do
      :ok = :gen_tcp.send(s, build("GET", "/" <> code, [], ""))
      {resp, ""} = read_response(s)
      assert resp.status == 302
      refute Map.has_key?(resp.headers, "connection")
    end

    assert {:ok, %{hits: 5}} = Store.stats(code)
    :gen_tcp.close(s)
  end

  test "pipelining: requests sent back-to-back are answered in order" do
    a = create("https://example.com/a")
    b = create("https://example.com/b")
    s = connect()

    body = JSON.encode(%{url: "https://example.com/c"})

    :ok =
      :gen_tcp.send(s, [
        build("GET", "/" <> a, [], ""),
        build("POST", "/api/links", [{"content-type", "application/json"}], body),
        build("GET", "/" <> b, [], ""),
        "\r\n",
        build("GET", "/health", [{"connection", "close"}], "")
      ])

    raw = read_all(s, "")
    {:ok, r1, rest} = parse(raw)
    {:ok, r2, rest} = parse(rest)
    {:ok, r3, rest} = parse(rest)
    {:ok, r4, ""} = parse(rest)
    assert r1.headers["location"] == "https://example.com/a"
    assert r2.status == 201
    assert r3.headers["location"] == "https://example.com/b"
    assert r4.body == "ok\n"
  end

  test "a body split across TCP segments is reassembled" do
    s = connect()
    body = JSON.encode(%{url: "https://example.com/split"})

    [head, tail] =
      build(
        "POST",
        "/api/links",
        [{"content-type", "application/json"}, {"connection", "close"}],
        body
      )
      |> IO.iodata_to_binary()
      |> then(&[binary_part(&1, 0, byte_size(&1) - 10), binary_part(&1, byte_size(&1) - 10, 10)])

    :ok = :gen_tcp.send(s, head)
    Process.sleep(50)
    :ok = :gen_tcp.send(s, tail)
    {:ok, resp, ""} = parse(read_all(s, ""))
    assert resp.status == 201
  end

  test "HTTP/1.0 closes by default" do
    resp = raw("GET /health HTTP/1.0\r\n\r\n")
    assert resp =~ "HTTP/1.1 200 OK"
    assert resp =~ "connection: close"
  end

  test "malformed and abusive requests get 4xx and a closed connection" do
    assert raw("NONSENSE\r\n\r\n") =~ "HTTP/1.1 400"
    assert raw("GET / HTTP/1.1\r\n\r\n") =~ "400 Bad Request\r\n"
    assert raw("GET / HTTP/1.1\r\nhost: x\r\nbad header line\r\n\r\n") =~ "HTTP/1.1 400"

    assert raw("GET /" <> String.duplicate("a", 9000) <> " HTTP/1.1\r\nhost: x\r\n\r\n") =~
             "HTTP/1.1 414"

    assert raw(
             "GET / HTTP/1.1\r\nhost: x\r\nx-big: " <> String.duplicate("a", 9000) <> "\r\n\r\n"
           ) =~ "HTTP/1.1 431"

    # Past the VM parser's 64 KiB cap the connection is simply dropped.
    assert raw("GET /" <> String.duplicate("a", 70_000) <> " HTTP/1.1\r\nhost: x\r\n\r\n") == ""

    many = for i <- 1..70, do: "x-h#{i}: v\r\n"
    assert raw(["GET / HTTP/1.1\r\nhost: x\r\n", many, "\r\n"]) =~ "HTTP/1.1 431"

    assert raw(
             "POST /api/links HTTP/1.1\r\nhost: x\r\ntransfer-encoding: chunked\r\n\r\n0\r\n\r\n"
           ) =~
             "HTTP/1.1 411"

    assert raw("POST /api/links HTTP/1.1\r\nhost: x\r\ncontent-length: 999999\r\n\r\n") =~
             "HTTP/1.1 413"

    assert raw("POST /api/links HTTP/1.1\r\nhost: x\r\ncontent-length: -1\r\n\r\n") =~
             "HTTP/1.1 400"

    assert raw("POST /api/links HTTP/1.1\r\nhost: x\r\ncontent-length: 1x\r\n\r\n") =~
             "HTTP/1.1 400"

    smuggle =
      "POST /api/links HTTP/1.1\r\nhost: x\r\ncontent-length: 5\r\ncontent-length: 50\r\n\r\n"

    assert raw(smuggle) =~ "HTTP/1.1 400"
  end

  test "a client that disconnects mid-request does not hurt the server" do
    s = connect()

    :ok =
      :gen_tcp.send(s, "POST /api/links HTTP/1.1\r\nhost: x\r\ncontent-length: 100\r\n\r\n{\"u")

    :gen_tcp.close(s)
    assert request("GET", "/health").status == 200
  end

  test "many concurrent connections" do
    code = create("https://example.com/concurrent")

    statuses =
      1..200
      |> Task.async_stream(fn _ -> request("GET", "/" <> code).status end, max_concurrency: 100)
      |> Enum.map(fn {:ok, s} -> s end)

    assert Enum.all?(statuses, &(&1 == 302))
    assert {:ok, %{hits: 200}} = Store.stats(code)
  end
end
