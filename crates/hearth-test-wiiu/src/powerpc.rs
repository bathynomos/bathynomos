//! An assembler for the few PowerPC instructions of the Wii U test game.

use anyhow::Context as _;

/// A general purpose register.
#[derive(Clone, Copy)]
pub struct Reg(u32);

pub const R0: Reg = Reg(0);
pub const SP: Reg = Reg(1);
pub const R3: Reg = Reg(3);
pub const R4: Reg = Reg(4);
pub const R5: Reg = Reg(5);
pub const R6: Reg = Reg(6);
pub const R7: Reg = Reg(7);
pub const R8: Reg = Reg(8);
pub const R9: Reg = Reg(9);
pub const R10: Reg = Reg(10);
/// Registers that a function gives back as it found them.
pub const S0: Reg = Reg(24);
pub const S1: Reg = Reg(25);
pub const S2: Reg = Reg(26);
pub const S3: Reg = Reg(27);

/// A floating point register.
#[derive(Clone, Copy)]
pub struct Float(u32);

pub const F0: Float = Float(0);
pub const F1: Float = Float(1);
pub const F2: Float = Float(2);
pub const F3: Float = Float(3);
pub const F4: Float = Float(4);
pub const F5: Float = Float(5);
pub const F6: Float = Float(6);

/// A place in the program that a branch refers to, before or after it is bound.
#[derive(Clone, Copy)]
pub struct Label(usize);

/// When a conditional branch is taken, from the last comparison.
#[derive(Clone, Copy)]
pub enum When {
    Equal,
    Different,
}

/// What the loader of the console writes into an instruction.
#[derive(Clone, Copy)]
pub enum Target {
    /// A function of the system, in the order of [`Program::imports`].
    Import(usize),
    /// A place among the data.
    Data(u32),
}

/// An instruction for the loader to complete.
pub struct Relocation {
    /// The word that it is, for the upper and the lower half of an address the first of two.
    pub word: usize,
    pub target: Target,
}

pub struct Program {
    pub words: Vec<u32>,
    pub relocations: Vec<Relocation>,
    /// The library and the name of each function of the system.
    pub imports: Vec<(&'static str, &'static str)>,
}

#[derive(Default)]
pub struct Assembler {
    words: Vec<u32>,
    /// Word index of each bound label.
    labels: Vec<Option<usize>>,
    branches: Vec<(usize, Label)>,
    relocations: Vec<Relocation>,
    imports: Vec<(&'static str, &'static str)>,
}

/// The bits of a signed immediate.
fn low(value: i16) -> u32 {
    u32::from(value as u16)
}

impl Assembler {
    pub fn label(&mut self) -> Label {
        self.labels.push(None);
        Label(self.labels.len() - 1)
    }

    /// Binds `label` to the next word.
    pub fn bind(&mut self, label: Label) {
        self.labels[label.0] = Some(self.words.len());
    }

    /// A label bound to the next word.
    pub fn here(&mut self) -> Label {
        let label = self.label();
        self.bind(label);
        label
    }

    pub fn assemble(mut self) -> anyhow::Result<Program> {
        for (at, label) in std::mem::take(&mut self.branches) {
            let target = self.labels[label.0].context("a label is used but not bound")?;
            let offset = 4 * (target as i32 - at as i32);
            let offset = i16::try_from(offset).context("a branch goes too far")?;
            // An unconditional branch has more room, for the sign too.
            self.words[at] |= match self.words[at] >> 26 {
                18 => offset as u32 & 0x03FF_FFFC,
                _ => low(offset),
            };
        }
        Ok(Program {
            words: self.words,
            relocations: self.relocations,
            imports: self.imports,
        })
    }

    fn immediate(&mut self, operation: u32, first: u32, base: Reg, value: u32) {
        self.words
            .push(operation << 26 | first << 21 | base.0 << 16 | value);
    }

    pub fn li(&mut self, to: Reg, value: i16) {
        self.immediate(14, to.0, R0, low(value));
    }

