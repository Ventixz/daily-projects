defmodule LinkShortener.Router do
  @moduledoc """
  Maps requests to responses. Every function here is pure apart from the Store
  calls, so the tests can call `handle/1` directly as well as over TCP.

      GET  /                 HTML form
      POST /                 form submit (application/x-www-form-urlencoded) → HTML
      POST /api/links        JSON {"url": "...", "alias": "optional"} → JSON
      GET  /api/links/:code  JSON stats for a link
      GET  /health           "ok"
      GET  /:code            302 redirect to the long URL (and count the hit)
  """

  alias LinkShortener.{ID, JSON, Store, URL}
  alias LinkShortener.HTTP.Request

  @json [{"content-type", "application/json"}]
  @text [{"content-type", "text/plain; charset=utf-8"}]
  @html [
    {"content-type", "text/html; charset=utf-8"},
    {"content-security-policy",
     "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'"},
    {"x-content-type-options", "nosniff"},
    {"referrer-policy", "no-referrer"}
  ]

  @spec handle(Request.t()) :: LinkShortener.HTTP.Conn.response()
  def handle(%Request{method: method, path: path} = req) do
    case {method, path} do
      {m, "/"} when m in ["GET", "HEAD"] -> {200, @html, page(nil, nil)}
      {"POST", "/"} -> create_from_form(req)
      {_, "/"} -> not_allowed("GET, HEAD, POST")
      {m, "/health"} when m in ["GET", "HEAD"] -> {200, @text, "ok\n"}
      {"POST", "/api/links"} -> create_from_json(req)
      {_, "/api/links"} -> not_allowed("POST")
      {m, "/api/links/" <> code} when m in ["GET", "HEAD"] -> show(code)
      {_, "/api/links/" <> _} -> not_allowed("GET, HEAD")
      {m, "/" <> code} when m in ["GET", "HEAD"] -> redirect(code, m)
      _ -> not_found()
    end
  end

  # ---------------------------------------------------------------- redirect

  # 302, not 301: browsers cache a 301 forever, so repeat visits would never
  # reach us and never be counted, and a link could not be changed later.
  defp redirect(code, method) do
    with true <- ID.valid?(code),
         {:ok, url} <- Store.lookup(code) do
      # Link-preview bots often send HEAD; only count real visits.
      if method == "GET", do: Store.hit(code)
      {302, [{"location", url}, {"cache-control", "private, max-age=0"} | @text], url <> "\n"}
    else
      _ -> not_found()
    end
  end

  defp show(code) do
    with true <- ID.valid?(code),
         {:ok, stats} <- Store.stats(code) do
      {200, @json, JSON.encode(Map.put(stats, :short_url, short_url(code)))}
    else
      _ -> json_error(404, "not_found", "no such link")
    end
  end

  # ---------------------------------------------------------------- create

  defp create_from_json(req) do
    with :ok <- require_type(req, "application/json"),
         {:ok, %{} = params} <- decode_json(req.body),
         {:ok, code, how, url} <- create(params["url"], params["alias"]) do
      status = if how == :created, do: 201, else: 200
      body = %{id: code, url: url, short_url: short_url(code), created: how == :created}
      {status, [{"location", "/api/links/" <> code} | @json], JSON.encode(body)}
    else
      {:error, :unsupported_type} ->
        json_error(415, "unsupported_media_type", "send application/json")

      {:error, :invalid_json} ->
        json_error(400, "invalid_json", "request body is not a JSON object")

      {:ok, _not_an_object} ->
        json_error(400, "invalid_json", "request body is not a JSON object")

      {:error, :alias_taken} ->
        json_error(409, "alias_taken", "that alias is already in use")

      {:error, reason} ->
        json_error(422, Atom.to_string(reason), message(reason))
    end
  end

  defp create_from_form(req) do
    with :ok <- require_type(req, "application/x-www-form-urlencoded"),
         params = URI.decode_query(req.body),
         {:ok, code, how, _url} <- create(params["url"], blank_to_nil(params["alias"])) do
      {if(how == :created, do: 201, else: 200), @html, page({:ok, short_url(code)}, nil)}
    else
      {:error, :unsupported_type} ->
        {415, @html, page({:error, "Unsupported form encoding."}, nil)}

      {:error, reason} ->
        {422, @html, page({:error, message(reason)}, req.body)}
    end
  end

  defp create(raw_url, alias_code) do
    with {:ok, url} <- URL.normalize(raw_url, own_host()),
         :ok <- if(alias_code, do: ID.validate_alias(alias_code), else: :ok),
         {:ok, code, how} <- Store.create(url, alias: alias_code) do
      {:ok, code, how, url}
    end
  end

  defp require_type(req, type) do
    if Request.content_type(req) == type, do: :ok, else: {:error, :unsupported_type}
  end

  defp decode_json(""), do: {:error, :invalid_json}
  defp decode_json(body), do: JSON.decode(body)

  defp blank_to_nil(nil), do: nil
  defp blank_to_nil(s), do: if(String.trim(s) == "", do: nil, else: String.trim(s))

  # ---------------------------------------------------------------- helpers

  @messages %{
    empty: "Please enter a URL.",
    too_long: "That URL is longer than 2048 characters.",
    invalid_url: "That doesn't look like a valid URL.",
    unsupported_scheme: "Only http:// and https:// links can be shortened.",
    missing_host: "The URL needs a host name, like https://example.com/.",
    non_ascii_host: "Write international domain names in punycode (xn--…).",
    userinfo_not_allowed: "URLs with a user name or password (user@host) aren't allowed.",
    self_link: "That is already a link to this shortener.",
    invalid_alias: "Aliases are 3–32 characters: letters, digits, _ and -.",
    reserved_alias: "That alias is reserved.",
    alias_taken: "That alias is already in use.",
    no_free_code: "Could not allocate a code; please try again."
  }

  defp message(reason), do: Map.get(@messages, reason, "Something went wrong.")

  defp json_error(status, code, msg),
    do: {status, @json, JSON.encode(%{error: code, message: msg})}

  defp not_found, do: {404, @text, "not found\n"}
  defp not_allowed(allow), do: {405, [{"allow", allow} | @text], "method not allowed\n"}

  defp base_url, do: Application.get_env(:link_shortener, :base_url, "http://localhost:4000")
  defp own_host, do: URI.parse(base_url()).host
  defp short_url(code), do: String.trim_trailing(base_url(), "/") <> "/" <> code

  # ---------------------------------------------------------------- HTML

  defp page(result, form_body) do
    previous = if form_body, do: URI.decode_query(form_body), else: %{}

    result_html =
      case result do
        nil ->
          ""

        {:ok, short} ->
          ~s(<p class="ok">Your short link: <a href="#{esc(short)}">#{esc(short)}</a></p>)

        {:error, msg} ->
          ~s(<p class="err" role="alert">#{esc(msg)}</p>)
      end

    """
    <!doctype html>
    <html lang="en">
    <head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Link shortener</title>
    <style>
    :root { color-scheme: light dark; --fg:#1d1d1f; --bg:#fafaf7; --muted:#6b6b6b; --accent:#3a5bd9; --err:#b3261e; --ok:#1e6b3a; }
    @media (prefers-color-scheme: dark) { :root { --fg:#ececec; --bg:#16171a; --muted:#a0a0a0; --accent:#8ea6ff; --err:#ff8a80; --ok:#7bd88f; } }
    body { font: 16px/1.5 system-ui, sans-serif; color: var(--fg); background: var(--bg); max-width: 36rem; margin: 3rem auto; padding: 0 1rem; }
    h1 { font-size: 1.6rem; margin-bottom: .25rem; }
    .sub { color: var(--muted); font-weight: 400; } p.sub { margin-top: 0; }
    label { display: block; font-weight: 600; margin-top: 1rem; }
    input { width: 100%; box-sizing: border-box; font: inherit; padding: .5rem .6rem; border: 1px solid var(--muted); border-radius: 6px; background: transparent; color: inherit; }
    button { margin-top: 1rem; font: inherit; font-weight: 600; padding: .5rem 1.2rem; border: 0; border-radius: 6px; background: var(--accent); color: #fff; cursor: pointer; }
    .ok { color: var(--ok); } .err { color: var(--err); } .ok a { color: var(--accent); word-break: break-all; }
    </style>
    </head>
    <body>
    <h1>Link shortener</h1>
    <p class="sub">Elixir + Mnesia, no dependencies.</p>
    #{result_html}
    <form method="post" action="/">
    <label for="url">Long URL</label>
    <input id="url" name="url" type="url" required maxlength="2048" placeholder="https://example.com/a/very/long/path" value="#{esc(previous["url"] || "")}">
    <label for="alias">Custom alias <span class="sub">(optional)</span></label>
    <input id="alias" name="alias" pattern="[A-Za-z0-9_\\-]{3,32}" maxlength="32" value="#{esc(previous["alias"] || "")}">
    <button type="submit">Shorten</button>
    </form>
    </body>
    </html>
    """
  end

  defp esc(s) do
    s
    |> to_string()
    |> String.replace("&", "&amp;")
    |> String.replace("<", "&lt;")
    |> String.replace(">", "&gt;")
    |> String.replace("\"", "&quot;")
    |> String.replace("'", "&#39;")
  end
end
