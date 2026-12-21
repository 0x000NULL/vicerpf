//! Script programs (type 89, `.zscript`: 745 in story000_script.rpf, 1 in script.rpf) to a listing of
//! their bytecode, for `convert` (`<entry>.asm`).
//!
//! A program is a resource whose pointers are 0x50000000 + its offset: +0x10 its hash, +0x1C the u64
//! 0x5936CAB2EADBCE67, +0xE8 the code, +0xF0 the data (switch tables, string objects), +0xF8 and +0xFC
//! their sizes, +0x111 bit 0 set when the code is coded, +0x144 and +0x148 the imported programs
//! (24 bytes each: +8 the program's hash; the first is the program itself). An instruction is a u16
//! opcode and its operands. Coded, the opcode is the u16 times 0x3315 (the interpreter's dispatch,
//! 0x143DE2671; 530 cases in its jump table 0x146553900) and each operand byte b is
//! `(b ^ key[i]) * 0x6D`, the keys the 16 bytes at 0x146178EE0 and the multiplier the u16 at 0x14615957C.
//! An opcode's length is fixed by the game: for the 438 the package uses, by its files (any other length
//! runs the walk of the 745 story programs into an opcode past 529 or past the code, for 381) or by the
//! interpreter's case (how far it moves the code pointer, for the other 57); 63 more by their cases. The
//! other 29 are not known, and a program that uses one is refused there. The names are this project's, from what each case does.
//! Natives are called by their handler's address in the executable: VICERPF_NATIVES (ViceHook's
//! `data/natives-<build>.json`) names them.

use anyhow::{ensure, Context, Result};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;

const BASE: u64 = 0x5000_0000;
const MAGIC: u64 = 0x5936_CAB2_EADB_CE67;
const OP_MUL: u16 = 0x3315;
const KEYS: [u8; 16] = [0x85, 0x94, 0xA7, 0xB6, 0xC1, 0xD0, 0xE3, 0xF2, 0x0D, 0x1C, 0x2F, 0x3E, 0x49, 0x58, 0x6B, 0x7A];
const SWITCH: usize = 158;
const NATIVE: usize = 139;

fn rd<const N: usize>(d: &[u8], o: usize) -> Option<[u8; N]> {
    d.get(o..o + N)?.try_into().ok()
}
fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(rd(d, o).context("script program: read past the end")?))
}
fn u64_at(d: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(rd(d, o).context("script program: read past the end")?))
}

/// Whether `d` is a script program.
pub fn is_program(d: &[u8]) -> bool {
    rd(d, 0x1C).map(u64::from_le_bytes) == Some(MAGIC)
}

pub(crate) struct Program<'a> {
    pub(crate) d: &'a [u8],
    pub(crate) hash: u32,
    pub(crate) code: usize,
    pub(crate) size: usize,
    pub(crate) data: usize,
    pub(crate) coded: bool,
    pub(crate) imports: Vec<u32>,
    /// Each import's first type token and the token after its last (the program's own types are tokens 0 to
    /// `ntypes`)
    pub(crate) ranges: Vec<(u32, u32)>,
    /// Where the type records start (0x88 bytes each) and how many there are
    pub(crate) types: usize,
    pub(crate) ntypes: usize,
}

/// One instruction: its opcode, length and operand bytes (decoded).
pub(crate) struct Ins {
    pub(crate) op: usize,
    pub(crate) len: usize,
    pub(crate) ops: Vec<u8>,
}

