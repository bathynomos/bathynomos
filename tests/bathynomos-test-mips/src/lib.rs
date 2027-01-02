//! Test support: an assembler for the few MIPS I instructions that the test games of the
//! PlayStation and the Nintendo 64 use. The games never need speed, so a load, a branch and a
//! jump are each followed by a `nop`: neither the load delay nor the branch delay slot is ever
//! visible to the code that calls these methods.

use anyhow::Context as _;

/// A general purpose register, by the number the instruction set gives it.
#[derive(Clone, Copy)]
pub struct Reg(u32);

pub const ZERO: Reg = Reg(0);
pub const V0: Reg = Reg(2);
pub const A0: Reg = Reg(4);
pub const A1: Reg = Reg(5);
pub const A2: Reg = Reg(6);
pub const A3: Reg = Reg(7);
pub const T0: Reg = Reg(8);
pub const T1: Reg = Reg(9);
pub const T2: Reg = Reg(10);
pub const T3: Reg = Reg(11);
pub const S0: Reg = Reg(16);
pub const S1: Reg = Reg(17);
pub const S2: Reg = Reg(18);
pub const S3: Reg = Reg(19);
pub const S4: Reg = Reg(20);
pub const S5: Reg = Reg(21);
pub const S6: Reg = Reg(22);
const RA: Reg = Reg(31);

/// A place in the program that a branch, a jump or an address refers to,
/// before or after it is bound.
#[derive(Clone, Copy)]
pub struct Label(usize);

/// How a word refers to a label.
enum Reference {
    /// 16 bits, in instructions from the delay slot.
    Branch,
    /// 26 bits, in instructions.
    Jump,
    /// The upper and the lower half of the address, in this instruction and
    /// the next.
    Address,
}

/// The order of the bytes of a word in the console's memory.
#[derive(Clone, Copy)]
pub enum Endian {
    Little,
    Big,
}

pub struct Assembler {
    endian: Endian,
    /// Address the program is loaded at.
    base: u32,
    words: Vec<u32>,
    /// Word index of each bound label.
    labels: Vec<Option<usize>>,
    references: Vec<(usize, Label, Reference)>,
}

impl Assembler {
    pub fn new(endian: Endian, base: u32) -> Assembler {
        Assembler {
            endian,
            base,
            words: Vec::new(),
            labels: Vec::new(),
            references: Vec::new(),
        }
    }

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

    /// An instruction that has no method here.
    pub fn word(&mut self, word: u32) {
        self.words.push(word);
    }

    /// The bytes of `data`, padded to a whole number of words.
    pub fn data(&mut self, data: &[u8]) -> Label {
        let label = self.here();
        for chunk in data.chunks(4) {
            let mut word = [0; 4];
            word[..chunk.len()].copy_from_slice(chunk);
            self.words.push(match self.endian {
                Endian::Little => u32::from_le_bytes(word),
                Endian::Big => u32::from_be_bytes(word),
            });
        }
        label
    }

    /// The program's bytes.
    pub fn assemble(mut self) -> anyhow::Result<Vec<u8>> {
        for (at, label, reference) in std::mem::take(&mut self.references) {
            let target = self.labels[label.0].context("a label is used but not bound")?;
            let address = self.base + 4 * target as u32;
            match reference {
                Reference::Branch => {
                    let offset = target as i32 - (at as i32 + 1);
                    let offset = i16::try_from(offset).context("a branch goes too far")?;
                    self.words[at] |= u32::from(offset as u16);
                }
                Reference::Jump => self.words[at] |= (address >> 2) & 0x03FF_FFFF,
                Reference::Address => {
                    self.words[at] |= address >> 16;
                    self.words[at + 1] |= address & 0xFFFF;
                }
            }
        }
        let bytes = match self.endian {
            Endian::Little => u32::to_le_bytes,
            Endian::Big => u32::to_be_bytes,
        };
        Ok(self.words.into_iter().flat_map(bytes).collect())
    }

    fn immediate(&mut self, opcode: u32, rs: Reg, rt: Reg, value: u16) {
        self.words
            .push(opcode << 26 | rs.0 << 21 | rt.0 << 16 | u32::from(value));
    }

    fn register(&mut self, function: u32, rs: Reg, rt: Reg, rd: Reg, shift: u32) {
        self.words
            .push(rs.0 << 21 | rt.0 << 16 | rd.0 << 11 | shift << 6 | function);
    }

