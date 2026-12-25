//! A ZArchive (`.wua`) whose blocks are stored as they are, which the format allows for those
//! that do not get smaller.

use std::collections::{BTreeMap, VecDeque};

use anyhow::{Context as _, ensure};
use sha2::{Digest as _, Sha256};

const BLOCK: usize = 64 * 1024;
const BLOCKS_IN_RECORD: usize = 16;
const FILE: u32 = 1 << 31;
const VERSION: u32 = 0x61BF_3A01;
const MAGIC: u32 = 0x169F_52D6;

enum Node {
    File { offset: u32, size: u32 },
    Directory(BTreeMap<String, Node>),
}

/// The archive that holds `files`, by path.
pub fn of(files: &[(String, Vec<u8>)]) -> anyhow::Result<Vec<u8>> {
    let mut archive = Vec::new();
    let mut root = BTreeMap::new();
    for (path, content) in files {
        let node = Node::File {
            offset: u32::try_from(archive.len())?,
            size: u32::try_from(content.len())?,
        };
        insert(&mut root, path, node)?;
        archive.extend(content);
    }
    archive.resize(archive.len().next_multiple_of(BLOCK), 0);

    let mut sections = vec![(0, archive.len())];
    let mut add = |archive: &mut Vec<u8>, section: Vec<u8>| {
        sections.push((archive.len(), section.len()));
        archive.extend(section);
    };
    let blocks = archive.len() / BLOCK;
    let mut records = Vec::new();
    for first in (0..blocks).step_by(BLOCKS_IN_RECORD) {
        records.extend(((first * BLOCK) as u64).to_be_bytes());
        records.extend([0xFF; 2 * BLOCKS_IN_RECORD]); // each 64 KiB long, less one byte
    }
    let (names, tree) = tables(&root)?;
    add(&mut archive, records);
    add(&mut archive, names);
    add(&mut archive, tree);
    add(&mut archive, Vec::new());
    add(&mut archive, Vec::new());

    let footer = |hash: [u8; 32]| {
        let mut footer = Vec::new();
        for (offset, size) in &sections {
            footer.extend((*offset as u64).to_be_bytes());
            footer.extend((*size as u64).to_be_bytes());
        }
        footer.extend(hash);
        let total = archive.len() + footer.len() + 16;
        footer.extend((total as u64).to_be_bytes());
        footer.extend(VERSION.to_be_bytes());
        footer.extend(MAGIC.to_be_bytes());
        footer
    };
    let hash = Sha256::new()
        .chain_update(&archive)
        .chain_update(footer([0; 32]))
        .finalize();
    let footer = footer(hash.into());
    archive.extend(footer);
    Ok(archive)
}

fn insert(directory: &mut BTreeMap<String, Node>, path: &str, node: Node) -> anyhow::Result<()> {
    let Some((name, rest)) = path.split_once('/') else {
        ensure!(
            directory.insert(path.to_owned(), node).is_none(),
            "{path} is there twice"
        );
        return Ok(());
    };
    let inner = directory
        .entry(name.to_owned())
        .or_insert_with(|| Node::Directory(BTreeMap::new()));
    match inner {
        Node::Directory(inner) => insert(inner, rest, node),
        Node::File { .. } => anyhow::bail!("{name} is a file"),
    }
}

/// The names, and the entries that refer to them. Those of a directory follow each other.
fn tables(root: &BTreeMap<String, Node>) -> anyhow::Result<(Vec<u8>, Vec<u8>)> {
    let mut names = Vec::new();
    let mut name = |text: &str| -> anyhow::Result<u32> {
        let at = u32::try_from(names.len())?;
        let length = u8::try_from(text.len())
            .ok()
            .filter(|length| *length < 0x80)
            .context("a name is too long")?;
        names.push(length);
        names.extend(text.as_bytes());
        Ok(at)
    };
    let mut tree = Vec::new();
    let mut entries = 1;
    tree.extend(directory(name("")?, &mut entries, root.len())?);
    let mut queue = VecDeque::from([root]);
    while let Some(inner) = queue.pop_front() {
        for (text, node) in inner {
            let at = name(text)?;
            match node {
                Node::File { offset, size } => {
                    tree.extend([FILE | at, *offset, *size, 0]);
                }
                Node::Directory(inner) => {
                    tree.extend(directory(at, &mut entries, inner.len())?);
                    queue.push_back(inner);
                }
            }
        }
    }
    Ok((
        names,
        tree.iter().flat_map(|w: &u32| w.to_be_bytes()).collect(),
    ))
}

/// The entry of a directory, whose own entries come after all those before.
fn directory(name: u32, entries: &mut u32, count: usize) -> anyhow::Result<[u32; 4]> {
    let count = u32::try_from(count)?;
    let first = *entries;
    *entries += count;
    Ok([name, first, count, 0])
}