impl<'a> Program<'a> {
    pub(crate) fn new(d: &'a [u8]) -> Result<Self> {
        ensure!(is_program(d), "not a script program");
        let ptr = |o: usize| -> Result<usize> {
            let p = u64_at(d, o)?;
            ensure!(p >= BASE && ((p - BASE) as usize) < d.len(), "script program: pointer 0x{p:x} at +0x{o:x} out of range");
            Ok((p - BASE) as usize)
        };
        let (code, size, data) = (ptr(0xE8)?, u32_at(d, 0xF8)? as usize, ptr(0xF0)?);
        ensure!(code + size <= d.len(), "script program: its code runs past the end");
        let n = u32_at(d, 0x144)? as usize;
        let at = if n > 0 { ptr(0x148)? } else { 0 };
        let imports = (0..n).map(|i| u32_at(d, at + 24 * i + 8)).collect::<Result<_>>()?;
        let ranges = (0..n).map(|i| Ok((u32_at(d, at + 24 * i + 16)?, u32_at(d, at + 24 * i + 20)?))).collect::<Result<_>>()?;
        let ntypes = u32_at(d, 0x2C)? as usize;
        let types = if ntypes > 0 { ptr(0x30)? } else { 0 };
        ensure!(types + 0x88 * ntypes <= d.len(), "script program: its type records run past the end");
        Ok(Program { d, hash: u32_at(d, 0x10)?, code, size, data, coded: d.get(0x111).is_some_and(|b| b & 1 != 0), imports, ranges, types, ntypes })
    }

    fn ins(&self, at: usize) -> Result<Ins> {
        let (op, len, ops) = self.decode(at)?;
        Ok(Ins { op, len, ops: ops[..len - 2].to_vec() })
    }

    /// The instruction at code offset `at`: its opcode, length and operand bytes (decoded, zero after the last).
    pub(crate) fn decode(&self, at: usize) -> Result<(usize, usize, [u8; 16])> {
        let raw = u16::from_le_bytes(rd(self.d, self.code + at).context("an instruction past the code")?);
        let op = if self.coded { raw.wrapping_mul(OP_MUL) } else { raw } as usize;
        ensure!(op < LEN.len(), "0x{at:x}: opcode {op} is not one of the interpreter's 530");
        let len = LEN[op] as usize;
        ensure!(len > 0, "0x{at:x}: opcode {op}, whose length is not known");
        ensure!(at + len <= self.size, "0x{at:x}: opcode {op} runs past the code");
        let mut ops = [0u8; 16];
        for (k, b) in self.d[self.code + at + 2..self.code + at + len].iter().enumerate() {
            ops[k] = if self.coded { (b ^ KEYS[k]).wrapping_mul(0x6D) } else { *b };
        }
        Ok((op, len, ops))
    }

    /// Where a branch goes; None for another instruction.
    pub(crate) fn target(at: usize, i: &Ins) -> Option<usize> {
        let imm = match i.op {
            157 | 160 | 163 => i.ops[0] as i8 as i64,
            156 | 159..=196 => i32::from_le_bytes(i.ops[..4].try_into().ok()?) as i64,
            _ => return None,
        };
        usize::try_from(at as i64 + 2 + imm).ok()
    }

    /// A switch's targets (its table in the data: an i32 for each, from the instruction's operands).
    pub(crate) fn cases(&self, at: usize, i: &Ins) -> Result<Vec<usize>> {
        let (n, off) = (u32::from_le_bytes(i.ops[..4].try_into()?) as usize, u32::from_le_bytes(i.ops[4..8].try_into()?) as usize);
        ensure!(n < 1 << 16, "0x{at:x}: a switch of {n} cases");
        (0..n).map(|k| Ok((at as i64 + 2 + u32_at(self.d, self.data + off + 4 * k)? as i32 as i64) as usize)).collect()
    }

    fn module(&self, m: u8) -> String {
        match m {
            0 => String::new(),
            m => self.imports.get(m as usize).map_or(format!("m{m}:"), |h| format!("{h:08x}:")),
        }
    }
}

/// Native handler address -> name (NAMESPACE::NAME), from ViceHook's native table (JSON:
/// `natives: { NAME: { rva: "0x...", namespace } }`).
pub fn natives(json: &[u8]) -> Result<HashMap<u32, String>> {
    let v: serde_json::Value = serde_json::from_slice(json).context("the native table is not JSON")?;
    let m = v["natives"].as_object().context("the native table has no `natives`")?;
    Ok(m.iter()
        .filter_map(|(name, n)| {
            let rva = u32::from_str_radix(n["rva"].as_str()?.trim_start_matches("0x"), 16).ok()?;
            Some((rva, n["namespace"].as_str().map_or(name.clone(), |ns| format!("{ns}::{name}"))))
        })
        .collect())
}

