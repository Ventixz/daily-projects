defmodule LinkShortener.ClusterTest do
  @moduledoc """
  Two named nodes: `a` owns the tables, `b` joins and replicates them. Writes on
  either node are visible on both, and `b` keeps serving reads after `a` dies.
  """
  use ExUnit.Case, async: true
  alias LinkShortener.{Store, TestPeer}

  @moduletag timeout: 120_000

  defp named(name) do
    TestPeer.start(%{
      name: :"#{name}#{System.unique_integer([:positive])}",
      host: ~c"127.0.0.1",
      longnames: true
    })
  end

  test "a second node joins, replicates, and survives the first" do
    dir_a = TestPeer.tmp_dir("a")
    dir_b = TestPeer.tmp_dir("b")
    on_exit(fn -> File.rm_rf!(dir_a) && File.rm_rf!(dir_b) end)

    {a, node_a} = named("a")
    {b, node_b} = named("b")
    assert TestPeer.call(b, :net_kernel, :connect_node, [node_a])

    :ok = TestPeer.call(a, Store, :start, [[storage: :disc_copies, dir: dir_a]])

    {:ok, before, :created} =
      TestPeer.call(a, Store, :create, ["https://example.com/before-join"])

    # b joins with its own disc replica.
    :ok = TestPeer.call(b, Store, :start, [[storage: :disc_copies, dir: dir_b, join: node_a]])

    # Data written before the join was copied over…
    assert TestPeer.call(b, Store, :lookup, [before]) == {:ok, "https://example.com/before-join"}
    # …and b's replica is local, not a remote read.
    assert TestPeer.call(b, :mnesia, :table_info, [:link, :where_to_read]) == node_b

    # Writes on b replicate to a, including dedup via the index.
    {:ok, from_b, :created} = TestPeer.call(b, Store, :create, ["https://example.com/from-b"])
    assert TestPeer.call(a, Store, :lookup, [from_b]) == {:ok, "https://example.com/from-b"}

    assert {:ok, ^from_b, :existing} =
             TestPeer.call(a, Store, :create, ["https://example.com/from-b"])

    # Counters from both nodes add up.
    TestPeer.call(a, Store, :hit, [before])
    TestPeer.call(b, Store, :hit, [before])
    assert {:ok, %{hits: 2}} = TestPeer.call(a, Store, :stats, [before])

    # Kill a: b still has everything.
    :peer.stop(a)
    assert TestPeer.call(b, Store, :lookup, [before]) == {:ok, "https://example.com/before-join"}
    assert {:ok, %{hits: 2}} = TestPeer.call(b, Store, :stats, [before])

    assert {:ok, _, :created} =
             TestPeer.call(b, Store, :create, ["https://example.com/after-a-died"])

    :peer.stop(b)
  end
end
