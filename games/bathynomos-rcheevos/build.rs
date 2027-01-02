//! Compiles `rcheevos`.

use std::{fs, io};

const DIRECTORIES: [&str; 4] = [
    "rcheevos/src",
    "rcheevos/src/rapi",
    "rcheevos/src/rcheevos",
    "rcheevos/src/rhash",
];

/// The digests of games that are left out: those of the Nintendo 3DS, for which the service
/// has no list, and of MS-DOS.
const LEFT_OUT: [&str; 2] = ["RC_HASH_NO_ENCRYPTED", "RC_HASH_NO_ZIP"];

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=rcheevos");
    let mut build = cc::Build::new();
    build
        .include("rcheevos/include")
        .include("rcheevos/src")
        .warnings(false);
    for part in LEFT_OUT {
        build.define(part, None);
    }
    for directory in DIRECTORIES {
        for entry in fs::read_dir(directory)? {
            let path = entry?.path();
            if path.extension() == Some("c".as_ref()) {
                build.file(path);
            }
        }
    }
    build.compile("rcheevos");
    Ok(())
}
