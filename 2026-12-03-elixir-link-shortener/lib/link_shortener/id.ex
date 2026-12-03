defmodule LinkShortener.ID do
  @moduledoc """
  Short-code generation and validation.

  Generated codes are 7 characters of base62 drawn from `:crypto.strong_rand_bytes/1`:
  62^7 ≈ 3.5 × 10^12 codes, so even with a million links stored the chance that a
  fresh code collides is about 1 in 3.5 million. The store still checks, and
  retries, inside a transaction.

  Each character uses rejection sampling: a random byte is accepted only below
  248 (= 62 × 4) so every symbol is exactly equally likely; `rem(byte, 62)` on all
  256 values would make the first 8 symbols slightly more common.
  """

  @alphabet ~c"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
            |> List.to_tuple()
  @length 7
  @limit 248

  # Aliases may not shadow routes the router owns.
  @reserved ~w(api health favicon.ico robots.txt static assets admin)

  @spec generate(pos_integer()) :: String.t()
  def generate(length \\ @length), do: take(length, <<>>, <<>>)

  defp take(0, _pool, acc), do: acc
  defp take(n, <<>>, acc), do: take(n, :crypto.strong_rand_bytes(n * 2), acc)

  defp take(n, <<b, pool::binary>>, acc) when b < @limit,
    do: take(n - 1, pool, <<acc::binary, elem(@alphabet, rem(b, 62))>>)

  defp take(n, <<_, pool::binary>>, acc), do: take(n, pool, acc)

  @doc "Is `code` something that could be a stored short code (generated or custom)?"
  @spec valid?(String.t()) :: boolean()
  def valid?(code) when is_binary(code), do: code =~ ~r/\A[A-Za-z0-9_-]{3,32}\z/
  def valid?(_), do: false

  @doc "Validate a user-chosen alias."
  @spec validate_alias(term()) :: :ok | {:error, :invalid_alias | :reserved_alias}
  def validate_alias(code) do
    cond do
      not valid?(code) -> {:error, :invalid_alias}
      String.downcase(code) in @reserved -> {:error, :reserved_alias}
      true -> :ok
    end
  end
end
