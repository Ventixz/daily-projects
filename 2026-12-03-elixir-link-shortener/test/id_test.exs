defmodule LinkShortener.IDTest do
  use ExUnit.Case, async: true
  alias LinkShortener.ID

  test "generates 7-character base62 codes" do
    for _ <- 1..1000 do
      code = ID.generate()
      assert code =~ ~r/\A[0-9A-Za-z]{7}\z/
    end
  end

  test "codes are effectively unique" do
    codes = for _ <- 1..20_000, do: ID.generate()
    assert length(Enum.uniq(codes)) == 20_000
  end

  test "every symbol is roughly equally likely (no modulo bias)" do
    counts =
      1..4_000
      |> Enum.map(fn _ -> ID.generate(10) end)
      |> Enum.join()
      |> String.graphemes()
      |> Enum.frequencies()

    assert map_size(counts) == 62
    expected = 40_000 / 62
    # With modulo bias, 0-7 would show up ~3% more often; allow ±15% noise.
    for {_c, n} <- counts, do: assert(abs(n - expected) / expected < 0.15)
  end

  test "validates aliases" do
    assert ID.validate_alias("my-link_2") == :ok
    assert ID.validate_alias("ab") == {:error, :invalid_alias}
    assert ID.validate_alias(String.duplicate("a", 33)) == {:error, :invalid_alias}
    assert ID.validate_alias("no/slash") == {:error, :invalid_alias}
    assert ID.validate_alias("ünï") == {:error, :invalid_alias}
    assert ID.validate_alias(nil) == {:error, :invalid_alias}
    assert ID.validate_alias(123) == {:error, :invalid_alias}
    assert ID.validate_alias("API") == {:error, :reserved_alias}
    assert ID.validate_alias("health") == {:error, :reserved_alias}
  end
end
