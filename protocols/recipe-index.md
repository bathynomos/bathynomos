# Indexes of recipes

An `index.toml` lists the [recipes](recipe.md) that one place publishes, in a
directory on a web server or on a drive. `bathynomos-recipe` reads it.
[ADR 0041](../docs/adr/0041-recipes.md#sources) describes the catalogues that a
player adds, and [ADR 0052](../docs/adr/0052-bathynomos-own-apps.md) the list of
BathynomOS's own apps. `bathynomos-library` checks and keeps both, and the page "Add"
shows them.

```toml
format = 1
name = "Example recipes"

[[recipe]]
id = "example-quest"
title = { en = "Example Quest", fr = "La Quête" }
type = "game"
revision = 3
processors = ["x86_64"]
file = "example-quest.bathynomos-recipe"
size = 40000
sha256 = "<64 hexadecimal digits>"
```

It is in UTF-8, at most 1 MiB. A key that is not below is an error, so a key
added later raises `format`. Texts, paths, ids and inline
tables follow the rules of recipes.

| Key | Meaning |
|---|---|
| `format` | `1`. A larger number needs a newer BathynomOS. |
| `name` | Who publishes the recipes, as the player reads it. |
| `number` | Only in the list of BathynomOS's own apps: from 1, higher in each version of the list. |

Each `[[recipe]]` has:

| Key | Meaning |
|---|---|
| `id`, `title`, `type`, `revision` | Those of the recipe. No two have the same `id`. A `type` other than `game` and `app` leaves its entry out and not the rest of the index, so a newer kind of program does not need another `format`. The console shows an [engine](recipe.md#engines), whose `id` has at most 32 characters, only while developer mode is on. |
| `processors` | Those of the recipe. The console leaves out an entry without its own; a name it does not know changes nothing else. |
| `file` | The path of its file, from the directory of the index. |
| `size`, `sha256` | The size of that file in bytes, and its SHA-256. |

## Where a catalogue is

The player gives its address, over `https` only:

| Address | Its index |
|---|---|
| `example.org` | `https://example.org/.well-known/bathynomos-recipes/index.toml` |
| `example.org/recipes` | `https://example.org/recipes/index.toml` |

The index is `application/toml`, and a recipe file `application/octet-stream`. The
console reads both whatever type the server gives them.

## BathynomOS's own apps

The list with a `number` holds apps only, whose ids all start with `bathynomos-`.
No other index has such an id, nor the word "BathynomOS" in its `name`. The console
trusts the list for its signature, not for its number: `index.toml.gpg`, beside
it, is a detached OpenPGP signature.

```sh
cargo run -p bathynomos-recipe-tool -- index --name BathynomOS --number <number> --output <directory> <directory>...
gpg --detach-sign --output <directory>/index.toml.gpg <directory>/index.toml
```