/// The native names of VICERPF_NATIVES, read once; none when it is not set or does not read (said once).
pub fn named() -> &'static HashMap<u32, String> {
    static N: std::sync::OnceLock<HashMap<u32, String>> = std::sync::OnceLock::new();
    N.get_or_init(|| {
        let Some(p) = std::env::var_os("VICERPF_NATIVES") else { return HashMap::new() };
        std::fs::read(&p).map_err(anyhow::Error::from).and_then(|b| natives(&b)).unwrap_or_else(|e| {
            eprintln!("warning: VICERPF_NATIVES ({}): {e:#}; natives are listed by address", std::path::Path::new(&p).display());
            HashMap::new()
        })
    })
}

/// The program's listing: each instruction at its code offset, with labels where branches and
/// switches go, calls by module and offset, natives by name where `natives` has it.
pub fn disassemble(d: &[u8], natives: &HashMap<u32, String>) -> Result<String> {
    let p = Program::new(d)?;
    let list = p.list()?;
    let mut labels = BTreeSet::new();
    for (at, i) in &list {
        labels.extend(Program::target(*at, i));
        if i.op == SWITCH {
            labels.extend(p.cases(*at, i)?);
        }
    }
    let mut out = String::new();
    writeln!(out, "; program {:08x}: {} bytes of code, {} instructions; imports {}", p.hash, p.size, list.len(), p.imports.iter().skip(1).map(|h| format!("{h:08x}")).collect::<Vec<_>>().join(" "))?;
    for (at, i) in &list {
        if labels.contains(at) {
            writeln!(out, "L_{at:x}:")?;
        }
        writeln!(out, "  {at:7x}  {}", p.text(*at, i, natives)?)?;
    }
    Ok(out)
}

/// Each call of the native whose handler is at `rva`: its code offset and its arguments in order, each the text of
/// the instruction that pushed it, or `?` where the value was computed (the cells before it are not walked back
/// through anything but pushes, loads and native calls). A native instruction's first count is its argument
/// cells and its second its result cells (an entity is 2, as ViceHook's table counts them); a value of 2 cells is
/// one argument.
pub fn calls(d: &[u8], rva: u32, natives: &HashMap<u32, String>) -> Result<Vec<(usize, Vec<String>)>> {
    let p = Program::new(d)?;
    let list = p.list()?;
    let mut out = Vec::new();
    for (k, (at, i)) in list.iter().enumerate() {
        if i.op != NATIVE || u32::from_le_bytes(i.ops[..4].try_into()?) != rva {
            continue;
        }
        let (args, _, _) = p.args(&list, k, natives)?;
        out.push((*at, args));
    }
    Ok(out)
}

