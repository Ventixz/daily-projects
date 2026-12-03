defmodule LinkShortener.JSONTest do
  use ExUnit.Case, async: true
  alias LinkShortener.JSON

  test "decodes the value types of RFC 8259" do
    assert JSON.decode(~s({"a": [1, -2.5, 3e2, true, false, null, "x"], "b": {}})) ==
             {:ok, %{"a" => [1, -2.5, 300.0, true, false, nil, "x"], "b" => %{}}}

    assert JSON.decode("  []  ") == {:ok, []}
    assert JSON.decode(~s("only a string")) == {:ok, "only a string"}
  end

  test "decodes escapes, including surrogate pairs" do
    assert JSON.decode(~S("a\"b\\c\/d\n\té😀")) == {:ok, "a\"b\\c/d\n\té😀"}
  end

  test "rejects malformed input" do
    for bad <- [
          "",
          "{",
          ~s({"a" 1}),
          ~s({"a": 1,}),
          "[1,]",
          "01",
          "1.",
          ~s("unterminated),
          ~s("bad \\x escape"),
          ~s("lone \\ud83d surrogate"),
          "\"raw\ncontrol\"",
          "nul",
          "{} trailing"
        ] do
      assert JSON.decode(bad) == {:error, :invalid_json}, "expected #{inspect(bad)} to fail"
    end
  end

  test "encodes maps with sorted keys, escaping strings" do
    assert JSON.encode(%{b: 1, a: [nil, true, "x\"y\n<"]}) ==
             ~S({"a":[null,true,"x\"y\n\u003c"],"b":1})

    assert JSON.encode(%{"t" => "\u0001"}) == ~S({"t":"\u0001"})
  end

  test "round-trips" do
    v = %{"url" => "https://example.com/?q=ü&x=\"1\"", "n" => 42, "l" => [1.5, false]}
    assert v |> JSON.encode() |> JSON.decode() == {:ok, v}
  end
end
