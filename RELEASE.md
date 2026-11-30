# Publishing a release

Downloads live in [GitHub Releases](https://github.com/simpsoka/zigzag/releases).
The README uses a stable `releases/latest/download/ZigZag.dmg` link for the
Mac download; every release includes that filename, a versioned DMG, and
`SHA256SUMS.txt`. GitHub Actions attach the Windows installer and zip and
the Linux tarball to the same release — one release page and one source tag
for all platforms.
Build products stay in the ignored `dist/` directory, outside Git history.

## Mac

### One-time setup

Install Rust, Xcode command line tools, and the [GitHub CLI](https://cli.github.com/).
Run `gh auth login` for an account with write access to `simpsoka/zigzag`.
Set up your Developer ID certificate and the `zigzag-notary` keychain profile
as described in the README's **Mac app** section. Signing credentials stay in
your Mac's keychain.

### Publish

1. Update `version` in `Cargo.toml` and regenerate `Cargo.lock` with Cargo.
   If the lockfile changes, regenerate `THIRD-PARTY-NOTICES.md` with
   `packaging/licenses/generate.sh`.
2. Add `packaging/releases/<version>.md` with the release notes and update
   `CHANGELOG.md`.
3. Test the app, commit all changes, and push `main` to GitHub.
4. Run:

   ```sh
   bash packaging/macos/publish-release.sh
   ```

The command builds a universal, signed, notarized DMG, verifies it, runs
the app in it (`packaging/macos/smoke-test.sh`: it has to start on Apple
Silicon and Intel, plan a stitch and draw its window), runs the tests and
the updater's trial install, tags the pushed commit, uploads the assets to a draft release, then publishes it as
the latest release. It requires a clean checkout on `main` with `origin`
pointing to this repository. It never replaces an existing release or tag.

To publish a DMG already built from the current commit:

```sh
bash packaging/macos/publish-release.sh --existing
```

Only use `--existing` when `dist/ZigZag-<version>.dmg` was built from the
current source. It verifies the image and Apple's notarization ticket, but
cannot establish which source commit produced an existing binary.

If an upload fails, the release stays a draft. Finish uploading the two DMGs
and `SHA256SUMS.txt` in GitHub's release editor before publishing it. If only
the tag was pushed, create the release from that tag in GitHub. The script
deliberately refuses to overwrite either.

## Updates and Homebrew

Nothing extra is published for either.

**In-app updates.** From 0.1.3, ZigZag reads the latest release through
GitHub's API and offers it when its tag is a later version than the copy
that's running. What it reads is what the script above publishes: the tag
(`vX.Y.Z`), the release notes (shown in the update window), and on a Mac
`ZigZag-X.Y.Z.dmg` with `SHA256SUMS.txt`. Keep those names. A draft or a
prerelease is never offered, so a release can be staged without anyone
being told.

A Mac installs an update only if the download matches `SHA256SUMS.txt` and
the app in it is signed by the same Developer ID team as the copy doing
the updating. So a release has to be built with `--release` (signed), as
the script does; one that isn't would be refused by every signed copy.

A release can be signed and still not work. From 0.1.15 a Mac also:

- runs the new copy once before installing it, without a window
  (`ZigZag.app/Contents/MacOS/zigzag-studio --self-check`), and installs it
  only if it starts, plans a stitch and says so, and is for a macOS no
  newer than the Mac's (`LSMinimumSystemVersion`);
- keeps the version it replaced for a fortnight, beside the app in
  `.ZigZag-previous`, and offers **Go Back to X.Y.Z** in ZigZag › Check
  for Updates;
- puts that version back by itself if the new one quits within two
  minutes of first opening without having drawn its window, says so, and
  stops offering that release unasked (Check for Updates still does).

These are done by the copy doing the updating, so they begin with updates
*from* 0.1.15. Never remove `--self-check` from the studio: a copy that
doesn't answer it is one no later ZigZag will install.

To try the whole install, and going back, without a release:

```sh
bash packaging/macos/test-update.sh
```

It makes a pretend installed ZigZag and a pretend release 99.0.0 in a
scratch folder and has the updater install one over the other. It touches
nothing else.

And the put-back, with a real app that quits as it starts:

```sh
bash packaging/macos/test-put-back.sh
```

A ZigZag window opens for a few seconds (the old app, back in place and
saying the update didn't open) and closes by itself, leaving its picture
at `dist/put-back.png`. It runs with a scratch home folder.

### Pulling a bad release

When a release that's out turns out to be broken, in this order:

1. **Stop it being offered.** Mark it a prerelease:

   ```sh
   gh release edit vX.Y.Z --repo simpsoka/zigzag --prerelease
   ```

   ZigZag asks GitHub for the latest release and takes no prerelease, and
   GitHub's "latest" is the newest release that's neither a draft nor a
   prerelease, so copies that haven't updated go back to being told
   they're up to date, and the README's `releases/latest/download/ZigZag.dmg`
   link serves the release before. Check both:

   ```sh
   gh api repos/simpsoka/zigzag/releases/latest --jq .tag_name
   cargo test --features gui --bin zigzag-studio -- --ignored --exact update::tests::reads_the_latest_release_on_github
   ```

   The first should name the release before. Don't delete the release or
   its tag: the files stay downloadable for looking into what went wrong,
   and the version number is never used again.
2. **Point Homebrew back** at the release before, with its checksum from
   that release's `SHA256SUMS.txt`:

   ```sh
   bash packaging/homebrew/update-cask.sh <previous version> <sha256>
   ```

3. **Tell people who have it how to go back.** On a Mac that updated from
   0.1.15 or later: ZigZag › Check for Updates › Go Back to X.Y.Z (kept
   for a fortnight). If it won't open at all it has usually gone back by
   itself. Otherwise: download the release before from its page
   (`https://github.com/simpsoka/zigzag/releases/tag/vX.Y.Z`) and drag it
   over the one in Applications. Windows: run the earlier installer over
   it. Documents and settings are read by the earlier version as they
   are; nothing needs undoing.
4. **Fix it in a new version** (X.Y.Z+1) and publish as usual. Nobody is
   ever moved to a lower version by an update, so people on the bad one
   stay there until this is out. The pulled release stays a prerelease.

**Homebrew.** `brew install --cask simpsoka/zigzag/zigzag` installs from the
public tap [simpsoka/homebrew-zigzag](https://github.com/simpsoka/homebrew-zigzag),
which is already created and initialized. The publish script points its
cask at each release (`packaging/homebrew/update-cask.sh`). The one-time
repository setup is recorded here for reference; it does not need to be
repeated:

```sh
brew install gh
gh auth login
gh repo create simpsoka/homebrew-zigzag --public \
    --description "Homebrew tap for ZigZag, the machine embroidery editor"
```

and, to fill it in for a release that's already out:

```sh
bash packaging/homebrew/update-cask.sh <version> <sha256 of ZigZag-<version>.dmg>
```

Use a **published** version and its checksum from that release's
`SHA256SUMS.txt`, even if the working tree is already on the next version.
Add `--print` to preview the cask without publishing it. Releases before
0.1.3 aren't marked as self-updating, so Homebrew can upgrade them normally.

Check the published cask without installing or replacing the app:

```sh
brew tap simpsoka/zigzag
brew info --cask simpsoka/zigzag/zigzag
brew fetch --cask simpsoka/zigzag/zigzag
```

If Homebrew refuses to load an untrusted cask, review
`Casks/zigzag.rb` in the tap first. To allow that cask on this computer,
run `brew trust --cask simpsoka/zigzag/zigzag`, then repeat the checks.
This trusts only the ZigZag cask, not every package in the tap.

Future runs of `publish-release.sh` update the tap after the new release
is published. To upgrade an existing installation through Homebrew,
including versions with the in-app updater, use
`brew upgrade --cask --greedy simpsoka/zigzag/zigzag`.

## Windows

The Windows installer and zip are built by
`.github/workflows/windows-release.yml` on GitHub Actions. Nothing needs to
run on a Windows machine locally.

The workflow fires once the GitHub release is **published** (the Mac flow
above flips the draft to published on its last step). On the
`windows-latest` runner it builds
`ZigZag-<version>-x86_64-windows-setup.exe` (the installer) and
`ZigZag-<version>-x86_64-windows.zip`, and uploads them alongside the DMGs
on the same release — plus a `SHA256SUMS-windows.txt` file.

Both hold `ZigZag.exe` (the studio), `zigzag-cli.exe`, `zigzag-mcp.exe`,
`LICENSE`, `NOTICE`, `THIRD-PARTY-NOTICES.md`, and a short `README.txt`.
The binaries statically link the MSVC runtime, so users don't need the
Visual C++ redistributable.

The installer is [Inno Setup](https://jrsoftware.org/isinfo.php), from
`packaging/windows/installer.iss`. It installs for the current user without
administrator rights (`%LOCALAPPDATA%\Programs\ZigZag`; `/ALLUSERS` on its
command line installs for everyone), adds the Start menu shortcut, the
`zigzag://` link and ZigZag in *Open with* for SVG and stitch files, and
offers a desktop shortcut and `zigzag-cli` on the PATH. Before anything is
uploaded the workflow installs it on the runner, checks the files, the PATH
and the link, and uninstalls it again, so a broken installer fails the run
instead of reaching the release.

### Signing

Without signing, Windows SmartScreen warns on first run (*More info* →
*Run anyway*). The workflow signs the three executables and the installer
with [Azure Artifact Signing](https://learn.microsoft.com/azure/artifact-signing/)
as soon as the repository has these settings (Settings › Secrets and
variables › Actions), and builds unsigned files until then:

| Kind | Name | Value |
| --- | --- | --- |
| Variable | `AZURE_SIGNING_ACCOUNT` | The Artifact Signing account's name. Setting it turns signing on. |
| Variable | `AZURE_SIGNING_PROFILE` | The certificate profile's name. |
| Variable | `AZURE_SIGNING_ENDPOINT` | The account's region endpoint, for example `https://eus.codesigning.azure.net/`. |
| Secret | `AZURE_CLIENT_ID` | The app registration the workflow signs in as. |
| Secret | `AZURE_TENANT_ID` | Its directory (tenant). |
| Secret | `AZURE_SUBSCRIPTION_ID` | The subscription the signing account is in. |

One-time setup in the Azure portal:

1. Create an Artifact Signing account (Basic), complete identity
   validation, and create a **Public Trust** certificate profile.
2. Create an app registration and give it a federated credential for
   GitHub Actions: organization `simpsoka`, repository `zigzag`, entity
   type **Environment**, environment `windows-release` (the workflow's job
   runs in that environment so one credential covers every release tag and
   manual run). No password is stored: GitHub signs in with OpenID Connect.
   GitHub's subject for this repository carries the owner's and the
   repository's numeric ids
   (`repo:<owner>@<id>/<repo>@<id>:environment:windows-release`); if Azure
   refuses the sign-in, compare the subject in its error with the
   credential's.
3. On the certificate profile, give that app the **Artifact Signing
   Certificate Profile Signer** role.

A signed download names its publisher at once; SmartScreen can still warn
until enough people have downloaded ZigZag for Windows to trust it, which
carries over from one release to the next. The workflow fails if signing is
on and any of the four files comes out without a valid signature.

To check the Windows UI before a release, build on the Mac and open the
result in a Windows 11 ARM VM (Parallels, or UTM for free):

```sh
packaging/windows/build-from-mac.sh                 # arm64, runs natively in the VM
packaging/windows/build-from-mac.sh --x64           # the release's target, emulated on ARM
packaging/windows/build-from-mac.sh --to ~/Shared   # also copy to the VM's shared folder
```

It cross-compiles with `cargo-xwin` (`brew install llvm lld`,
`cargo install --locked cargo-xwin`) into `dist/ZigZag-dev-<arch>-windows/`.
The first run downloads Microsoft's CRT and Windows SDK (about 1 GB) and
asks you to accept their license. These builds lack the icon and version
resources, which `build.rs` compiles in only on Windows. Check them at 100%,
125% and 150% display scaling, in light and dark mode.

### Rebuild without re-tagging

Use the workflow's `workflow_dispatch` entry from the Actions tab: enter the
existing tag (for example `v0.1.0`) and run it. The installer, zip and
checksum file on the release are replaced in place
(`gh release upload --clobber`). Use this to retry a failed build, or to
produce Windows downloads for a Mac release that shipped without them.
Every run checks out the requested tag, including manual retries, so the
Windows and Mac binaries come from the same source. Only the installer
script and `README.txt` come from the commit the workflow runs at, which is
how a tag from before the installer existed gets one.

### If the Mac flow never publishes the release

Dispatch the Windows workflow manually with the tag. It creates the release
as a draft if it isn't there yet, uploads the installer and zip, and leaves it draft so
the Mac flow can finish it later (or so you can publish it by hand).

### Regenerate the Windows icon

The committed `.ico` is a snapshot of `packaging/macos/AppIcon.png` at the
sizes Windows uses. To regenerate it after changing the PNG:

```sh
bash packaging/windows/make-icon.sh    # needs Python + Pillow
```

The CI workflow regenerates the `.ico` every build too, so a stale commit is
harmless as long as the source PNG is up to date.

## Linux

`.github/workflows/linux-release.yml` builds the editor, CLI, and MCP bridge
with `gui,ble` from the published release tag. It runs on `ubuntu-24.04`
inside an Ubuntu 22.04 container, keeping the glibc requirement at 2.35.
The first supported architecture is x86-64 (`x86_64-unknown-linux-gnu`).

The workflow uploads `ZigZag-<version>-x86_64-linux.tar.gz` and
`SHA256SUMS-linux.txt`. The archive includes all three executable files,
licenses, dependency notices, and Linux installation instructions. Before
uploading, it extracts the archive, checks shared libraries, tests CLI
conversion and import, initializes the headless MCP bridge, and launches
the graphical editor under Xvfb with software OpenGL to capture a screenshot.
The screenshot and logs are saved as a separate Actions artifact.

To add Linux binaries to an existing release or retry a build:

```sh
gh workflow run linux-release.yml --ref main -f tag=v0.1.3 -f publish=true
```

The release must already exist. The build always checks out its tag, while
the packaging scripts come from the workflow revision, so it can also
build releases made before this workflow existed. Re-running replaces only
the Linux archive and checksum file. Set `publish=false` to build and test
without uploading to the release; the archive remains an Actions artifact.

## Verify a download

Download a DMG and `SHA256SUMS.txt` from the same release, then run:

```sh
shasum -a 256 --ignore-missing -c SHA256SUMS.txt
```

The two DMG filenames contain identical bytes; either can be used to install.

For the Windows installer and zip:

```sh
shasum -a 256 --ignore-missing -c SHA256SUMS-windows.txt   # on Mac or Linux
certutil -hashfile ZigZag-<version>-x86_64-windows-setup.exe SHA256   # on Windows
```

For the Linux tarball, download its checksum file alongside it and run:

```sh
sha256sum --check SHA256SUMS-linux.txt
```
