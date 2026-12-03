defmodule LinkShortener.StoreTest do
  # Shares the app's Mnesia tables, so not async.
  use ExUnit.Case, async: false
  alias LinkShortener.Store

  setup do
    Store.clear()
    :ok
  end

  test "create, lookup, stats" do
    assert {:ok, code, :created} = Store.create("https://example.com/1")
    assert code =~ ~r/\A[0-9A-Za-z]{7}\z/
    assert Store.lookup(code) == {:ok, "https://example.com/1"}

    assert {:ok, %{id: ^code, url: "https://example.com/1", hits: 0, created_at: t}} =
             Store.stats(code)

    assert abs(t - System.system_time(:second)) < 5
    assert Store.lookup("nope") == :error
    assert Store.stats("nope") == :error
  end

  test "the same URL maps to the same code (secondary index)" do
    {:ok, a, :created} = Store.create("https://example.com/same")
    assert {:ok, ^a, :existing} = Store.create("https://example.com/same")
    assert {:ok, b, :created} = Store.create("https://example.com/other")
    assert a != b
    assert Store.count() == 2
  end

  test "concurrent creates of one new URL store it exactly once" do
    url = "https://example.com/race"

    results =
      1..50
      |> Task.async_stream(fn _ -> Store.create(url) end, max_concurrency: 50)
      |> Enum.map(fn {:ok, {:ok, code, how}} -> {code, how} end)

    assert results |> Enum.map(&elem(&1, 0)) |> Enum.uniq() |> length() == 1
    assert Enum.count(results, &(elem(&1, 1) == :created)) == 1
    assert Store.count() == 1
  end

  test "aliases: first come, first served, also under contention" do
    assert {:ok, "mine", :created} = Store.create("https://example.com/a", alias: "mine")
    assert {:error, :alias_taken} = Store.create("https://example.com/b", alias: "mine")
    assert Store.lookup("mine") == {:ok, "https://example.com/a"}

    winners =
      1..20
      |> Task.async_stream(fn i ->
        Store.create("https://example.com/#{i}", alias: "contested")
      end)
      |> Enum.count(&match?({:ok, {:ok, "contested", :created}}, &1))

    assert winners == 1
  end

  test "an alias can point at a URL that already has a random code" do
    {:ok, random, :created} = Store.create("https://example.com/x")
    assert {:ok, "pretty", :created} = Store.create("https://example.com/x", alias: "pretty")
    assert Store.lookup(random) == Store.lookup("pretty")
  end

  test "hit counters are atomic under concurrency" do
    {:ok, code, _} = Store.create("https://example.com/count")

    1..2000
    |> Task.async_stream(fn _ -> Store.hit(code) end, max_concurrency: 64)
    |> Stream.run()

    assert {:ok, %{hits: 2000}} = Store.stats(code)
  end

  test "delete removes the link and its counter" do
    {:ok, code, _} = Store.create("https://example.com/del")
    Store.hit(code)
    assert Store.delete(code) == :ok
    assert Store.lookup(code) == :error
    # Re-creating the URL must not find a stale index entry.
    assert {:ok, _new, :created} = Store.create("https://example.com/del")
  end
end