impl Program<'_> {
    /// The arguments of the native call `list[k]`, walked back from it: each the text of the instruction that pushed
    /// it, a native call that returned it as `NAME(its arguments)`, and `?` (with its cells when more than one) for
    /// what is left once an instruction does something else. Also where the arguments start and whether all were found.
    fn args(&self, list: &[(usize, Ins)], k: usize, natives: &HashMap<u32, String>) -> Result<(Vec<String>, usize, bool)> {
        let mut need = list[k].1.ops[4] as usize;
        let (mut args, mut j, mut known) = (Vec::new(), k, true);
        while need > 0 && j > 0 {
            let (bat, b) = &list[j - 1];
            // a nested call whose own arguments were not all found still gives its result, but where its
            // arguments start is not known, so nothing before it is taken
            let (cells, text, start, last) = match b.op {
                NATIVE => {
                    let (inner, start, all) = self.args(list, j - 1, natives)?;
                    let h = u32::from_le_bytes(b.ops[..4].try_into()?);
                    (b.ops[5] as usize, format!("{}({})", natives.get(&h).cloned().unwrap_or_else(|| format!("native_{h:x}")), inner.join(", ")), start, !all)
                }
                // one cell each: an argument, a local or a static (or its address), a constant, a string
                1..=6 | 11..=19 | 22 | 33..=48 | 52 | 90..=95 | 97 => (1, self.text(*bat, b, natives)?, j - 1, false),
                // arguments or locals from the first byte on, as many cells as the second (an entity is 2)
                7 | 8 | 20 | 21 => (b.ops[1] as usize, self.text(*bat, b, natives)?, j - 1, false),
                _ => break,
            };
            if cells == 0 || cells > need {
                break;
            }
            need -= cells;
            args.push(text);
            j = start;
            if last {
                known = false;
                break;
            }
        }
        if need > 0 {
            args.push(if need == 1 { "?".to_string() } else { format!("? ({need} cells)") });
        }
        args.reverse();
        Ok((args, j, need == 0 && known))
    }

    /// Every instruction of the code with its offset.
    fn list(&self) -> Result<Vec<(usize, Ins)>> {
        let mut list = Vec::new();
        let mut at = 0;
        while at < self.size {
            let i = self.ins(at)?;
            let next = at + i.len;
            list.push((at, i));
            at = next;
        }
        Ok(list)
    }

    /// One instruction as the listing writes it: its name and operands.
    pub(crate) fn text(&self, at: usize, i: &Ins, natives: &HashMap<u32, String>) -> Result<String> {
        let name = if NAMES[i.op].is_empty() { format!("op{}", i.op) } else { NAMES[i.op].to_string() };
        let o = &i.ops;
        let u32_ = |k: usize| u32::from_le_bytes(o[k..k + 4].try_into().unwrap());
        let args = match i.op {
            _ if Program::target(at, i).is_some() => format!("L_{:x}", Program::target(at, i).unwrap()),
            SWITCH => self.cases(at, i)?.iter().map(|t| format!("L_{t:x}")).collect::<Vec<_>>().join(", "),
            126 | 133 => format!("{}f_{:x}", self.module(o[0]), u32_(1)),
            134 => format!("{}f_{:x}", self.module(o[0]), u16::from_le_bytes([o[1], o[2]])),
            // the handler's address, its argument cells and its result cells
            NATIVE => format!("{} {} {}", natives.get(&u32_(0)).cloned().unwrap_or_else(|| format!("native_{:x}", u32_(0))), o[4], o[5]),
            // the interpreter's cases: 33 to 42 push 0 to 9, 43 pushes -1, 44 1.0 and 45 its byte
            // ldargs, ldargs4, ldlocs and ldlocs4: the first index and the count of cells
            7 | 8 | 20 | 21 => format!("{} {}", o[0], o[1]),
            33..=42 => format!("{}", i.op - 33),
            43 => "-1".to_string(),
            44 => "1.0".to_string(),
            45 => format!("{}", o[0]),
            46 => format!("{}", u32_(0) as i32),
            47 => format!("{}", f32::from_bits(u32_(0))),
            48 => format!("0x{:x}", u64::from_le_bytes(o[..8].try_into()?)),
            52 => format!("data+0x{:x}", u32_(0)),
            _ => o.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "),
        };
        Ok(format!("{name}{}{args}", if args.is_empty() { "" } else { " " }))
    }
}

/// An opcode's length in bytes, with its operands (0: not known).
#[cfg(test)]
pub(crate) fn len_of(op: usize) -> usize {
    LEN[op] as usize
}

const LEN: [u8; 530] = [
    2, 3, 2, 2, 2, 2, 2, 4, 4, 3, 4, 3, 3, 2, 2, 2, 2, 2, 2, 2, 4, 4, 3, 3, 2, 2,
    2, 2, 2, 2, 2, 4, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 6, 6, 10, 6, 18, 3,
    6, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 4, 3, 3, 3, 3, 3, 3, 3, 4, 4, 4, 4, 4, 4,
    4, 5, 3, 3, 3, 3, 3, 3, 3, 3, 4, 3, 4, 4, 4, 4, 4, 4, 5, 4, 3, 3, 3, 3, 3, 3,
    4, 4, 4, 3, 0, 3, 3, 3, 4, 3, 3, 3, 3, 3, 4, 4, 4, 4, 4, 4, 4, 5, 7, 7, 2, 3,
    3, 3, 4, 7, 5, 0, 6, 5, 4, 8, 6, 7, 4, 3, 2, 2, 3, 3, 2, 3, 6, 7, 2, 6, 2, 2,
    6, 3, 10, 6, 3, 6, 6, 3, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6,
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    4, 10, 18, 2, 2, 2, 2, 2, 2, 4, 2, 2, 2, 2, 2, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3,
    3, 3, 3, 3, 0, 2, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    2, 2, 2, 2, 0, 2, 2, 2, 0, 2, 0, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    2, 2, 2, 4, 4, 4, 3, 6, 2, 4, 7, 6, 3, 4, 4, 6, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    2, 2, 3, 4, 6, 4, 4, 6, 6, 0, 0, 4, 0, 4, 4, 4, 4, 4, 4, 6, 4, 0, 0, 0, 0, 6,
    0, 8, 0, 4, 0, 0, 4, 4, 6, 4, 0, 7, 0, 0, 7, 7, 9, 7, 4, 4, 4, 4, 4, 6, 4, 4,
    4, 4, 4, 6, 7, 7, 7, 7, 9, 0, 7, 7, 0, 7, 7, 9, 7, 9, 2, 6, 6, 6, 6, 0, 0, 2,
    3, 2, 3, 3, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 14, 3, 3, 3, 3,
    3, 3, 3, 3, 3, 3, 3, 7, 7, 4, 7, 0, 2, 7, 0, 8, 8, 4, 4, 0, 0, 2, 6, 0, 7, 7,
    6, 2, 6, 6, 2, 2, 2, 6, 6, 7,
];

