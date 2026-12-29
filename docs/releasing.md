# Making a release

CI builds and tests a release, and never signs it: the keys belong to the project owner, who also decides when there is one. [ADR 0060](adr/0060-releases-signed-outside-ci.md) says why.

## Once: make the keys

Do this on a computer you trust, in your home directory and never in the repository. Keep a copy of the folder offline: a console accepts nothing signed with another key, so a lost key means installing every console again.

```sh
mkdir -m 0700 ~/bathynomos-keys ~/bathynomos-keys/update
gpg --homedir ~/bathynomos-keys/update --quick-generate-key "BathynomOS releases" ed25519 sign never
openssl req -x509 -newkey rsa:2048 -days 3650 -subj "/CN=BathynomOS releases" \
    -keyout ~/bathynomos-keys/boot-key.pem -out ~/bathynomos-keys/boot-certificate.pem
```

Both ask for a passphrase. Then propose the public half of the first key, and nothing else, in a pull request. In the repository:

```sh
mkdir -p image/release-key
gpg --homedir ~/bathynomos-keys/update --export --output image/release-key/update.pgp
```

## Once: let everyone read the sources

The licences of what BathynomOS contains ask for its sources to be public ([sources.md](sources.md)). GitHub creates their package as private. On the [page of its settings](https://github.com/orgs/bathynomos/packages/container/bathynomos%2Fsources/settings), under "Danger Zone", change the visibility to public. A release stops until it is.

## Once: freeze the saves

Before the first release, once no change to an engine or a core is left to merge, write the [kept saves](../crates/bathynomos-test-save/saves/README.md) again, merge them, and release from there. No later release writes them again.

## Once: register the address of catalogues

A catalogue without a path in its address is at `/.well-known/bathynomos-recipes/` ([ADR 0053](adr/0053-catalogues-for-every-player.md#easy-to-add)). Before the first release, ask for that name as the [registry](https://www.iana.org/assignments/well-known-uris/) says:

- URI suffix: `bathynomos-recipes`
- Change controller: the BathynomOS project, https://github.com/bathynomos
- Specification document: https://github.com/bathynomos/bathynomos/blob/main/protocols/recipe-index.md
- Status: provisional
- Related information: a directory, which holds `index.toml` and the files that it names; `https` only

If another name is asked for, change it before the release.

## Each time

1. **Rehearse.** Start the workflow `release` on `main` with the version, as `1.2.0`, and leave "rehearsal" ticked. It publishes nothing.
2. **Prepare.** Start it again without "rehearsal". It builds the version for both processors, plays the scenarios, publishes the sources, and leaves the files in a draft release.
3. **Sign.** On Linux, in this repository at the commit that the draft names, with systemd 257 or later, cryptsetup, OpenSSL, erofs-utils, mtools, GnuPG and zstd installed:

   ```sh
   gh release download v1.2.0 --dir out/draft
   cargo xtask release sign 1.2.0 out/draft out/signed \
       --boot-key ~/bathynomos-keys/boot-key.pem \
       --boot-certificate ~/bathynomos-keys/boot-certificate.pem \
       --update-key ~/bathynomos-keys/update
   gh release upload v1.2.0 --clobber out/signed/*
   ```

   It asks for the passphrase of the boot key once to check it, then for each signature, and refuses files that do not belong together. If it stops, run it again: `out/draft` is left as it was. Where a tool is not found although it is installed, as `veritysetup` on Debian, add `/usr/sbin` to the `PATH`.

4. **Publish.** Write the notes of the draft on GitHub, keep its link to the sources, then publish it as the latest release. Consoles find it within a day.

A published version is never changed: a mistake is repaired by the next one.
