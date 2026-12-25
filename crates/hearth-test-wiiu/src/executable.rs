//! The console's format for programs (`.rpx`): an ELF file whose sections name the functions
//! that the program calls in the libraries of the system.

use crate::powerpc::{Program, Target};

const TEXT: u32 = 0x0200_0000;
const DATA: u32 = 0x1000_0000;
/// Where the sections of the libraries are, for the loader alone.
const LIBRARIES: u32 = 0xC000_0000;

const PROGBITS: u32 = 1;
const SYMTAB: u32 = 2;
const STRTAB: u32 = 3;
const RELA: u32 = 4;
const NOBITS: u32 = 8;
const IMPORTS: u32 = 0x8000_0002;
const CHECKSUMS: u32 = 0x8000_0003;
const INFORMATION: u32 = 0x8000_0004;

const WRITE: u32 = 1;
const ALLOCATED: u32 = 2;
const EXECUTABLE: u32 = 4;

const ADDRESS_LOW: u32 = 4;
const ADDRESS_HIGH: u32 = 6;
const BRANCH: u32 = 10;

const TEXT_SECTION: u32 = 1;
const DATA_SECTION: u32 = 2;
const SECTION_HEADER: usize = 40;
const HEADER: usize = 52;
const STACK: u32 = 0x1_0000;

struct Section {
    name: String,
    kind: u32,
    flags: u32,
    address: u32,
    content: Vec<u8>,
    /// What the section takes in memory, when it is not in the file.
    size: u32,
    link: u32,
    info: u32,
    align: u32,
    entry: u32,
}

impl Section {
    fn new(name: &str, kind: u32, content: Vec<u8>) -> Section {
        Section {
            name: name.to_owned(),
            kind,
            flags: 0,
            address: 0,
            size: content.len() as u32,
            content,
            link: 0,
            info: 0,
            align: 4,
            entry: 0,
        }
    }

    fn at(self, address: u32, flags: u32, align: u32) -> Section {
        Section {
            address,
            flags,
            align,
            ..self
        }
    }
}

/// A table of strings that end with a zero.
struct Strings(Vec<u8>);

impl Strings {
    fn new() -> Strings {
        Strings(vec![0])
    }

    fn add(&mut self, text: &str) -> u32 {
        let at = self.0.len() as u32;
        self.0.extend(text.as_bytes());
        self.0.push(0);
        at
    }
}

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|word| word.to_be_bytes()).collect()
}

fn symbol(name: u32, value: u32, kind: u8, section: u32) -> Vec<u8> {
    let mut symbol = bytes(&[name, value, 0]);
    symbol.extend([kind, 0]);
    symbol.extend((section as u16).to_be_bytes());
    symbol
}

