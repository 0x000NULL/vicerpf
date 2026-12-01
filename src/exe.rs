//! Key material and cipher tables, read from the user's own `game_scarlett_master.exe` at run time.
//! Nothing from the game is stored in this repository.
//!
//! The game's archive cipher is AES-256 in a table-driven ("white-box"-packaged) form: each key is a
//! 4340-byte blob (u32 magic, 60 round-key words, 16 x 256 output-byte tables) and the input byte
//! tables and T-tables are static data in `.rdata`. See docs/FORMAT.md.

use anyhow::{bail, ensure, Context, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

// shortcut: fixed RVAs of the Xbox Series 1.0.2.1 build (checked below), upgrade to signature scans for other builds.
const KEY_TABLE: u32 = 0x66E_5900; // { u64 id<<32 | flags<<24, u64 blob VA, u64 len } x 24
const KEY_TABLE_LEN: usize = 24;
const TOC_IV_TYPE4: u32 = 0x62F_D470; // IV of the TOC A/B span, header +0x2E >> 1 == 4 (key 0x10000001)
const TOC_IV_TYPE1: u32 = 0x62F_D460; // ... == 1 (key 1)
const DEC_IN: u32 = 0x603_6F30; // 16 x 256 input bytes, decryption
const DEC_T: u32 = 0x603_7F30; // 16 x 256 u32 T-tables, decryption
const ENC_IN: u32 = 0x604_0F30;
const ENC_T: u32 = 0x604_1F30;
const EXT_TABLE: u32 = 0x62F_CD30; // char* [platform][0x13]: file type -> extension (0x144EBBC60); row 0 = Xbox Series
const EXT_TYPES: usize = 0x13;
pub const MAGIC_DEC: u32 = 0x4E3B_9B8E; // key blob for CBC decryption (alg 0x10)
pub const MAGIC_ENC: u32 = 0x2718_CE5D; // key blob for CTR (alg 0x11): the encrypt direction

pub struct Tables {
    pub dec_in: [[u8; 256]; 16],
    pub dec_t: Vec<[u32; 256]>,
    pub enc_in: [[u8; 256]; 16],
    pub enc_t: Vec<[u32; 256]>,
}

pub struct Key {
    pub magic: u32,
    pub rk: [u32; 60],
    pub fin: Vec<[u8; 256]>,
}

pub struct Exe {
    pub tables: Tables,
    keys: HashMap<u32, Key>, // flags-2 keys by id
    pub toc_iv4: [u8; 16],
    pub toc_iv1: [u8; 16],
    exts: Vec<String>,
}

struct Rdata {
    va: u32,
    bytes: Vec<u8>,
}

impl Rdata {
    fn at(&self, rva: u32, len: usize) -> Result<&[u8]> {
        let o = rva.checked_sub(self.va).context("address below .rdata")? as usize;
        self.bytes.get(o..o + len).context("address past .rdata")
    }
}

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64le(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

fn read_rdata(path: &Path) -> Result<(u64, Rdata)> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut head = vec![0u8; 0x1000];
    f.read_exact(&mut head)?;
    ensure!(&head[..2] == b"MZ", "{} is not a PE file", path.display());
    let pe = u32le(&head, 0x3C) as usize;
    ensure!(&head[pe..pe + 4] == b"PE\0\0", "{} is not a PE file", path.display());
    let sections = u16::from_le_bytes([head[pe + 6], head[pe + 7]]) as usize;
    let opt = u16::from_le_bytes([head[pe + 20], head[pe + 21]]) as usize;
    let image_base = u64le(&head, pe + 24 + 24);
    for i in 0..sections {
        let s = pe + 24 + opt + i * 40;
        if &head[s..s + 6] == b".rdata" {
            let (vsize, va, rsize, raw) = (u32le(&head, s + 8), u32le(&head, s + 12), u32le(&head, s + 16), u32le(&head, s + 20));
            let mut bytes = vec![0u8; rsize.max(vsize) as usize];
            f.seek(SeekFrom::Start(raw as u64))?;
            f.read_exact(&mut bytes[..rsize as usize])?;
            return Ok((image_base, Rdata { va, bytes }));
        }
    }
    bail!("{} has no .rdata section", path.display())
}

impl Exe {
    pub fn load(path: &Path) -> Result<Exe> {
        let (base, rd) = read_rdata(path)?;
        let bytes16 = |rva: u32| -> Result<[[u8; 256]; 16]> {
            let b = rd.at(rva, 16 * 256)?;
            Ok(std::array::from_fn(|i| b[i * 256..(i + 1) * 256].try_into().unwrap()))
        };
        let t16 = |rva: u32| -> Result<Vec<[u32; 256]>> {
            let b = rd.at(rva, 16 * 1024)?;
            Ok((0..16).map(|i| std::array::from_fn(|j| u32le(b, i * 1024 + j * 4))).collect())
        };
        let tables = Tables { dec_in: bytes16(DEC_IN)?, dec_t: t16(DEC_T)?, enc_in: bytes16(ENC_IN)?, enc_t: t16(ENC_T)? };
        let mut keys = HashMap::new();
        let table = rd.at(KEY_TABLE, KEY_TABLE_LEN * 24)?;
        for i in 0..KEY_TABLE_LEN {
            let (tag, va, len) = (u64le(table, i * 24), u64le(table, i * 24 + 8), u64le(table, i * 24 + 16));
            if (tag >> 24) & 0xFF != 2 || len != 4340 {
                continue; // other directions / non-AES entries
            }
            let blob = rd.at((va - base) as u32, 4340).context("key blob outside .rdata")?;
            let key = Key {
                magic: u32le(blob, 0),
                rk: std::array::from_fn(|w| u32le(blob, 4 + w * 4)),
                fin: (0..16).map(|t| blob[244 + t * 256..244 + (t + 1) * 256].try_into().unwrap()).collect(),
            };
            keys.insert((tag >> 32) as u32, key);
        }
        let toc = keys.get(&0x1000_0001).context("key 0x10000001 missing")?;
        ensure!(
            toc.magic == MAGIC_DEC,
            "{} is not the Xbox Series 1.0.2.1 executable (key table not where expected)",
            path.display()
        );
        let ptrs = rd.at(EXT_TABLE, EXT_TYPES * 8)?;
        let exts = (0..EXT_TYPES)
            .map(|t| {
                let b = rd.at((u64le(ptrs, t * 8) - base) as u32, 16)?;
                Ok(String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(0)]).into_owned())
            })
            .collect::<Result<Vec<_>>>()
            .context("reading the extension table")?;
        ensure!(exts[0] == "rpf", "unexpected extension table in {}", path.display());
        Ok(Exe {
            exts,
            tables,
            keys,
            toc_iv4: rd.at(TOC_IV_TYPE4, 16)?.try_into().unwrap(),
            toc_iv1: rd.at(TOC_IV_TYPE1, 16)?.try_into().unwrap(),
        })
    }

    pub fn key(&self, id: u32, magic: u32) -> Result<&Key> {
        let k = self.keys.get(&id).with_context(|| format!("no key 0x{id:08X} in the executable"))?;
        ensure!(k.magic == magic, "key 0x{id:08X} is of another kind (magic {:08X})", k.magic);
        Ok(k)
    }

    /// The extension of file type `ty` ("rpf", "ztd", ...). Types past the table are registered at run
    /// time by the game and have none here.
    pub fn ext(&self, ty: u8) -> Option<&str> {
        self.exts.get(ty as usize).map(String::as_str)
    }

    /// The executable beside or above `start` (an archive or the game folder).
    pub fn find(start: &Path) -> Result<PathBuf> {
        let mut dir = if start.is_dir() { Some(start) } else { start.parent() };
        while let Some(d) = dir {
            let p = d.join("game_scarlett_master.exe");
            if p.is_file() {
                return Ok(p);
            }
            dir = d.parent();
        }
        bail!("game_scarlett_master.exe not found above {}: pass --exe", start.display())
    }
}
