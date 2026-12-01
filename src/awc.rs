//! AWC audio to Ogg Opus, without decoding: GTA VI's AWC streams (codec 0x0B) carry Opus packets, which
//! the console's audio processor (xapu) decodes. They go into an Ogg Opus file as they are.
//!
//! - Header: "ADAT", u32 flags (0xFF00_0001 masked), u32 stream count n, u32 end of the tags. Without
//!   flag 0x10000 (vgmstream's layout, GTA V): n u32 = hash (29 bits) | tag count << 29, then the tags.
//!   With it: (flag 0x400000: one u32 first), n u16 = each stream's first tag, (2n + 1) u32, then the
//!   tags up to the header's end.
//! - Tag: u64 = type << 56 | size << 28 | offset. 0x55 data, 0x48 music header (blocked data), 0x76
//!   sound header (u32 samples, u16 rate at +8, codec at +0x1C).
//! - Data: 2 KiB pages of u16 length + Opus packet, until a zero length. Music data is blocks of the
//!   header's block size: per channel { start, pages, skip, samples } (16 bytes), a u32 per page,
//!   padding to 2 KiB, then each channel's pages.

use anyhow::{bail, ensure, Context, Result};

const PAGE: usize = 0x800;
/// Samples at 48 kHz an Opus encoder (libopus) puts ahead of the signal: an AWC's packets decode to
/// this many more samples than its header gives.
const PRE_SKIP: u16 = 312;

pub struct Stream {
    pub hash: u32,
    pub packets: Vec<Vec<u8>>,
    /// Samples (per channel) the header gives, when it does.
    pub samples: Option<u64>,
}

fn rd16(d: &[u8], o: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(d.get(o..o + 2).context("AWC: read past the end")?.try_into()?))
}
fn rd32(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("AWC: read past the end")?.try_into()?))
}
fn rd64(d: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(d.get(o..o + 8).context("AWC: read past the end")?.try_into()?))
}

/// The packets of one 2 KiB page.
fn page(d: &[u8], out: &mut Vec<Vec<u8>>) {
    let mut o = 0;
    while o + 2 <= d.len() {
        let n = u16::from_le_bytes([d[o], d[o + 1]]) as usize;
        if n == 0 || o + 2 + n > d.len() {
            break;
        }
        out.push(d[o + 2..o + 2 + n].to_vec());
        o += 2 + n;
    }
}

/// Each stream's tags: (hash, [(type, size, offset)]).
fn tags(d: &[u8]) -> Result<Vec<(u32, Vec<(u8, usize, usize)>)>> {
    ensure!(d.starts_with(b"ADAT"), "not an AWC file");
    let flags = rd32(d, 4)?;
    ensure!(flags & 0xFF00_FFFF == 0xFF00_0001, "AWC flags 0x{flags:08X} are not known");
    let (n, end) = (rd32(d, 8)? as usize, rd32(d, 12)? as usize);
    ensure!(n < 4096 && end <= d.len(), "AWC header out of range");
    let tag = |o: usize| -> Result<(u8, usize, usize)> {
        let v = rd64(d, o)?;
        Ok(((v >> 56) as u8, ((v >> 28) & 0xFFF_FFFF) as usize, (v & 0xFFF_FFFF) as usize))
    };
    let mut out = Vec::new();
    if flags & 0x1_0000 == 0 {
        let mut t = 0x10 + 4 * n;
        for i in 0..n {
            let v = rd32(d, 0x10 + 4 * i)?;
            let mut list = Vec::new();
            for _ in 0..v >> 29 {
                list.push(tag(t)?);
                t += 8;
            }
            out.push((v & 0x1FFF_FFFF, list));
        }
    } else {
        let at = 0x10 + if flags & 0x40_0000 != 0 { 4 } else { 0 };
        let starts: Vec<usize> = (0..n).map(|i| rd16(d, at + 2 * i).map(usize::from)).collect::<Result<_>>()?;
        let hashes = at + 2 * n;
        let first = hashes + 4 * (2 * n + 1);
        ensure!(first <= end, "AWC tags out of range");
        let count = (end - first) / 8;
        for i in 0..n {
            let stop = if i + 1 < n { starts[i + 1] } else { count };
            ensure!(starts[i] <= stop && stop <= count, "AWC tag starts out of order");
            out.push((rd32(d, hashes + 4 * i)?, (starts[i]..stop).map(|k| tag(first + 8 * k)).collect::<Result<_>>()?));
        }
    }
    Ok(out)
}

