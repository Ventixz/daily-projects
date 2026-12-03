defmodule LinkShortener.URLTest do
  use ExUnit.Case, async: true
  alias LinkShortener.URL

  test "accepts http and https, lower-casing scheme and host only" do
    assert URL.normalize("HTTPS://Example.COM/Path?Q=A#Frag") ==
             {:ok, "https://example.com/Path?Q=A#Frag"}

    assert URL.normalize("  http://example.com:8080/x  ") == {:ok, "http://example.com:8080/x"}
    assert URL.normalize("http://127.0.0.1/") == {:ok, "http://127.0.0.1/"}
    assert URL.normalize("http://[::1]:4000/") == {:ok, "http://[::1]:4000/"}
  end

  test "keeps existing percent-escapes and encodes non-ASCII as UTF-8" do
    assert URL.normalize("https://example.com/a%20b") == {:ok, "https://example.com/a%20b"}

    assert URL.normalize("https://example.com/café?q=ü") ==
             {:ok, "https://example.com/caf%C3%A9?q=%C3%BC"}
  end

  test "rejects what it should" do
    cases = [
      {"", :empty},
      {"   ", :empty},
      {"https://example.com/" <> String.duplicate("a", 2048), :too_long},
      {"example.com/no-scheme", :invalid_url},
      {"javascript:alert(1)", :unsupported_scheme},
      {"ftp://example.com/", :unsupported_scheme},
      {"data:text/html,hi", :unsupported_scheme},
      {"https:///no-host", :missing_host},
      {"https://paypal.com@evil.example/", :userinfo_not_allowed},
      {"https://user:pw@example.com/", :userinfo_not_allowed},
      {"https://exa mple.com/", :invalid_url},
      {"https://example.com/\r\nSet-Cookie: x=1", :invalid_url},
      {"https://example.com/\x00", :invalid_url},
      {"https://bücher.de/", :non_ascii_host},
      {<<"https://example.com/", 0xFF>>, :invalid_url},
      {"https://SHO.RT/abc", :self_link}
    ]

    for {input, reason} <- cases do
      assert URL.normalize(input, "sho.rt") == {:error, reason}, "#{inspect(input)}"
    end

    assert URL.normalize(nil) == {:error, :invalid_url}
    assert URL.normalize(42) == {:error, :invalid_url}
  end
end
