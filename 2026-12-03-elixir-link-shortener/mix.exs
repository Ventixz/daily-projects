defmodule LinkShortener.MixProject do
  use Mix.Project

  def project do
    [
      app: :link_shortener,
      version: "0.1.0",
      elixir: "~> 1.14",
      start_permanent: Mix.env() == :prod,
      deps: []
    ]
  end

  def application do
    [
      extra_applications: [:logger, :crypto],
      # Loaded but not auto-started: Store.start/1 must point Mnesia at its
      # directory and create the disc schema *before* Mnesia starts.
      included_applications: [:mnesia],
      mod: {LinkShortener.Application, []}
    ]
  end
end