/// The Opus streams of an AWC file: one per sound, or one per channel of a music stream.
pub fn streams(d: &[u8]) -> Result<Vec<Stream>> {
    let mut out = Vec::new();
    for (hash, list) in tags(d)? {
        let find = |ty: u8| list.iter().find(|t| t.0 == ty).copied();
        let Some((_, size, off)) = find(0x55) else { continue };
        let data = d.get(off..off + size).context("AWC data out of range")?;
        if let Some((_, _, m)) = find(0x48) {
            let (blocks, block, channels) = (rd32(d, m)? as usize, rd32(d, m + 4)? as usize, rd32(d, m + 8)? as usize);
            ensure!(channels > 0 && channels <= 32 && block >= PAGE, "AWC music header out of range");
            let codec = d[m + 0xC + 0xC];
            if codec != 0x0B {
                bail!("AWC codec 0x{codec:02X} is not Opus");
            }
            let mut chans: Vec<Stream> = (0..channels)
                .map(|c| Ok(Stream { hash: rd32(d, m + 0xC + 0x10 * c)?, packets: Vec::new(), samples: None }))
                .collect::<Result<_>>()?;
            for b in 0..blocks.max(1) {
                let Some(blk) = data.get(b * block..) else { break };
                let pages: Vec<usize> = (0..channels).map(|c| rd32(blk, 0x10 * c + 4).map(|v| v as usize)).collect::<Result<_>>()?;
                let head = 0x10 * channels + 4 * pages.iter().sum::<usize>();
                let mut at = head.div_ceil(PAGE) * PAGE;
                for (c, &np) in pages.iter().enumerate() {
                    for p in 0..np {
                        let s = at + p * PAGE;
                        page(blk.get(s..s + PAGE).context("AWC page out of range")?, &mut chans[c].packets);
                    }
                    at += np * PAGE;
                }
            }
            out.extend(chans);
        } else {
            let samples = match find(0x76) {
                Some((_, _, h)) => {
                    let codec = *d.get(h + 0x1C).context("AWC header out of range")?;
                    if codec != 0x0B {
                        bail!("AWC codec 0x{codec:02X} is not Opus");
                    }
                    Some(rd32(d, h)? as u64)
                }
                None => None,
            };
            let mut packets = Vec::new();
            for p in data.chunks(PAGE) {
                page(p, &mut packets);
            }
            out.push(Stream { hash, packets, samples });
        }
    }
    Ok(out)
}

/// Samples at 48 kHz in one Opus packet (RFC 6716 3.1), or None if it is malformed.
fn packet_samples(p: &[u8]) -> Option<u64> {
    let toc = *p.first()?;
    let config = toc >> 3;
    let frame = match config {
        0..=11 => [480, 960, 1920, 2880][(config & 3) as usize],
        12..=15 => [480, 960][(config & 1) as usize],
        _ => [120, 240, 480, 960][(config & 3) as usize],
    };
    let frames = match toc & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => (*p.get(1)? & 0x3F) as u64,
    };
    Some(frame * frames)
}

/// One stream as an Ogg Opus file.
pub fn ogg_opus(s: &Stream) -> Result<Vec<u8>> {
    let first = s.packets.first().context("no Opus packets")?;
    let channels: u8 = if first[0] & 4 != 0 { 2 } else { 1 };
    let mut head = b"OpusHead".to_vec();
    head.push(1);
    head.push(channels);
    head.extend_from_slice(&PRE_SKIP.to_le_bytes());
    head.extend_from_slice(&48_000u32.to_le_bytes());
    head.extend_from_slice(&[0, 0, 0]); // gain, mapping family 0
    let mut tags = b"OpusTags".to_vec();
    let vendor = concat!("vicerpf ", env!("CARGO_PKG_VERSION"));
    tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    tags.extend_from_slice(vendor.as_bytes());
    tags.extend_from_slice(&0u32.to_le_bytes());
    let mut out = Vec::new();
    {
        use ogg::writing::{PacketWriteEndInfo as End, PacketWriter};
        let mut w = PacketWriter::new(&mut out);
        let serial = s.hash;
        w.write_packet(head, serial, End::EndPage, 0)?;
        w.write_packet(tags, serial, End::EndPage, 0)?;
        let total: u64 = s.packets.iter().map(|p| packet_samples(p).unwrap_or(0)).sum();
        // the header's count, when it fits, trims the end
        let end = PRE_SKIP as u64 + s.samples.filter(|&n| n + PRE_SKIP as u64 <= total).unwrap_or(total.saturating_sub(PRE_SKIP as u64));
        let mut pos = 0u64;
        for (i, p) in s.packets.iter().enumerate() {
            pos += packet_samples(p).context("malformed Opus packet")?;
            let last = i + 1 == s.packets.len();
            let gp = if last { end } else { pos.min(end) };
            w.write_packet(p.clone(), serial, if last { End::EndStream } else if i % 50 == 49 { End::EndPage } else { End::NormalPacket }, gp)?;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-sound AWC (vgmstream layout) with two 20 ms mono packets in one page.
    #[test]
    fn a_sound_becomes_an_ogg_opus_stream() {
        let mut d = b"ADAT".to_vec();
        d.extend_from_slice(&0xFF02_0001u32.to_le_bytes());
        d.extend_from_slice(&1u32.to_le_bytes());
        d.extend_from_slice(&0x24u32.to_le_bytes());
        d.extend_from_slice(&(0x1234u32 | 2 << 29).to_le_bytes()); // hash, 2 tags
        let (data_at, hdr_at) = (0x800u64, 0x40u64);
        d.extend_from_slice(&(0x55u64 << 56 | 0x800 << 28 | data_at).to_le_bytes());
        d.extend_from_slice(&(0x76u64 << 56 | 0x20 << 28 | hdr_at).to_le_bytes());
        d.resize(0x40, 0);
        let mut h = vec![0u8; 0x20];
        h[..4].copy_from_slice(&(1920u32 - 312).to_le_bytes());
        h[8..10].copy_from_slice(&48000u16.to_le_bytes());
        h[0x1C] = 0x0B;
        d.extend_from_slice(&h);
        d.resize(0x800, 0);
        for _ in 0..2 {
            d.extend_from_slice(&3u16.to_le_bytes());
            d.extend_from_slice(&[0xF8, 0xAA, 0xBB]); // CELT FB 20 ms mono
        }
        d.resize(0x1000, 0);
        let s = streams(&d).unwrap();
        assert_eq!((s.len(), s[0].hash, s[0].packets.len(), s[0].samples), (1, 0x1234, 2, Some(1608)));
        let ogg = ogg_opus(&s[0]).unwrap();
        assert!(ogg.starts_with(b"OggS") && ogg.windows(8).any(|w| w == b"OpusHead"));
    }
}