    fn nop(&mut self) {
        self.words.push(0);
    }

    fn load(&mut self, opcode: u32, rt: Reg, offset: i16, base: Reg) {
        self.immediate(opcode, base, rt, offset as u16);
        self.nop();
    }

    pub fn lw(&mut self, rt: Reg, offset: i16, base: Reg) {
        self.load(0x23, rt, offset, base);
    }

    pub fn lhu(&mut self, rt: Reg, offset: i16, base: Reg) {
        self.load(0x25, rt, offset, base);
    }

    pub fn lbu(&mut self, rt: Reg, offset: i16, base: Reg) {
        self.load(0x24, rt, offset, base);
    }

    pub fn sw(&mut self, rt: Reg, offset: i16, base: Reg) {
        self.immediate(0x2B, base, rt, offset as u16);
    }

    pub fn sh(&mut self, rt: Reg, offset: i16, base: Reg) {
        self.immediate(0x29, base, rt, offset as u16);
    }

    pub fn sb(&mut self, rt: Reg, offset: i16, base: Reg) {
        self.immediate(0x28, base, rt, offset as u16);
    }

    /// Loads a 32-bit constant.
    pub fn li(&mut self, rt: Reg, value: u32) {
        self.immediate(0x0F, ZERO, rt, (value >> 16) as u16);
        self.immediate(0x0D, rt, rt, value as u16);
    }

    /// Loads the address of `label`.
    pub fn la(&mut self, rt: Reg, label: Label) {
        self.references
            .push((self.words.len(), label, Reference::Address));
        self.li(rt, 0);
    }

    pub fn addiu(&mut self, rt: Reg, rs: Reg, value: i16) {
        self.immediate(0x09, rs, rt, value as u16);
    }

    pub fn andi(&mut self, rt: Reg, rs: Reg, value: u16) {
        self.immediate(0x0C, rs, rt, value);
    }

    pub fn and(&mut self, rd: Reg, rs: Reg, rt: Reg) {
        self.register(0x24, rs, rt, rd, 0);
    }

    pub fn addu(&mut self, rd: Reg, rs: Reg, rt: Reg) {
        self.register(0x21, rs, rt, rd, 0);
    }

    pub fn move_(&mut self, rd: Reg, rs: Reg) {
        self.addu(rd, rs, ZERO);
    }

    pub fn or(&mut self, rd: Reg, rs: Reg, rt: Reg) {
        self.register(0x25, rs, rt, rd, 0);
    }

    pub fn sll(&mut self, rd: Reg, rt: Reg, shift: u32) {
        self.register(0x00, ZERO, rt, rd, shift);
    }

    pub fn srl(&mut self, rd: Reg, rt: Reg, shift: u32) {
        self.register(0x02, ZERO, rt, rd, shift);
    }

    fn branch(&mut self, opcode: u32, rs: Reg, rt: Reg, target: Label) {
        self.references
            .push((self.words.len(), target, Reference::Branch));
        self.immediate(opcode, rs, rt, 0);
        self.nop();
    }

    pub fn beq(&mut self, rs: Reg, rt: Reg, target: Label) {
        self.branch(0x04, rs, rt, target);
    }

    pub fn bne(&mut self, rs: Reg, rt: Reg, target: Label) {
        self.branch(0x05, rs, rt, target);
    }

    /// Branches when `rs` is negative.
    pub fn bltz(&mut self, rs: Reg, target: Label) {
        self.branch(0x01, rs, ZERO, target);
    }

    fn jump(&mut self, opcode: u32, target: Label) {
        self.references
            .push((self.words.len(), target, Reference::Jump));
        self.words.push(opcode << 26);
        self.nop();
    }

    pub fn j(&mut self, target: Label) {
        self.jump(0x02, target);
    }

    /// Calls a routine of the program.
    pub fn jal(&mut self, target: Label) {
        self.jump(0x03, target);
    }

    /// Jumps to the address in `rs`.
    pub fn jr(&mut self, rs: Reg) {
        self.register(0x08, rs, ZERO, ZERO, 0);
        self.nop();
    }

    /// Returns from a routine.
    pub fn ret(&mut self) {
        self.jr(RA);
    }

    /// Calls the routine whose address is in `rs`.
    pub fn jalr(&mut self, rs: Reg) {
        self.register(0x09, rs, ZERO, RA, 0);
        self.nop();
    }
}
