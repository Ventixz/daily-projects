defmodule LinkShortener.URL do
  @moduledoc """
  Validates and normalises the long URLs people submit.

  Rules:

    * only absolute `http` / `https` URLs with a host;
    * no user-info (`https://paypal.com@evil.example/` reads like paypal.com
      but goes to evil.example);
    * no whitespace or control characters anywhere;
    * an ASCII host (internationalised domains must be given in punycode,
      `xn--…`); non-ASCII characters elsewhere are percent-encoded as UTF-8, so
      the `Location` header we send is always plain ASCII;
    * at most 2048 bytes;
    * never a link back to this shortener (a short link to a short link can loop).

  The scheme and host are lower-cased; everything else is kept as typed.
  """

  @max_bytes 2048

  @type error ::
          :empty
          | :too_long
          | :invalid_url
          | :unsupported_scheme
          | :missing_host
          | :non_ascii_host
          | :userinfo_not_allowed
          | :self_link

  @spec normalize(term(), String.t() | nil) :: {:ok, String.t()} | {:error, error()}
  def normalize(raw, own_host \\ nil)

  def normalize(raw, own_host) when is_binary(raw) do
    raw = String.trim(raw)

    with :ok <- check_size(raw),
         :ok <- check_chars(raw),
         # URI.new/1 only accepts ASCII, so percent-encode the rest first.
         {:ok, uri} <- raw |> URI.encode(&(&1 < 128)) |> parse(),
         {:ok, scheme} <- check_scheme(uri.scheme),
         {:ok, host} <- check_host(uri.host),
         :ok <- check_userinfo(uri.userinfo),
         :ok <- check_not_self(host, own_host) do
      {:ok, URI.to_string(%URI{uri | scheme: scheme, host: host})}
    end
  end

  def normalize(_, _), do: {:error, :invalid_url}

  defp check_size(""), do: {:error, :empty}
  defp check_size(raw) when byte_size(raw) > @max_bytes, do: {:error, :too_long}
  defp check_size(_), do: :ok

  defp check_chars(raw) do
    if String.valid?(raw) and not (raw =~ ~r/[\s\x00-\x1f\x7f]/u),
      do: :ok,
      else: {:error, :invalid_url}
  end

  defp parse(raw) do
    case URI.new(raw) do
      {:ok, uri} -> {:ok, uri}
      {:error, _} -> {:error, :invalid_url}
    end
  end

  defp check_scheme(nil), do: {:error, :invalid_url}

  defp check_scheme(scheme) do
    case String.downcase(scheme) do
      s when s in ["http", "https"] -> {:ok, s}
      _ -> {:error, :unsupported_scheme}
    end
  end

  defp check_host(host) when host in [nil, ""], do: {:error, :missing_host}

  defp check_host(host) do
    # A "%" here means the host had non-ASCII bytes that we encoded above.
    if host =~ ~r/\A[\x21-\x7e]+\z/ and not String.contains?(host, "%"),
      do: {:ok, String.downcase(host)},
      else: {:error, :non_ascii_host}
  end

  defp check_userinfo(nil), do: :ok
  defp check_userinfo(_), do: {:error, :userinfo_not_allowed}

  defp check_not_self(_host, nil), do: :ok

  defp check_not_self(host, own_host) do
    if host == String.downcase(own_host), do: {:error, :self_link}, else: :ok
  end
end
