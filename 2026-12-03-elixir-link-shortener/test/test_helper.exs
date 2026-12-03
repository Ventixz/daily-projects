# The cluster test needs epmd (the Erlang port mapper) for named nodes.
{_, 0} = System.cmd("epmd", ["-daemon"])
Code.require_file("support.exs", __DIR__)
ExUnit.start()
