![packagist-rust](banners/packagist-rust.png)

# packagist-rust

Publish and manage your Composer packages on [Packagist](https://packagist.org) from the terminal: submit a new package, force a re-crawl, and inspect what you have published. One native `packagist` binary. Your Packagist API token is stored locally in `~/.config/packagist.json`, so you only authenticate once.

```console
> packagist show jeffersongoncalves/packagist-cli --limit=3
  Name ...................................... jeffersongoncalves/packagist-cli
  Description . CLI tool to publish and manage Composer packages on Packagist via its API (submit, update, list, info).
  Repository ............. https://github.com/jeffersongoncalves/packagist-cli
+----------+------------+------+---------+
| Version  | Released   | PHP  | License |
+----------+------------+------+---------+
| dev-main | 2026-12-03 | ^8.3 | MIT     |
| 1.2.1    | 2026-12-03 | ^8.3 | MIT     |
| 1.2.0    | 2026-11-04 | ^8.3 | MIT     |
+----------+------------+------+---------+

   INFO  3 version(s) (of 10) for jeffersongoncalves/packagist-cli.
```

It replaces [packagist-cli](https://github.com/jeffersongoncalves/packagist-cli), the PHP version: same command, same options, same credentials file, no runtime to install.

## Install

**Scoop**

```console
scoop bucket add packagist-rust https://github.com/jeffersongoncalves/packagist-rust
scoop install packagist-rust
```

**winget**

```console
winget install JeffersonGoncalves.PackagistRust
```

**Cargo**

```console
cargo install jeffersongoncalves-packagist-rust
```

**Download**: grab the archive for your machine from [Releases](https://github.com/jeffersongoncalves/packagist-rust/releases) (`x86_64-pc-windows-msvc` for most PCs, `aarch64-pc-windows-msvc` for ARM) and put `packagist.exe` in a folder on your `PATH`. Linux (static musl) and macOS builds are there too.

Coming from packagist-cli? Run `composer global remove jeffersongoncalves/packagist-cli` first so the two `packagist` commands don't clash. Your stored credentials keep working.

## Authentication

Grab your API token from <https://packagist.org/profile/> and store it:

```console
packagist auth
# or non-interactively
packagist auth --username=you --token=xxxxxxxx
```

The token is written to `$XDG_CONFIG_HOME/packagist.json`, falling back to `~/.config/packagist.json` (`HOME`, then `USERPROFILE`), with `0600` permissions on Linux and macOS. It is sent as an `Authorization: Bearer` header, never in the URL.

| Flag | Description |
|------|-------------|
| `--username=` | Packagist username (skips the prompt) |
| `--token=` | Packagist API token (skips the prompt) |
| `--show` | Print the stored credentials (token masked) |
| `--forget` | Remove the stored credentials |

## Commands

### `submit`: register a new package

```console
packagist submit https://github.com/jeffersongoncalves/laravel-zero-support
# shorthand (assumed GitHub):
packagist submit jeffersongoncalves/laravel-zero-support
```

### `update`: force a re-crawl

```console
packagist update jeffersongoncalves/laravel-zero-support
# or by repository URL
packagist update https://github.com/jeffersongoncalves/laravel-zero-support
```

A package name is resolved to the repository URL Packagist has on file; unknown names fall back to GitHub.

### `list`: list a vendor's packages

```console
packagist list jeffersongoncalves
packagist list --vendor=jeffersongoncalves
# defaults to the authenticated username when omitted
packagist list
```

`list` is also what runs when you call `packagist` with no command.

### `info`: inspect a package

```console
packagist info jeffersongoncalves/laravel-zero-support
```

### `show`: list every published version

```console
packagist show jeffersongoncalves/filament-ban
# limit the number of versions shown
packagist show jeffersongoncalves/filament-ban --limit=10
```

### `self-update`: update the binary

```console
packagist self-update           # download the latest release and replace packagist
packagist self-update --check   # only check
```

If you installed with Scoop, winget or Cargo, update through them instead so they keep track of the version.

## Exit codes

| Code | |
|------|--|
| 0 | success (including "no packages found" / "no versions" warnings) |
| 1 | not authenticated, package not found, API or network error, or a usage error |

Colours are on in a terminal; `NO_COLOR=1` turns them off.

## Development

```console
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release      # target/release/packagist(.exe)
```

Releases: bump `version` in `Cargo.toml`, commit, then push a tag with the same version (`git tag 0.2.0 && git push origin 0.2.0`). The workflow builds every target, publishes the release with all archives, and updates the Scoop manifest.

## License

MIT. See [LICENSE.md](LICENSE.md).
