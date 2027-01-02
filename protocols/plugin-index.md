# Repositories of plugins

A `plugins.toml` lists the [plugins](../docs/adr/0117-plugins-of-the-preparation-tool.md)
of the preparation tool that one place publishes, beside their archives.
`bathynomos-plugin-repository` reads it for the app, in developer mode.
[ADR 0121](../docs/adr/0121-repositories-of-plugins.md) says why it is so.

```toml
format = 1
name = "Example plugins"

[[plugin]]
id = "zip-game"
name = "Zip archives"
version = "1.0.0"
systems = ["windows-x86_64", "linux-x86_64"]
file = "zip-game.bathynomos-plugin"
size = 40000
sha256 = "<64 hexadecimal digits>"
```

It is in UTF-8, at most 1 MiB. A key that is not below is an error, so a key added
later raises `format`.

| Key | Meaning |
|---|---|
| `format` | `1`. A larger number needs a newer app. |
| `name` | The name of the repository, as the player reads it: at most 60 characters. |

Each `[[plugin]]` has:

| Key | Meaning |
|---|---|
| `id`, `name`, `version` | Those of its `plugin.toml`. No two have the same `id`, and an archive that holds another one is refused. |
| `systems` | The keys of its `exec`. The app shows a plugin without its own system, and does not install it. |
| `file` | The name of the archive, of letters, digits, `-`, `_` and `.`, ending in `.bathynomos-plugin`. |
| `size`, `sha256` | The size of the archive in bytes, and its SHA-256. |

A plugin is updated when its `sha256` changes, whatever its version says.

## Where a repository is

The player gives its address, over `https` only:

| Address | Its files |
|---|---|
| `example.org/plugins` | `https://example.org/plugins/plugins.toml`, and the archives beside it |
| `github.com/owner/name` | The assets of the release whose tag is `plugins`, in that repository |

A release is replaced in place: first the archives, then `plugins.toml`. An app that
reads it in between finds an archive that is not the one of the list, installs
nothing, and tries again at the next check.

A private repository of GitHub is read with an access key of the player, which needs
no more than to read the contents of that repository.
