defmodule LinkShortener.JSON do
  @moduledoc """
  A small JSON encoder and decoder (Elixir 1.14 has no built-in JSON module and
  this project has no dependencies).

  Decoding follows RFC 8259: objects become maps with string keys, and numbers
  become integers or floats. Encoding accepts maps (atom or string keys),
  lists, strings, numbers, booleans and nil.
  """

  # ---------------------------------------------------------------- encode

  @spec encode(term()) :: String.t()
  def encode(term), do: term |> enc() |> IO.iodata_to_binary()

  defp enc(nil), do: "null"
  defp enc(true), do: "true"
  defp enc(false), do: "false"
  defp enc(n) when is_integer(n), do: Integer.to_string(n)
  defp enc(f) when is_float(f), do: Float.to_string(f)
  defp enc(a) when is_atom(a), do: enc_string(Atom.to_string(a))
  defp enc(s) when is_binary(s), do: enc_string(s)
  defp enc(list) when is_list(list), do: [?[, Enum.map_intersperse(list, ?,, &enc/1), ?]]

  defp enc(%{} = map) do
    pairs =
      map
      |> Enum.sort_by(fn {k, _} -> to_string(k) end)
      |> Enum.map_intersperse(?,, fn {k, v} -> [enc_string(to_string(k)), ?:, enc(v)] end)

    [?{, pairs, ?}]
  end

  defp enc_string(s), do: [?", escape(s, []), ?"]

  defp escape(<<>>, acc), do: Enum.reverse(acc)
  defp escape(<<?", rest::binary>>, acc), do: escape(rest, ["\\\"" | acc])
  defp escape(<<?\\, rest::binary>>, acc), do: escape(rest, ["\\\\" | acc])
  defp escape(<<?\n, rest::binary>>, acc), do: escape(rest, ["\\n" | acc])
  defp escape(<<?\r, rest::binary>>, acc), do: escape(rest, ["\\r" | acc])
  defp escape(<<?\t, rest::binary>>, acc), do: escape(rest, ["\\t" | acc])
  # `<` is escaped so JSON embedded in HTML can never close a <script> tag.
  defp escape(<<?<, rest::binary>>, acc), do: escape(rest, ["\\u003c" | acc])

  defp escape(<<c, rest::binary>>, acc) when c < 0x20 do
    hex = c |> Integer.to_string(16) |> String.pad_leading(4, "0")
    escape(rest, ["\\u" <> hex | acc])
  end

  defp escape(<<c, rest::binary>>, acc), do: escape(rest, [c | acc])

  # ---------------------------------------------------------------- decode

  @spec decode(binary()) :: {:ok, term()} | {:error, :invalid_json}
  def decode(bin) when is_binary(bin) do
    case value(skip_ws(bin)) do
      {v, rest} ->
        if skip_ws(rest) == "", do: {:ok, v}, else: {:error, :invalid_json}
    end
  catch
    :invalid -> {:error, :invalid_json}
  end

  defp skip_ws(<<c, rest::binary>>) when c in [?\s, ?\t, ?\n, ?\r], do: skip_ws(rest)
  defp skip_ws(bin), do: bin

  defp value(<<"null", r::binary>>), do: {nil, r}
  defp value(<<"true", r::binary>>), do: {true, r}
  defp value(<<"false", r::binary>>), do: {false, r}
  defp value(<<?", r::binary>>), do: string(r, [])
  defp value(<<?{, r::binary>>), do: object(skip_ws(r), %{})
  defp value(<<?[, r::binary>>), do: array(skip_ws(r), [])
  defp value(<<c, _::binary>> = bin) when c == ?- or c in ?0..?9, do: number(bin)
  defp value(_), do: throw(:invalid)

  defp object(<<?}, r::binary>>, acc) when acc == %{}, do: {acc, r}

  defp object(<<?", r::binary>>, acc) do
    {key, r} = string(r, [])

    case skip_ws(r) do
      <<?:, r::binary>> ->
        {v, r} = value(skip_ws(r))
        acc = Map.put(acc, key, v)

        case skip_ws(r) do
          <<?,, r::binary>> -> object(skip_ws(r), acc)
          <<?}, r::binary>> -> {acc, r}
          _ -> throw(:invalid)
        end

      _ ->
        throw(:invalid)
    end
  end

  defp object(_, _), do: throw(:invalid)

  defp array(<<?], r::binary>>, []), do: {[], r}

  defp array(bin, acc) do
    {v, r} = value(bin)

    case skip_ws(r) do
      <<?,, r::binary>> -> array(skip_ws(r), [v | acc])
      <<?], r::binary>> -> {Enum.reverse([v | acc]), r}
      _ -> throw(:invalid)
    end
  end

  defp string(<<?", r::binary>>, acc), do: {acc |> Enum.reverse() |> IO.iodata_to_binary(), r}
  defp string(<<?\\, ?", r::binary>>, acc), do: string(r, [?" | acc])
  defp string(<<?\\, ?\\, r::binary>>, acc), do: string(r, [?\\ | acc])
  defp string(<<?\\, ?/, r::binary>>, acc), do: string(r, [?/ | acc])
  defp string(<<?\\, ?b, r::binary>>, acc), do: string(r, [?\b | acc])
  defp string(<<?\\, ?f, r::binary>>, acc), do: string(r, [?\f | acc])
  defp string(<<?\\, ?n, r::binary>>, acc), do: string(r, [?\n | acc])
  defp string(<<?\\, ?r, r::binary>>, acc), do: string(r, [?\r | acc])
  defp string(<<?\\, ?t, r::binary>>, acc), do: string(r, [?\t | acc])

  # 😀 style surrogate pairs combine into one code point.
  defp string(<<?\\, ?u, hi::binary-4, ?\\, ?u, lo::binary-4, r::binary>>, acc)
       when binary_part(hi, 0, 2) in ["D8", "D9", "DA", "DB", "d8", "d9", "da", "db"] do
    h = hex4(hi)
    l = hex4(lo)
    unless l in 0xDC00..0xDFFF, do: throw(:invalid)
    cp = 0x10000 + Bitwise.bsl(h - 0xD800, 10) + (l - 0xDC00)
    string(r, [<<cp::utf8>> | acc])
  end

  defp string(<<?\\, ?u, hex::binary-4, r::binary>>, acc) do
    cp = hex4(hex)
    if cp in 0xD800..0xDFFF, do: throw(:invalid)
    string(r, [<<cp::utf8>> | acc])
  end

  defp string(<<?\\, _::binary>>, _), do: throw(:invalid)
  defp string(<<c, _::binary>>, _) when c < 0x20, do: throw(:invalid)

  defp string(<<c::utf8, r::binary>>, acc), do: string(r, [<<c::utf8>> | acc])
  defp string(_, _), do: throw(:invalid)

  defp hex4(hex) do
    case Integer.parse(hex, 16) do
      {n, ""} -> n
      _ -> throw(:invalid)
    end
  end

  @number ~r/\A-?(?:0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?/

  defp number(bin) do
    case Regex.run(@number, bin, capture: :all) do
      [lit | groups] ->
        rest = binary_part(bin, byte_size(lit), byte_size(bin) - byte_size(lit))

        n =
          if Enum.any?(groups, &(&1 != "")),
            do: float_of(lit),
            else: String.to_integer(lit)

        {n, rest}

      nil ->
        throw(:invalid)
    end
  end

  # Float.parse wants a fraction before an exponent ("1e5" -> "1.0e5").
  defp float_of(lit) do
    lit = if lit =~ ".", do: lit, else: String.replace(lit, ~r/[eE]/, ".0e", global: false)
    {f, ""} = Float.parse(lit)
    f
  end
end
