defmodule LinkShortener.PersistenceTest do
  @moduledoc """
  disc_copies tables survive a restart. Each "restart" is a brand-new BEAM node
  pointed at the same Mnesia directory.
  """
  use ExUnit.Case, async: true
  alias LinkShortener.{Store, TestPeer}

  @moduletag timeout: 120_000

  defp boot(dir) do
    {pid, _node} = TestPeer.start()
    :ok = TestPeer.call(pid, Store, :start, [[storage: :disc_copies, dir: dir]])
    pid
  end

  test "links and hit counts survive a clean restart" do
    dir = TestPeer.tmp_dir("clean")
    on_exit(fn -> File.rm_rf!(dir) end)

    p1 = boot(dir)
    {:ok, code, :created} = TestPeer.call(p1, Store, :create, ["https://example.com/persist"])

    {:ok, "kept", :created} =
      TestPeer.call(p1, Store, :create, ["https://example.com/k", [alias: "kept"]])

    for _ <- 1..3, do: TestPeer.call(p1, Store, :hit, [code])
    :stopped = TestPeer.call(p1, :mnesia, :stop, [])
    :peer.stop(p1)

    p2 = boot(dir)
    assert TestPeer.call(p2, Store, :lookup, [code]) == {:ok, "https://example.com/persist"}
    assert TestPeer.call(p2, Store, :lookup, ["kept"]) == {:ok, "https://example.com/k"}
    assert {:ok, %{hits: 3}} = TestPeer.call(p2, Store, :stats, [code])
    # The secondary index was rebuilt too.
    assert {:ok, ^code, :existing} =
             TestPeer.call(p2, Store, :create, ["https://example.com/persist"])

    :peer.stop(p2)
  end

  test "committed writes survive the VM being killed (log replay)" do
    dir = TestPeer.tmp_dir("crash")
    on_exit(fn -> File.rm_rf!(dir) end)

    p1 = boot(dir)
    {:ok, code, :created} = TestPeer.call(p1, Store, :create, ["https://example.com/crash"])
    # Mnesia appends each commit to its transaction log (LATEST.LOG) before
    # returning; table files are only rewritten later. Kill the VM right away:
    # on the next start Mnesia must replay the log.
    Process.unlink(p1)
    ref = Process.monitor(p1)
    catch_exit(TestPeer.call(p1, :erlang, :halt, [137]))
    assert_receive {:DOWN, ^ref, :process, _, _}, 10_000

    p2 = boot(dir)
    assert TestPeer.call(p2, Store, :lookup, [code]) == {:ok, "https://example.com/crash"}
    :peer.stop(p2)
  end
end
