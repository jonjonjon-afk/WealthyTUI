# Releasing

Release tags use `v<MAJOR>.<MINOR>.<PATCH>`, for example `v0.1.3`. The launch update check reads
GitHub's `releases/latest` tag and accepts `v0.1.3`, `0.1.3`, `wealthytui-v0.1.3` and
`wealthytui-0.1.3`; prefixed forms are kept so an older convention cannot silently disable the
`[Update Available]` button. Prerelease tags are only offered to prerelease builds, and unrelated
tags are ignored.

## Steps

1. Bump `Cargo.toml` and `Cargo.lock` to the release version. The update check compares the release
   tag against the version compiled into the running binary.
2. Run `make check`.
3. Build and install locally:

   ```bash
   cargo build --release
   install -m 0755 target/release/wealthytui ~/.local/bin/wealthytui
   wealthytui --version
   ```

4. Commit the version bump and any README or screenshot updates.
5. Tag and push:

   ```bash
   git tag -a vX.Y.Z -m "WealthyTUI X.Y.Z"
   git push origin master
   git push origin vX.Y.Z
   ```

6. Attach the Linux binary:

   ```bash
   cp target/release/wealthytui wealthytui-X.Y.Z-linux-x86_64
   sha256sum wealthytui-X.Y.Z-linux-x86_64
   gh release create vX.Y.Z wealthytui-X.Y.Z-linux-x86_64 \
     --title "WealthyTUI X.Y.Z" --notes-file release-notes.md --latest
   ```

7. Verify the published release:

   ```bash
   gh release view vX.Y.Z --json tagName,isDraft,isPrerelease,assets,url
   curl -s https://api.github.com/repos/jonjonjon-afk/WealthyTUI/releases/latest
   gh release download vX.Y.Z -p wealthytui-X.Y.Z-linux-x86_64
   sha256sum wealthytui-X.Y.Z-linux-x86_64
   ./wealthytui-X.Y.Z-linux-x86_64 --version
   ```

8. Confirm the push CI run is green on Linux and Windows.

There is no Windows asset yet; build from source until one is published.
