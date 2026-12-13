cask "vento" do
  version "0.3.1"
  sha256 "03384394bfff3fa5a9d4f938965c28c5a5e4c6c1575b1e27d0e704249b37bb9a"

  url "https://github.com/fathialamre/vento/releases/download/v#{version}/vento-#{version}-macos-arm64.dmg"
  name "Vento"
  desc "Menu bar wheel of quick actions for dragged files"
  homepage "https://fathialamre.github.io/vento/"

  livecheck do
    url :url
    strategy :github_latest
  end

  auto_updates true
  depends_on arch: :arm64
  depends_on macos: :ventura

  app "Vento.app"

  uninstall quit: "io.github.fathialamre.vento"

  zap trash: "~/Library/Application Support/vento"
end