/// The file of `program`, whose data are followed by `free` bytes of memory.
pub fn of(program: &Program, data: &[u8], free: u32) -> Vec<u8> {
    let mut sections = vec![
        Section::new("", 0, Vec::new()),
        Section::new(".text", PROGBITS, bytes(&program.words)).at(TEXT, ALLOCATED | EXECUTABLE, 32),
        Section::new(".data", PROGBITS, data.to_vec()).at(DATA, WRITE | ALLOCATED, 256),
    ];
    let after = (DATA + data.len() as u32).next_multiple_of(crate::game::PAGE);
    sections.push(Section {
        size: free,
        ..Section::new(".bss", NOBITS, Vec::new()).at(after, WRITE | ALLOCATED, crate::game::PAGE)
    });

    // One section for each library, in which each function has eight bytes.
    let mut names = Strings::new();
    let mut symbols = symbol(0, 0, 0, 0);
    symbols.extend(symbol(0, DATA, 3, DATA_SECTION));
    let data_symbol = 1;
    let mut import_symbols = vec![0; program.imports.len()];
    let mut libraries: Vec<&str> = program.imports.iter().map(|import| import.0).collect();
    libraries.sort_unstable();
    libraries.dedup();
    let mut address = LIBRARIES;
    for library in libraries {
        let section = sections.len() as u32;
        let mut count = 0;
        for (index, import) in program.imports.iter().enumerate() {
            if import.0 == library {
                count += 1;
                import_symbols[index] = symbols.len() as u32 / 16;
                let name = names.add(import.1);
                symbols.extend(symbol(name, address + 8 * count, 0x12, section));
            }
        }
        let mut content = bytes(&[count, 0]);
        content.extend(library.as_bytes());
        let size = (content.len() + 1).max(8 + 8 * count as usize);
        content.resize(size.next_multiple_of(4), 0);
        let next = address + content.len() as u32;
        let name = format!(".fimport_{library}");
        sections.push(Section::new(&name, IMPORTS, content).at(address, ALLOCATED | EXECUTABLE, 4));
        address = next;
    }

    let relocations = program.relocations.iter().flat_map(|relocation| {
        let at = TEXT + 4 * relocation.word as u32;
        match relocation.target {
            Target::Import(index) => vec![at, import_symbols[index] << 8 | BRANCH, 0],
            Target::Data(place) => vec![
                at + 2,
                data_symbol << 8 | ADDRESS_HIGH,
                place,
                at + 6,
                data_symbol << 8 | ADDRESS_LOW,
                place,
            ],
        }
    });
    let relocations = bytes(&relocations.collect::<Vec<_>>());
    let table = sections.len() as u32 + 1;
    sections.push(Section {
        link: table,
        info: TEXT_SECTION,
        entry: 12,
        ..Section::new(".rela.text", RELA, relocations)
    });
    sections.push(Section {
        link: table + 1,
        info: 2,
        entry: 16,
        ..Section::new(".symtab", SYMTAB, symbols)
    });
    sections.push(Section::new(".strtab", STRTAB, names.0));
    let mut section_names = Strings::new();
    let mut name_offsets: Vec<u32> = sections
        .iter()
        .map(|section| section_names.add(&section.name))
        .collect();
    name_offsets.extend([section_names.add(".shstrtab"), 0, 0]);
    let names_section = sections.len();
    sections.push(Section::new(".shstrtab", STRTAB, section_names.0));

    let information = information(&Sizes {
        text: 4 * program.words.len() as u32,
        data: after + free - DATA,
        libraries: address - LIBRARIES,
    });
    let mut checksums: Vec<u32> = sections
        .iter()
        .map(|section| crc32fast::hash(&section.content))
        .collect();
    checksums.extend([0, crc32fast::hash(&information)]);
    sections.push(Section::new("", CHECKSUMS, bytes(&checksums)));
    sections.push(Section::new("", INFORMATION, information));

    file(&sections, &name_offsets, names_section)
}

struct Sizes {
    text: u32,
    data: u32,
    libraries: u32,
}

/// What the loader reads first: the sizes to set apart and what the program needs.
fn information(sizes: &Sizes) -> Vec<u8> {
    let mut information = bytes(&[
        0xCAFE_0402,
        sizes.text,
        32,
        sizes.data,
        crate::game::PAGE,
        sizes.libraries,
        4,
        0,      // memory for what is not loaded
        0,      // room for longer jumps
        0x8000, // no small data
        0x8000,
        STACK,
        0,
        2, // a program rather than a library
        0,
        0,
        0x5078, // the oldest system that runs it
        0,
        0,
        0,
        0x51BA, // the tools that games are made with
        0xCCD1,
    ]);
    information.extend([0xFF, 0xFF, 0, 0]); // no memory for each thread
    information.extend([0; 4]);
    information
}

fn file(sections: &[Section], names: &[u32], names_section: usize) -> Vec<u8> {
    let mut content = vec![0; (HEADER + sections.len() * SECTION_HEADER).next_multiple_of(64)];
    let mut table = Vec::new();
    for (section, name) in sections.iter().zip(names) {
        let offset = if section.content.is_empty() {
            0
        } else {
            content.resize(content.len().next_multiple_of(64), 0);
            content.len() as u32
        };
        content.extend(&section.content);
        table.extend(bytes(&[
            *name,
            section.kind,
            section.flags,
            section.address,
            offset,
            section.size,
            section.link,
            section.info,
            section.align,
            section.entry,
        ]));
    }
    // 32 bits, the most significant byte first, for the system of the console.
    let mut header = b"\x7FELF\x01\x02\x01\xCA\xFE\0\0\0\0\0\0\0".to_vec();
    header.extend([0xFE, 0x01, 0, 20]); // a program of the console, for PowerPC
    header.extend(bytes(&[1, TEXT, 0, HEADER as u32, 0]));
    for half in [HEADER, 0, 0, SECTION_HEADER, sections.len(), names_section] {
        header.extend((half as u16).to_be_bytes());
    }
    content[..HEADER].copy_from_slice(&header);
    content[HEADER..HEADER + table.len()].copy_from_slice(&table);
    content
}
