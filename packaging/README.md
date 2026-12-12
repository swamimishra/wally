# Packaging

Files that turn a Wally release into packages for app stores and package managers.

| Folder | What it is | Status |
| :--- | :--- | :--- |
| `linux/` | Menu entry (`wally.desktop`) used by the `.deb` and `.tar.gz` downloads | Used in every release |
| `macos/` | `Info.plist` for `Wally.app` | Used in every release |
| `winget/` | Windows Package Manager manifests (`winget install SwamiMishra.Wally`) | Ready, not submitted |
| `homebrew/` | Homebrew cask (`brew install --cask ...`) | Ready, not submitted |
| `flatpak/` | Flatpak manifest and AppStream metadata | Ready to build and test, not yet submitted to Flathub |

## How releases are published

Releases publish themselves. When a pull request that raises `version` in the root `Cargo.toml` is merged into `main`, `.github/workflows/auto-release.yml` checks whether the tag `v<version>` exists. If it doesn't, it builds every download with `release.yml`, creates the tag on that commit, and publishes the GitHub Release with that version's section of `CHANGELOG.md` as the notes. If the tag already exists, nothing happens, so a version is only ever released once. It runs entirely inside GitHub Actions with the workflow's own token.

To release a new version:

1. Move the `## [Unreleased]` notes in `CHANGELOG.md` under a new `## [x.y.z] - YYYY-MM-DD` heading.
2. Raise `version` in `Cargo.toml` to `x.y.z`.
3. Merge the pull request. The release appears on GitHub's Releases page once the builds finish.

After publishing, `.github/workflows/check-release.yml` downloads the new release on real macOS and Linux machines, checks the files against `SHA256SUMS.txt`, installs them and runs a real update that sets the wallpaper. You can also run it by hand from the Actions tab for any tag.

## How the files are filled in

The winget, Homebrew and Flatpak files are templates with `__VERSION__` and `__SHA256_...__` placeholders. When a release is built, `.github/workflows/release.yml` runs `render-manifests.sh` with the new downloads and uploads the filled-in files as the **install-manifests** artifact on that workflow run. Nothing is sent anywhere automatically.

To fill them in by hand:

```bash
packaging/render-manifests.sh 0.5.1 path/to/release-downloads out/
```

## What submitting would involve

Each of these is a separate step for the project owner, after a release is published on GitHub.

### winget (Windows)

1. Download the **install-manifests** artifact from the release's workflow run.
2. Fork [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) and copy `winget/manifests/s/SwamiMishra/Wally/<version>/` into the same path.
3. Optionally check it on Windows: `winget validate <folder>` and `winget install --manifest <folder>`.
4. Open a pull request. Microsoft's bots scan the installer and a moderator reviews it; this usually takes a few days. Later versions can be sent the same way, or with the `wingetcreate update` tool.

The installer isn't code-signed, so SmartScreen may warn during review and for users. Signing is optional for winget.

### Homebrew (macOS)

Homebrew's main cask list expects apps to be signed and notarized by Apple and to be reasonably well known, and Wally's macOS app isn't notarized yet. The simple route is your own tap:

1. Create a public repository named `homebrew-wally` under your GitHub account.
2. Put the filled-in `homebrew/Casks/wally.rb` at `Casks/wally.rb` in it.
3. People install with `brew install --cask swamimishra/wally/wally`. Update the file for each release.

Because the app isn't notarized, macOS will still ask people to confirm the first time they open it.

### Flathub (Linux)

Inside Flatpak's sandbox, Wally sets the wallpaper through the desktop's wallpaper portal (`org.freedesktop.portal.Wallpaper`), as Flathub expects. The desktop may ask once to allow it. Nothing has been submitted yet. To submit:

1. Build and test locally with `flatpak-builder` (see the comment at the top of the manifest).
2. Open a pull request to [flathub/flathub](https://github.com/flathub/flathub) with the manifest, following Flathub's submission guide. Reviewers check the metadata, permissions and that the app builds.
3. After approval, Flathub creates a repository for the app that you maintain for future versions.
