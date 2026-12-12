# Template: the release workflow fills in __VERSION__ and __SHA256_DMG__.
# Homebrew cask for Wally. To offer it from your own tap, put this file at Casks/wally.rb
# in a repository named homebrew-wally; people then run
# `brew install --cask swamimishra/wally/wally`.
cask "wally" do
  version "__VERSION__"
  sha256 "__SHA256_DMG__"

  url "https://github.com/swamimishra/wally/releases/download/v#{version}/Wally-#{version}-macos-universal.dmg"
  name "Wally"
  desc "Daily wallpaper app with no ads and 0 MB idle RAM"
  homepage "https://github.com/swamimishra/wally"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: ">= :big_sur"

  app "Wally.app"

  zap trash: [
    "~/Library/Application Support/wally",
    "~/Library/LaunchAgents/io.github.swamimishra.wally.update.plist",
  ]
end
