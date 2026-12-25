# Store of the tests

What the `store` scenario installs, signs in to and plays from, in a virtual machine. `cargo xtask
test-program` writes it in `out/program/store`:

- `image`: the list that stands for that of the image, signed by a key made for the run, with
  `recipe.toml` alone;
- `release`: what the harness serves in place of GitHub, which is the program of the store,
  `crates/hearth-test-store`, and the pages on which a player signs in.

`sign-in.html` wants the code of the test server typed in a field, then a click on a button, which
opens `signed-in.html` in a window of its own, as the pages of some stores do. The server is in the
harness, on `TEST_STORE_ADDRESS` in the network of the guest, and has the Windows test game.