    /// The upper half of `to`; the lower half is 0.
    pub fn lis(&mut self, to: Reg, value: u16) {
        self.immediate(15, to.0, R0, value.into());
    }

    pub fn addi(&mut self, to: Reg, from: Reg, value: i16) {
        self.immediate(14, to.0, from, low(value));
    }

    pub fn ori(&mut self, to: Reg, from: Reg, value: u16) {
        self.immediate(24, from.0, to, value.into());
    }

    /// Compares the result with 0 too.
    pub fn andi(&mut self, to: Reg, from: Reg, value: u16) {
        self.immediate(28, from.0, to, value.into());
    }

    pub fn load(&mut self, to: Reg, at: i16, base: Reg) {
        self.immediate(32, to.0, base, low(at));
    }

    pub fn load_half(&mut self, to: Reg, at: i16, base: Reg) {
        self.immediate(40, to.0, base, low(at));
    }

    pub fn store(&mut self, from: Reg, at: i16, base: Reg) {
        self.immediate(36, from.0, base, low(at));
    }

    pub fn store_with_update(&mut self, from: Reg, at: i16, base: Reg) {
        self.immediate(37, from.0, base, low(at));
    }

    pub fn load_single(&mut self, to: Float, at: i16, base: Reg) {
        self.immediate(48, to.0, base, low(at));
    }

    pub fn load_double(&mut self, to: Float, at: i16, base: Reg) {
        self.immediate(50, to.0, base, low(at));
    }

    pub fn compare(&mut self, register: Reg, value: i16) {
        self.immediate(11, 0, register, low(value));
    }

    pub fn compare_registers(&mut self, a: Reg, b: Reg) {
        self.words.push(31 << 26 | a.0 << 16 | b.0 << 11);
    }

    pub fn mr(&mut self, to: Reg, from: Reg) {
        self.words
            .push(31 << 26 | from.0 << 21 | to.0 << 16 | from.0 << 11 | 444 << 1);
    }

    /// `from >> by`, of which only the lowest eight bits stay.
    pub fn byte_at(&mut self, to: Reg, from: Reg, by: u32) {
        let rotate = (32 - by) % 32;
        self.words
            .push(21 << 26 | from.0 << 21 | to.0 << 16 | rotate << 11 | 24 << 6 | 31 << 1);
    }

    pub fn subtract_floats(&mut self, to: Float, a: Float, b: Float) {
        self.words
            .push(63 << 26 | to.0 << 21 | a.0 << 16 | b.0 << 11 | 20 << 1);
    }

    pub fn multiply_floats(&mut self, to: Float, a: Float, b: Float) {
        self.words
            .push(59 << 26 | to.0 << 21 | a.0 << 16 | b.0 << 6 | 25 << 1);
    }

    pub fn branch(&mut self, to: Label) {
        self.branches.push((self.words.len(), to));
        self.words.push(18 << 26);
    }

    pub fn branch_when(&mut self, when: When, to: Label) {
        let condition = match when {
            When::Equal => 12 << 5 | 2,
            When::Different => 4 << 5 | 2,
        };
        self.branches.push((self.words.len(), to));
        self.words.push(16 << 26 | condition << 16);
    }

    /// The address of a place among the data.
    pub fn address(&mut self, to: Reg, data: u32) {
        self.relocations.push(Relocation {
            word: self.words.len(),
            target: Target::Data(data),
        });
        self.lis(to, 0);
        self.addi(to, to, 0);
    }

    /// Calls a function of the system.
    pub fn call(&mut self, library: &'static str, name: &'static str) {
        let import = (library, name);
        let index = self.imports.iter().position(|i| *i == import);
        let index = index.unwrap_or_else(|| {
            self.imports.push(import);
            self.imports.len() - 1
        });
        self.relocations.push(Relocation {
            word: self.words.len(),
            target: Target::Import(index),
        });
        self.words.push(18 << 26 | 1);
    }
}
