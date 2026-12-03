defmodule LinkShortener.RouterTest do
  use ExUnit.Case, async: false
  alias LinkShortener.{JSON, Router, Store}
  alias LinkShortener.HTTP.Request

  setup do
    Store.clear()
    :ok
  end

  defp call(method, path, body \\ "", type \\ nil) do
    headers = if type, do: %{"content-type" => type}, else: %{}

    {status, headers, body} =
      Router.handle(%Request{method: method, path: path, headers: headers, body: body})

    {status, Map.new(headers), IO.iodata_to_binary(body)}
  end

  defp post_json(map_or_raw) do
    body = if is_binary(map_or_raw), do: map_or_raw, else: JSON.encode(map_or_raw)
    {status, headers, body} = call("POST", "/api/links", body, "application/json; charset=utf-8")
    {status, headers, JSON.decode(body)}
  end

  test "JSON create → redirect → stats" do
    {201, h, {:ok, resp}} = post_json(%{url: "https://elixir-lang.org/docs"})
    code = resp["id"]

    assert resp == %{
             "id" => code,
             "url" => "https://elixir-lang.org/docs",
             "short_url" => "http://sho.rt/" <> code,
             "created" => true
           }

    assert h["location"] == "/api/links/" <> code

    assert {302, %{"location" => "https://elixir-lang.org/docs"}, _} = call("GET", "/" <> code)
    assert {302, _, _} = call("GET", "/" <> code)
    # HEAD redirects too but is not counted.
    assert {302, _, _} = call("HEAD", "/" <> code)

    {200, _, body} = call("GET", "/api/links/" <> code)
    assert {:ok, %{"hits" => 2, "url" => "https://elixir-lang.org/docs"}} = JSON.decode(body)
  end

  test "creating an existing URL returns 200 with the same code" do
    {201, _, {:ok, %{"id" => code}}} = post_json(%{url: "https://example.com/"})

    assert {200, _, {:ok, %{"id" => ^code, "created" => false}}} =
             post_json(%{url: "https://EXAMPLE.com/"})
  end

  test "aliases" do
    assert {201, _, {:ok, %{"id" => "docs"}}} =
             post_json(%{url: "https://hexdocs.pm/", alias: "docs"})

    assert {409, _, {:ok, %{"error" => "alias_taken"}}} =
             post_json(%{url: "https://x.org/", alias: "docs"})

    assert {422, _, {:ok, %{"error" => "reserved_alias"}}} =
             post_json(%{url: "https://x.org/", alias: "api"})

    assert {422, _, {:ok, %{"error" => "invalid_alias"}}} =
             post_json(%{url: "https://x.org/", alias: "a b"})

    assert {422, _, {:ok, %{"error" => "invalid_alias"}}} =
             post_json(%{url: "https://x.org/", alias: 7})
  end

  test "validation errors" do
    assert {422, _, {:ok, %{"error" => "unsupported_scheme"}}} =
             post_json(%{url: "javascript:alert(1)"})

    assert {422, _, {:ok, %{"error" => "self_link"}}} = post_json(%{url: "http://sho.rt/abc"})
    assert {422, _, {:ok, %{"error" => "invalid_url"}}} = post_json(%{url: 5})
    assert {422, _, {:ok, %{"error" => "invalid_url"}}} = post_json(%{})
    assert {400, _, {:ok, %{"error" => "invalid_json"}}} = post_json("{nope")
    assert {400, _, {:ok, %{"error" => "invalid_json"}}} = post_json("[1,2]")
    assert {400, _, {:ok, %{"error" => "invalid_json"}}} = post_json("")
    assert {415, _, _} = call("POST", "/api/links", ~s({"url":"https://x.org"}), "text/plain")
    assert Store.count() == 0
  end

  test "the HTML form" do
    {200, h, html} = call("GET", "/")
    assert h["content-type"] =~ "text/html"
    assert h["content-security-policy"] =~ "default-src 'none'"
    assert html =~ ~s(<form method="post" action="/">)

    form = URI.encode_query(%{"url" => "https://example.com/form", "alias" => ""})
    {201, _, html} = call("POST", "/", form, "application/x-www-form-urlencoded")
    [_, short] = Regex.run(~r|href="(http://sho\.rt/[0-9A-Za-z]{7})"|, html)
    code = String.replace_prefix(short, "http://sho.rt/", "")
    assert Store.lookup(code) == {:ok, "https://example.com/form"}
  end

  test "the HTML form escapes what it echoes back" do
    form = URI.encode_query(%{"url" => ~s[javascript:"><script>alert(1)</script>]})
    {422, _, html} = call("POST", "/", form, "application/x-www-form-urlencoded")
    refute html =~ "<script>"
    assert html =~ "&quot;&gt;&lt;script&gt;"
    assert html =~ ~s(<p class="err" role="alert">)
  end

  test "unknown codes, bad codes, unknown paths, wrong methods" do
    assert {404, _, _} = call("GET", "/zzzzzzz")
    assert {404, _, _} = call("GET", "/../etc/passwd")
    assert {404, _, _} = call("GET", "/a/b")
    assert {404, _, _} = call("GET", "/api/links/nope")
    assert {405, %{"allow" => "POST"}, _} = call("GET", "/api/links")
    assert {405, %{"allow" => "GET, HEAD, POST"}, _} = call("DELETE", "/")
    assert {404, _, _} = call("POST", "/abcdefg")
    assert {200, _, "ok\n"} = call("GET", "/health")
  end
end