pub(crate) const NAMES: [&str; 530] = [
    "nop", "ldarg", "ldarg.0", "ldarg.1", "ldarg.2", "ldarg.3", "ldarg.4", "ldargs", "ldargs4", "starg", "stargs", "ldarga",
    "ldloc", "ldloc.0", "ldloc.1", "ldloc.2", "ldloc.3", "ldloc.4", "ldloc.5", "ldloc.6", "ldlocs", "ldlocs4", "ldloca", "stloc",
    "stloc.0", "stloc.1", "stloc.2", "stloc.3", "stloc.4", "stloc.5", "stloc.6", "stlocs", "stloc.keep", "push", "push", "push",
    "push", "push", "push", "push", "push", "push", "push", "push", "push", "push", "push.i32", "push.f32",
    "push.i64", "push4", "push16", "push", "ldstr", "dup", "dupn", "pick", "ldfld.i8", "ldfld.u8", "ldfld.i16", "ldfld.u16",
    "ldfld.i32", "ldthis.i32", "ldfld.i64", "ldthis.i64", "ldfld.n", "ldflda", "ldfldv.i8", "ldfldv.u8", "ldfldv.i16", "ldfldv.u16", "ldfldv.i32", "ldfldv.i64",
    "ldfldv.n", "sfld.i8", "sfld.u8", "sfld.i16", "sfld.u16", "sfld.i32", "sfld.i64", "sfld.n", "ldind.i8", "ldind.u8", "ldind.i16", "ldind.u16",
    "ldind.i32", "ldthisind.i32", "ldind.i64", "ldthisind.i64", "ldind.n", "addp", "ldsfld.i8", "ldsfld.u8", "ldsfld.i16", "ldsfld.u16", "ldsfld.i32", "ldsfld.i64",
    "ldsfld.n", "ldsflda", "", "stfld.i8", "stfld.i16", "stfld.i32", "stfld.i64", "stfld.ref", "stfld.n", "stfld.n4", "stfld.nref", "stfldv.i8",
    "stfldv.i16", "stfldv.i32", "stfldv.i64", "stfldv.ref", "stfldv.n", "stind.i8", "stind.i16", "stind.i32", "stind.i64", "stind.ref", "stind.n", "stind.n4",
    "stind.nb", "stsfld.i8", "stsfld.i16", "stsfld.i32", "stsfld.i64", "stsfld.n", "ldftn", "ldvirtftn", "pop", "popn", "slide", "enter",
    "enter.a", "call", "call", "callvirt", "callvirt.b", "callvirt.c", "callbuiltin", "native", "invoke", "castclass", "castbuiltin", "addref",
    "ret", "ret1", "retn", "conv.builtin", "stelem.ref", "box.builtin", "box", "newstruct", "newtask", "newobj", "ldelem.ref", "ldelema",
    "jmp", "jmp", "switch", "brfalse", "brfalse", "brfalse64", "brtrue", "brtrue", "brtrue64", "beq", "beq64", "beq.f",
    "beq.d", "bne", "bne64", "bne.f", "bne.d", "bgt", "bgt.un", "bgt64", "bgt.un64", "bgt.f", "bgt.d", "bge",
    "bge.un", "bge64", "bge.un64", "bge.f", "bge.d", "blt", "blt.un", "blt64", "blt.un64", "blt.f", "blt.d", "ble",
    "ble.un", "ble64", "ble.un64", "ble.f", "ble.d", "not", "not64", "bool", "bool64", "ceq", "ceq64", "ceq.f",
    "ceq.d", "cgt", "cgt.un", "cgt64", "cgt.un64", "cgt.f", "cgt.d", "clt", "clt.un", "clt64", "clt.un64", "clt.f",
    "clt.d", "cne", "cne64", "cne.f", "cne.d", "cge", "cge.un", "cge64", "cge.un64", "cge.f", "cge.d", "cle",
    "cle.un", "cle64", "cle.un64", "cle.f", "cle.d", "select", "select.u8", "select.i32", "select.i64", "ldi.i8", "ldi.u8", "ldi.i16",
    "ldi.u16", "ldi.i32", "ldi.i64", "ldobj", "sti.i8", "sti.i16", "sti.i32", "sti.i64", "sti.ref", "deref2", "add", "add64",
    "add.f", "add.d", "sub", "sub64", "sub.f", "sub.d", "inc", "incarg", "incloc", "incfld", "incind", "ldarg.postinc",
    "ldloc.postinc", "dec", "decarg", "decloc", "decfld", "decind", "ldarg.postdec", "ldloc.postdec", "mul", "mul64", "mul.f", "mul.d",
    "div", "div.un", "div64", "div.un64", "div.f", "div.d", "rem", "rem.un", "rem64", "rem.un64", "fmod.f", "fmod.d",
    "and", "and64", "or", "or64", "xor", "xor64", "bnot", "bnot64", "shl", "shl64", "shr", "shr.un",
    "shr64", "shr.un64", "neg", "neg64", "neg.f", "neg.d", "abs", "abs64", "abs.f", "sqrt.f", "sqr.f", "ipow",
    "", "mathf2", "sin.f", "mathf1", "cos.f", "mathf1", "mathf1", "mathf1", "mathf2", "max", "max.un", "max64",
    "max.un64", "max.f", "min", "min.un", "min64", "min.un64", "min.f", "round.f", "floor.f", "ceil.f", "", "",
    "clamp.f", "lerp.f", "", "", "sign.f", "conv.i8", "conv.i8", "conv.u8", "conv.u8", "conv.i16", "conv.i16", "conv.u16",
    "conv.u16", "nop2", "conv.f2i", "conv.d2i", "conv.nop", "conv.i4i8", "conv.f2l", "conv.d2l", "conv.u4u8", "conv.i2f", "conv.u2f", "conv.l2f",
    "conv.ul2f", "conv.d2f", "conv.i2d", "conv.u2d", "conv.l2d", "conv.ul2d", "conv.f2d", "callbuiltin.g", "reserve", "callbuiltin.s", "unbox.builtin", "unbox.any",
    "addp8", "box.builtin2", "op374", "op375", "op376", "initobj", "memeq", "conv.type", "ldstr.idx", "ldlen", "ldelem.i8", "ldelem.u8",
    "ldelem.i16", "ldelem.u16", "ldelem.i32", "ldelem.n", "stelem.i8", "stelem.i16", "stelem.i32", "stelem.ref2", "stelem.n", "ldloc.w", "ldlocs.w", "ldloca.w",
    "stloc.w", "stlocs.w", "enter.b", "", "ldvirtftn2", "", "", "ldfld.w.i8", "ldfld.w.u8", "ldfld.w.i16", "ldfld.w.u16", "ldfld.w.i32",
    "ldfld.w.i64", "ldfld.w.n", "ldflda.w", "", "", "", "", "", "", "", "ldind.w.i8", "ldind.w.u8",
    "ldind.w.i16", "ldind.w.u16", "ldind.w.i32", "ldind.w.i64", "", "addp.w", "ldsfld.w.i8", "ldsfld.w.u8", "ldsfld.w.i16", "ldsfld.w.u16", "ldsfld.w.i32", "ldsfld.w.i64",
    "ldsfld.w.n", "ldsflda.w", "stfld.w.i8", "stfld.w.i16", "stfld.w.i32", "stfld.w.i64", "stfld.w.ref", "", "stind.w.i8", "stind.w.i16", "stind.w.i32", "stind.w.i64",
    "stind.w.ref", "", "stsfld.w.i8", "stsfld.w.i16", "stsfld.w.i32", "stsfld.w.i64", "stsfld.w.n", "ldgfld.i8", "ldgfld.u8", "ldgfld.i16", "ldgfld.u16", "ldgfld.i32",
    "ldgfld.i64", "ldgfld.n", "ldgflda", "", "ldlen64", "", "", "", "", "", "", "",
    "", "", "stackalloc", "ldelema.n", "ldstacka", "vadd", "vsub", "vmul", "", "", "", "",
    "vlerp", "vscale", "", "vdot4", "", "vsplat", "vdot", "vnormalize", "vmake", "push.vec", "ldarg2", "starg2",
    "ldloc2", "stloc2", "stloc2.keep", "ldfld2", "stfld2", "", "", "ldind2", "stind2", "ldsfld2", "stsfld2", "sfld2",
    "", "tailjmp", "popset0", "", "", "", "", "", "", "", "", "",
    "", "", "", "", "", "", "", "", "", "", "", "",
    "", "",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// `x` coded as the game codes it: the inverse of `decode`.
    fn code_op(op: u16) -> u16 {
        (0..=u16::MAX).find(|r| r.wrapping_mul(OP_MUL) == op).unwrap()
    }
    fn code_bytes(b: &[u8]) -> Vec<u8> {
        b.iter().zip(KEYS).map(|(&x, k)| (0..=255u8).find(|y| (y ^ k).wrapping_mul(0x6D) == x).unwrap()).collect()
    }

    /// A made-up coded program: push.i32 7, brtrue to the ret, a native named by the table, a switch of
    /// two cases, ret. The listing has each, the labels where they go, and the native's name.
    #[test]
    fn a_coded_program_lists_its_instructions() {
        let ins = |op: u16, ops: &[u8]| -> Vec<u8> {
            assert_eq!(ops.len() + 2, LEN[op as usize] as usize, "opcode {op}");
            [code_op(op).to_le_bytes().to_vec(), code_bytes(ops)].concat()
        };
        let code = [
            ins(46, &7i32.to_le_bytes()),                                 // 0
            ins(162, &(6 + 8 + 10 - 2i32).to_le_bytes()),                // 6: to 6 + 2 + 22 = 0x1e
            ins(139, &[0x34, 0x12, 0, 0, 0, 1]),                          // 0xc
            ins(158, &[2, 0, 0, 0, 0, 0, 0, 0]),                          // 0x14: table at data+0
            ins(144, &[]),                                                // 0x1e
        ]
        .concat();
        let mut d = vec![0u8; 0x200];
        d[0x10..0x14].copy_from_slice(&0xABCD_1234u32.to_le_bytes());
        d[0x1C..0x24].copy_from_slice(&MAGIC.to_le_bytes());
        d[0x111] = 1;
        d[0xE8..0xF0].copy_from_slice(&(BASE + 0x180).to_le_bytes());
        d[0xF0..0xF8].copy_from_slice(&(BASE + 0x1E0).to_le_bytes());
        d[0xF8..0xFC].copy_from_slice(&(code.len() as u32).to_le_bytes());
        d[0x180..0x180 + code.len()].copy_from_slice(&code);
        // the switch's cases, from 0x14 + 2: to 0x1e and 0x0c
        d[0x1E0..0x1E4].copy_from_slice(&8i32.to_le_bytes());
        d[0x1E4..0x1E8].copy_from_slice(&(-10i32).to_le_bytes());
        let names = natives(br#"{"natives": {"N": {"rva": "0x1234", "namespace": "NS"}}}"#).unwrap();
        let l = disassemble(&d, &names).unwrap();
        for want in ["; program abcd1234: 32 bytes of code, 5 instructions", "        0  push.i32 7", "        6  brtrue L_1e", "L_c:\n        c  native NS::N 0 1", "       14  switch L_1e, L_c", "L_1e:\n       1e  ret"] {
            assert!(l.contains(want), "{want:?} in\n{l}");
        }
        assert!(disassemble(&d, &HashMap::new()).unwrap().contains("native native_1234 0 1"));
        // an opcode whose length is not known is refused where it is
        let unknown = LEN.iter().position(|&n| n == 0).unwrap() as u16;
        d[0x180..0x182].copy_from_slice(&code_op(unknown).to_le_bytes());
        assert!(disassemble(&d, &names).unwrap_err().to_string().contains(&format!("0x0: opcode {unknown}, whose length is not known")));
    }

    /// A made-up uncoded program with four calls of the native at 0x50: one whose first argument a nested native
    /// returned (2 cells, from its own argument), one with a byte constant, one after something else, and one whose
    /// first argument is two locals' cells.
    #[test]
    fn a_natives_calls_have_their_arguments() {
        let ins = |op: u16, ops: &[u8]| -> Vec<u8> { [op.to_le_bytes().to_vec(), ops.to_vec()].concat() };
        let code = [
            ins(46, &771i32.to_le_bytes()),       // 0: the nested native's argument
            ins(139, &[0x40, 0, 0, 0, 1, 2]),     // 6: P(771), 2 cells
            ins(46, &634i32.to_le_bytes()),       // 0xe
            ins(34, &[]),                         // 0x14: push 1
            ins(139, &[0x50, 0, 0, 0, 4, 0]),     // 0x16: the native, 4 cells
            ins(45, &[98]),                       // 0x1e: push 98
            ins(139, &[0x50, 0, 0, 0, 1, 0]),     // 0x21
            ins(140, &[0, 0, 0, 0]),              // 0x29: something else
            ins(43, &[]),                         // 0x2f: push -1
            ins(139, &[0x50, 0, 0, 0, 4, 0]),     // 0x31
            ins(21, &[2, 2]),                     // 0x39: locals 2 and 3, one value of 2 cells
            ins(40, &[]),                         // 0x3d: push 7
            ins(139, &[0x50, 0, 0, 0, 3, 0]),     // 0x3f
            ins(144, &[]),
        ]
        .concat();
        let mut d = vec![0u8; 0x200];
        d[0x1C..0x24].copy_from_slice(&MAGIC.to_le_bytes());
        d[0xE8..0xF0].copy_from_slice(&(BASE + 0x180).to_le_bytes());
        d[0xF0..0xF8].copy_from_slice(&(BASE + 0x1E0).to_le_bytes());
        d[0xF8..0xFC].copy_from_slice(&(code.len() as u32).to_le_bytes());
        d[0x180..0x180 + code.len()].copy_from_slice(&code);
        let names: HashMap<u32, String> = [(0x40, "NS::P".to_string())].into();
        let got = calls(&d, 0x50, &names).unwrap();
        assert_eq!(got, [
            (0x16, vec!["NS::P(push.i32 771)".to_string(), "push.i32 634".into(), "push 1".into()]),
            (0x21, vec!["push 98".to_string()]),
            (0x31, vec!["? (3 cells)".to_string(), "push -1".into()]),
            (0x3f, vec!["ldlocs4 2 2".to_string(), "push 7".into()]),
        ]);
    }

    /// With VICERPF_GAME_DIR: every script program of the package lists, and every native it calls is
    /// named with VICERPF_NATIVES (when set).
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_script_program_lists() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let (mut n, mut ins, mut unnamed) = (0, 0usize, 0);
        for a in ctx.archives(&dir).unwrap() {
            for e in a.entries.iter().filter(|e| ctx.name(e).ends_with(".zscript")) {
                let d = a.read(&ctx.exe, e).unwrap();
                let l = disassemble(&d, named()).unwrap_or_else(|err| panic!("{}/{}: {err:#}", a.label, ctx.name(e)));
                n += 1;
                ins += l.lines().filter(|x| x.starts_with("  ")).count();
                unnamed += l.matches("  native native_").count();
            }
        }
        println!("{n} programs, {ins} instructions, {unnamed} natives not named");
        assert_eq!(n, 746);
        assert!(std::env::var_os("VICERPF_NATIVES").is_none() || unnamed == 0);
    }
}
