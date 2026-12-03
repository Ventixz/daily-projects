defmodule LinkShortener.HTTP.Request do
  @moduledoc "A parsed HTTP/1.x request."

  @type t :: %__MODULE__{
          method: String.t(),
          path: String.t(),
          query: String.t(),
          version: {non_neg_integer(), non_neg_integer()},
          headers: %{optional(String.t()) => String.t()},
          body: binary(),
          peer: :inet.ip_address() | nil
        }

  defstruct method: "GET",
            path: "/",
            query: "",
            version: {1, 1},
            headers: %{},
            body: "",
            peer: nil

  @spec header(t(), String.t(), term()) :: String.t() | term()
  def header(%__MODULE__{headers: h}, name, default \\ nil), do: Map.get(h, name, default)

  @doc "Media type of the body, lower-cased and without parameters."
  @spec content_type(t()) :: String.t()
  def content_type(req) do
    req
    |> header("content-type", "")
    |> String.split(";", parts: 2)
    |> hd()
    |> String.trim()
    |> String.downcase()
  end
end
