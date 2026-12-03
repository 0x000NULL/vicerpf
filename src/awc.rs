//! AWC audio to Ogg Opus, without decoding: GTA VI's AWC streams (codec 0x0B) carry Opus packets, which
//! the console's audio processor (xapu) decodes. They go into an Ogg Opus file as they are.
//!
//! - Header: "ADAT", u32 flags (0xFF00_0001 masked), u32 stream count n, u32 end of the tags; then,
//!   each when its flag is set, one u32 (0x400000), n u16 = each stream's first tag (0x10000), one u32
//!   and n u32 (0x200000); then n u32 = hash (29 bits) | tag count << 29, then the tags. Without the
//!   three flags this is vgmstream's layout (GTA V).
//! - Tag: u64 = type << 56 | size << 28 | offset. 0x55 data, 0x48 music header (blocked data), 0x76
//!   sound header (u32 samples, u16 rate at +8, codec at +0x1C).
//! - Data: 2 KiB pages of u16 length + Opus packet, until a zero length. Music data is blocks of the
//!   header's block size: per channel { start, pages, skip, samples, 0, 0 } (24 bytes), a u32 per page (its first sample),
//!   padding to 2 KiB, then each channel's pages.

use anyhow::{bail, ensure, Context, Result};

const PAGE: usize = 0x800;

/// A tag: type, size, offset, and where the tag itself is.
type Tag = (u8, usize, usize, usize);
/// Samples at 48 kHz an Opus encoder (libopus) puts ahead of the signal: an AWC's packets decode to
/// this many more samples than its header gives.
const PRE_SKIP: u16 = 312;

pub struct Stream {
    pub hash: u32,
    pub packets: Vec<Vec<u8>>,
    /// Samples (per channel) the header gives, when it does.
    pub samples: Option<u64>,
    /// A sound: its stream (tag list) in the file; None for a channel of a music stream.
    pub src: Option<usize>,
    /// A channel of a music stream: (its stream's tag list, the channel).
    pub music: Option<(usize, usize)>,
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

/// Each stream's tags: (hash, [(type, size, offset, where the tag is)]). The header is walked as the
/// game's reader 0x1401107C0 walks it: after 16 bytes, one u32 when flag 0x400000 is set, n u16 (each
/// stream's first tag) when 0x10000 is, one u32 and n u32 when 0x200000 is; then the stream words.
/// In all 71,676 AWC files of the package the stream words' tag counts add up to the tags before the
/// header's end, and with 0x10000 each stream's first tag by them is its u16, so the u16s are not read.
fn tags(d: &[u8]) -> Result<Vec<(u32, Vec<Tag>)>> {
    ensure!(d.starts_with(b"ADAT"), "not an AWC file");
    let flags = rd32(d, 4)?;
    ensure!(flags & 0xFF00_FFFF == 0xFF00_0001, "AWC flags 0x{flags:08X} are not known");
    let (n, end) = (rd32(d, 8)? as usize, rd32(d, 12)? as usize);
    ensure!(n <= end / 4 && end <= d.len(), "AWC header out of range");
    let tag = |o: usize| -> Result<Tag> {
        let v = rd64(d, o)?;
        Ok(((v >> 56) as u8, ((v >> 28) & 0xFFF_FFFF) as usize, (v & 0xFFF_FFFF) as usize, o))
    };
    let mut at = 0x10;
    for (flag, skip) in [(0x40_0000, 4), (0x1_0000, 2 * n), (0x20_0000, 4 + 4 * n)] {
        if flags & flag != 0 {
            at += skip;
        }
    }
    let mut t = at + 4 * n;
    ensure!(t <= end, "AWC tags out of range");
    let mut out = Vec::new();
    for i in 0..n {
        let v = rd32(d, at + 4 * i)?;
        let mut list = Vec::new();
        for _ in 0..v >> 29 {
            list.push(tag(t)?);
            t += 8;
        }
        out.push((v & 0x1FFF_FFFF, list));
    }
    Ok(out)
}

/// The Opus streams of an AWC file: one per sound, or one per channel of a music stream.
pub fn streams(d: &[u8]) -> Result<Vec<Stream>> {
    let mut out = Vec::new();
    for (k, (hash, list)) in tags(d)?.into_iter().enumerate() {
        let find = |ty: u8| list.iter().find(|t| t.0 == ty).copied();
        let Some((_, size, off, _)) = find(0x55) else { continue };
        let data = d.get(off..off + size).context("AWC data out of range")?;
        if let Some((_, _, m, _)) = find(0x48) {
            let (blocks, block, channels) = (rd32(d, m)? as usize, rd32(d, m + 4)? as usize, rd32(d, m + 8)? as usize);
            ensure!(channels > 0 && channels <= 32 && block >= PAGE, "AWC music header out of range");
            let codec = d[m + 0xC + 0xC];
            if codec != 0x0B {
                bail!("AWC codec 0x{codec:02X} is not Opus");
            }
            let mut chans: Vec<Stream> = (0..channels)
                .map(|c| Ok(Stream { hash: rd32(d, m + 0xC + 0x10 * c)?, packets: Vec::new(), samples: None, src: None, music: Some((k, c)) }))
                .collect::<Result<_>>()?;
            for b in 0..blocks.max(1) {
                let Some(blk) = data.get(b * block..) else { break };
                let pages: Vec<usize> = (0..channels).map(|c| rd32(blk, 0x18 * c + 4).map(|v| v as usize)).collect::<Result<_>>()?;
                let head = 0x18 * channels + 4 * pages.iter().sum::<usize>();
                let mut at = head.div_ceil(PAGE) * PAGE;
                for (c, &np) in pages.iter().enumerate() {
                    for p in 0..np {
                        let s = at + p * PAGE;
                        page(blk.get(s..s + PAGE).context("AWC page out of range")?, &mut chans[c].packets);
                    }
                    at += np * PAGE;
                }
            }
            // the header's length (in units: samples times the Opus stream's channels) trims the end
            for (c, s) in chans.iter_mut().enumerate() {
                let per = if s.packets.first().is_some_and(|p| p[0] & 4 != 0) { 2 } else { 1 };
                s.samples = Some(rd32(d, m + 0xC + 0x10 * c + 4)? as u64 / per);
            }
            out.extend(chans);
        } else {
            let samples = match find(0x76) {
                Some((_, _, h, _)) => {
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
            out.push(Stream { hash, packets, samples, src: Some(k), music: None });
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

/// The packets, the samples per channel (pre-skip removed, from the last granule position) and the
/// channel count of an Ogg Opus file.
pub fn read_ogg(bytes: &[u8]) -> Result<(Vec<Vec<u8>>, u64, u8)> {
    let mut r = ogg::PacketReader::new(std::io::Cursor::new(bytes));
    let head = r.read_packet()?.context("an empty Ogg file")?;
    ensure!(head.data.starts_with(b"OpusHead") && head.data.len() >= 19, "not an Ogg Opus file");
    let (channels, pre_skip) = (head.data[9], u16::from_le_bytes([head.data[10], head.data[11]]));
    let tags = r.read_packet()?.context("no OpusTags")?;
    ensure!(tags.data.starts_with(b"OpusTags"), "no OpusTags");
    let (mut packets, mut end) = (Vec::new(), 0);
    while let Some(p) = r.read_packet()? {
        end = p.absgp_page();
        packets.push(p.data);
    }
    ensure!(!packets.is_empty(), "no audio packets");
    Ok((packets, end.saturating_sub(pre_skip as u64), channels))
}

/// Packets in 2 KiB pages (u16 length + packet, a page ending where the next packet does not fit),
/// and the seek table (tag 0xA3): each page's first sample, then the last packet's.
fn paged(packets: &[Vec<u8>]) -> Result<(Vec<u8>, Vec<u32>)> {
    let (mut data, mut table, mut at, mut used) = (Vec::new(), Vec::new(), 0u64, PAGE);
    for p in packets {
        ensure!(!p.is_empty() && p.len() + 4 <= PAGE, "an Opus packet of {} bytes does not fit a page", p.len());
        if used + 2 + p.len() + 2 > PAGE {
            data.resize(data.len().next_multiple_of(PAGE), 0);
            table.push(at as u32);
            used = 0;
        }
        data.extend_from_slice(&(p.len() as u16).to_le_bytes());
        data.extend_from_slice(p);
        used += 2 + p.len();
        at += packet_samples(p).context("malformed Opus packet")?;
    }
    data.resize(data.len().next_multiple_of(PAGE), 0);
    table.push((at - packet_samples(packets.last().unwrap()).unwrap()) as u32);
    Ok((data, table))
}

/// Writes `bytes` at the end of `out` and points tag `t` at them.
fn put_tag(out: &mut Vec<u8>, t: Tag, bytes: &[u8]) -> Result<()> {
    out.resize(out.len().next_multiple_of(16), 0);
    let (size, off) = (bytes.len(), out.len());
    ensure!(size < 1 << 28 && off < 1 << 28, "the AWC file would pass 256 MiB");
    out.extend_from_slice(bytes);
    let v = (t.0 as u64) << 56 | (size as u64) << 28 | off as u64;
    out[t.3..t.3 + 8].copy_from_slice(&v.to_le_bytes());
    Ok(())
}

/// Units the music tables count a packet in: its samples times the channels of its Opus stream.
fn units(p: &[u8]) -> u64 {
    packet_samples(p).unwrap_or(0) * if p.first().is_some_and(|t| t & 4 != 0) { 2 } else { 1 }
}

/// Packets into 2 KiB pages, each page with the units before it.
fn pages(packets: &[Vec<u8>]) -> Result<Vec<(Vec<u8>, u64)>> {
    let mut out: Vec<(Vec<u8>, u64)> = Vec::new();
    let mut at = 0;
    for p in packets {
        ensure!(!p.is_empty() && p.len() + 4 <= PAGE, "an Opus packet of {} bytes does not fit a page", p.len());
        if out.last().is_none_or(|(pg, _)| pg.len() + 2 + p.len() + 2 > PAGE) {
            out.push((Vec::with_capacity(PAGE), at));
        }
        let pg = &mut out.last_mut().unwrap().0;
        pg.extend_from_slice(&(p.len() as u16).to_le_bytes());
        pg.extend_from_slice(p);
        at += units(p);
    }
    for (pg, _) in &mut out {
        pg.resize(PAGE, 0);
    }
    Ok(out)
}

/// A music stream's data from each channel's packets: blocks of `block` bytes (the last cut to its
/// pages), each taking as many packets from every channel as fit: per channel { -1, pages, 0, units,
/// 0, 0 }, each page's first unit, padding to 2 KiB, then each channel's pages. Also each block's
/// first unit (tag 0xA3).
fn music_data(chans: &[Vec<Vec<u8>>], block: usize) -> Result<(Vec<u8>, Vec<u32>)> {
    let ch = chans.len();
    let (mut pos, mut at) = (vec![0usize; ch], vec![0u64; ch]);
    let (mut data, mut a3) = (Vec::new(), Vec::new());
    let layout = |pos: &[usize], k: usize| -> Result<Vec<Vec<(Vec<u8>, u64)>>> {
        (0..ch).map(|c| pages(&chans[c][pos[c]..(pos[c] + k).min(chans[c].len())])).collect()
    };
    let size = |l: &[Vec<(Vec<u8>, u64)>]| {
        let n: usize = l.iter().map(Vec::len).sum();
        (0x18 * ch + 4 * n).next_multiple_of(PAGE) + n * PAGE
    };
    while (0..ch).any(|c| pos[c] < chans[c].len()) {
        let most = (0..ch).map(|c| chans[c].len() - pos[c]).max().unwrap();
        // the most packets per channel that fit the block
        let (mut lo, mut hi) = (1, most);
        ensure!(size(&layout(&pos, 1)?) < block, "one packet per channel does not fit a {block}-byte block");
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            if size(&layout(&pos, mid)?) < block { lo = mid } else { hi = mid - 1 }
        }
        let l = layout(&pos, lo)?;
        let mut blk = Vec::with_capacity(block);
        for (c, ps) in l.iter().enumerate() {
            let n = (pos[c] + lo).min(chans[c].len()) - pos[c];
            let mut u: u64 = chans[c][pos[c]..pos[c] + n].iter().map(|p| units(p)).sum();
            // a channel's last block does not count its last packet (as a sound's seek table)
            if n > 0 && pos[c] + n == chans[c].len() {
                u -= units(&chans[c][pos[c] + n - 1]);
            }
            for v in [u32::MAX, ps.len() as u32, 0, u as u32, 0, 0] {
                blk.extend_from_slice(&v.to_le_bytes());
            }
        }
        for (c, ps) in l.iter().enumerate() {
            for (_, first) in ps {
                blk.extend_from_slice(&((at[c] + first) as u32).to_le_bytes());
            }
        }
        blk.resize(blk.len().next_multiple_of(PAGE), 0);
        for ps in &l {
            for (pg, _) in ps {
                blk.extend_from_slice(pg);
            }
        }
        a3.push(at[0] as u32);
        for c in 0..ch {
            let n = (pos[c] + lo).min(chans[c].len()) - pos[c];
            at[c] += chans[c][pos[c]..pos[c] + n].iter().map(|p| units(p)).sum::<u64>();
            pos[c] += n;
        }
        if (0..ch).any(|c| pos[c] < chans[c].len()) {
            blk.resize(block, 0);
        }
        data.extend_from_slice(&blk);
    }
    Ok((data, a3))
}

/// `d` with music channels replaced: the stream at tag list `k` laid out again (data, block table,
/// header block count and per-channel lengths); `edits` are (channel, packets, samples per channel).
fn import_music(out: &mut Vec<u8>, d: &[u8], list: &[Tag], chans: Vec<Vec<Vec<u8>>>, edits: &[(usize, u64)]) -> Result<()> {
    let find = |ty: u8| list.iter().find(|t| t.0 == ty).copied();
    let (_, _, m, _) = find(0x48).context("not a music stream")?;
    let block = rd32(d, m + 4)? as usize;
    let (data, a3) = music_data(&chans, block)?;
    put_tag(out, find(0x55).unwrap(), &data)?;
    if let Some(t) = find(0xA3) {
        put_tag(out, t, &a3.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())?;
    }
    out[m..m + 4].copy_from_slice(&(a3.len() as u32).to_le_bytes());
    for &(c, samples) in edits {
        let stereo = chans[c].first().is_some_and(|p| p[0] & 4 != 0);
        let u = samples * if stereo { 2 } else { 1 };
        ensure!(u <= u32::MAX as u64, "channel {c} is too long");
        let r = m + 0xC + 0x10 * c + 4;
        out[r..r + 4].copy_from_slice(&(u as u32).to_le_bytes());
    }
    Ok(())
}

/// `d` with streams replaced: (index in `streams`, Ogg Opus file). A sound's new pages, seek table
/// and peak list go at the end of the file and their tags point there, and its format header (0x76)
/// gets the new sample count; a music stream (one or more channels replaced) is laid out again,
/// block by block (`music_data`). Streams whose packets and length are unchanged are left alone.
/// shortcut: a sound's peak levels (0x36, one u16 per 4096 samples) are the old ones, cut or extended
/// with the last, not measured: that needs an Opus decoder.
pub fn import(d: &[u8], edits: &[(usize, Vec<u8>)]) -> Result<Vec<u8>> {
    let all = tags(d)?;
    let ss = streams(d)?;
    let mut out = d.to_vec();
    let mut music: std::collections::BTreeMap<usize, Vec<(usize, Vec<Vec<u8>>, u64)>> = Default::default();
    let stereo = |p: &[Vec<u8>]| p.first().is_some_and(|p| p[0] & 4 != 0);
    for (i, ogg) in edits {
        let s = ss.get(*i).with_context(|| format!("there is no stream {i}"))?;
        let (packets, samples, channels) = read_ogg(ogg)?;
        if packets == s.packets && Some(samples) == s.samples {
            continue;
        }
        ensure!(stereo(&packets) == stereo(&s.packets), "stream {i}: {channels} channel(s), it has {}", if stereo(&s.packets) { 2 } else { 1 });
        if let Some((k, c)) = s.music {
            music.entry(k).or_default().push((c, packets, samples));
            continue;
        }
        let k = s.src.context("stream without tags")?;
        ensure!(samples <= u32::MAX as u64, "stream {i} is too long");
        let (data, table) = paged(&packets)?;
        let list = &all[k].1;
        let find = |ty: u8| list.iter().find(|t| t.0 == ty).copied();
        put_tag(&mut out, find(0x55).unwrap(), &data)?;
        if let Some(t) = find(0xA3) {
            put_tag(&mut out, t, &table.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())?;
        }
        if let Some(t) = find(0x36) {
            let old: Vec<u16> = d[t.2..t.2 + t.1].chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
            let n = (samples / 4096).saturating_sub(1) as usize;
            let peaks: Vec<u8> = (0..n).flat_map(|j| old.get(j).or(old.last()).copied().unwrap_or(0x7FFF).to_le_bytes()).collect();
            put_tag(&mut out, t, &peaks)?;
        }
        if let Some((_, _, h, _)) = find(0x76) {
            out[h..h + 4].copy_from_slice(&(samples as u32).to_le_bytes());
            out[h + 0xC..h + 0x10].copy_from_slice(&(samples as u32).to_le_bytes());
        }
    }
    for (k, edits) in music {
        let mut chans: Vec<Vec<Vec<u8>>> = ss.iter().filter(|s| s.music.is_some_and(|m| m.0 == k)).map(|s| s.packets.clone()).collect();
        let mut lens = Vec::new();
        for (c, packets, samples) in edits {
            chans[c] = packets;
            lens.push((c, samples));
        }
        import_music(&mut out, d, &all[k].1, chans, &lens)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With VICERPF_AWC_FILES (AWC files, separated by ;): each one-channel music stream's packets laid
    /// out again give its own data and block table, byte for byte; a multi-channel one's read back.
    #[test]
    #[ignore]
    fn music_lays_out_as_the_game_does() {
        let Some(files) = std::env::var_os("VICERPF_AWC_FILES") else { return };
        let mut n = 0;
        for f in files.to_string_lossy().split(';') {
            let d = std::fs::read(f).unwrap();
            let all = tags(&d).unwrap();
            let ss = streams(&d).unwrap();
            for (k, (_, list)) in all.iter().enumerate() {
                let find = |ty: u8| list.iter().find(|t| t.0 == ty).copied();
                let (Some((_, _, m, _)), Some((_, size, off, _))) = (find(0x48), find(0x55)) else { continue };
                let chans: Vec<Vec<Vec<u8>>> = ss.iter().filter(|s| s.music.is_some_and(|x| x.0 == k)).map(|s| s.packets.clone()).collect();
                if chans.len() > 1 {
                    // the game repeats a page that crosses a block's start (with a skip); vicerpf
                    // starts each block on a packet instead: the same packets read back
                    let mut out = d.clone();
                    import_music(&mut out, &d, list, chans.clone(), &[]).unwrap();
                    let back: Vec<Vec<Vec<u8>>> = streams(&out).unwrap().into_iter().filter(|s| s.music.is_some_and(|x| x.0 == k)).map(|s| s.packets).collect();
                    assert!(back == chans, "{f}: stream {k} packets");
                    n += 1;
                    continue;
                }
                let (data, a3) = music_data(&chans, rd32(&d, m + 4).unwrap() as usize).unwrap();
                if data.len() != size {
                    let blk = rd32(&d, m + 4).unwrap() as usize;
                    let recs = |x: &[u8]| (0..x.len().div_ceil(blk)).map(|b| (rd32(x, b * blk + 4).unwrap(), rd32(x, b * blk + 12).unwrap())).collect::<Vec<_>>();
                    eprintln!("ours {:?} a3 {:?}\nstored {:?}", recs(&data), a3, recs(&d[off..off + size]));
                }
                assert_eq!(data.len(), size, "{f}: stream {k} size");
                if let Some(i) = (0..size).find(|&i| data[i] != d[off + i]) {
                    eprintln!("first difference at 0x{i:x}: ours {:02x?} stored {:02x?}", &data[i.saturating_sub(8)..(i + 24).min(size)], &d[off + i.saturating_sub(8)..off + (i + 24).min(size)]);
                }
                assert!(data == d[off..off + size], "{f}: stream {k} data");
                if let Some((_, s, o, _)) = find(0xA3) {
                    let orig: Vec<u32> = d[o..o + s].chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
                    assert_eq!(a3, orig, "{f}: stream {k} block table");
                }
                n += 1;
            }
        }
        eprintln!("{n} music streams laid out as stored");
        assert!(n > 0);
    }

    /// Every AWC header of the package (VICERPF_GAME_DIR; the header bytes of each untyped entry
    /// alone): walked as the game's reader 0x1401107C0 walks it, the stream counts account for every
    /// tag before the header's end (and with bit 16 each stream's first tag is its u16), and `tags`
    /// gives the same ids and tags. Prints, per flags value: files, read the same, same tags (ids
    /// aside), accounted for.
    #[test]
    #[ignore]
    fn every_awc_header_reads_as_the_games_reader_walks_it() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let mut seen = std::collections::BTreeMap::<u32, [usize; 4]>::new();
        for a in ctx.archives(&dir).unwrap() {
            for e in a.entries.iter().filter(|e| e.chunks.is_empty() && e.cipher.is_none() && e.stored >= 16) {
                let head = a.src.read_at(a.base + e.offset, 16).unwrap();
                if !head.starts_with(b"ADAT") {
                    continue;
                }
                let d = a.src.read_at(a.base + e.offset, (rd32(&head, 12).unwrap() as u64).min(e.size) as usize).unwrap();
                let (flags, n) = (rd32(&d, 4).unwrap(), rd32(&d, 8).unwrap() as usize);
                // the game's walk: each stream's (id, where its tags are), and whether it accounts for them
                let walk = || -> Option<(Vec<(u32, Vec<usize>)>, bool)> {
                    let mut at = 0x10 + if flags & 0x40_0000 != 0 { 4 } else { 0 };
                    let starts = if flags & 0x1_0000 != 0 { Some((0..n).map(|i| d.get(at + 2 * i..at + 2 * i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))).collect::<Option<Vec<u16>>>()?) } else { None };
                    at += if starts.is_some() { 2 * n } else { 0 } + if flags & 0x20_0000 != 0 { 4 + 4 * n } else { 0 };
                    let first = at + 4 * n;
                    let (mut out, mut run, mut firsts) = (Vec::new(), 0, Vec::new());
                    for i in 0..n {
                        let w = rd32(&d, at + 4 * i).ok()?;
                        firsts.push(run as u16);
                        out.push((w & 0x1FFF_FFFF, (run..run + (w >> 29) as usize).map(|k| first + 8 * k).collect()));
                        run += (w >> 29) as usize;
                    }
                    Some((out, first + 8 * run == d.len() && starts.is_none_or(|s| s == firsts)))
                };
                let (game, accounted) = walk().unwrap_or_default();
                let ours: Option<Vec<(u32, Vec<usize>)>> = tags(&d).ok().map(|t| t.into_iter().map(|(h, l)| (h, l.iter().map(|x| x.3).collect())).collect());
                let s = seen.entry(flags).or_default();
                s[0] += 1;
                s[1] += (ours.as_ref() == Some(&game)) as usize;
                s[2] += ours.is_some_and(|o| o.iter().map(|x| &x.1).eq(game.iter().map(|x| &x.1))) as usize;
                s[3] += accounted as usize;
            }
        }
        for (flags, s) in &seen {
            println!("flags 0x{flags:08X}: {} files, {} read the same, {} with the same tags, {} accounted for", s[0], s[1], s[2], s[3]);
        }
        println!("{} AWC files", seen.values().map(|s| s[0]).sum::<usize>());
        assert!(!seen.is_empty() && seen.values().all(|s| s[0] == s[1] && s[0] == s[3]));
    }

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

        // back: the same Ogg leaves the file as it is; other packets replace the sound's
        assert_eq!(import(&d, &[(0, ogg)]).unwrap(), d);
        let other = Stream { hash: 0x1234, packets: vec![vec![0xF8, 1, 2, 3, 4]; 200], samples: Some(200 * 960 - 312), src: None, music: None };
        let e = import(&d, &[(0, ogg_opus(&other).unwrap())]).unwrap();
        let s = streams(&e).unwrap();
        assert_eq!((s[0].packets.len(), s[0].samples), (200, Some(200 * 960 - 312)));
        assert!(s[0].packets.iter().all(|p| p == &other.packets[0]));
    }

    /// A two-sound AWC with flags 0x400000, 0x10000 and 0x200000: the streams' hashes are their ids
    /// from the stream words, not the u32s of the 0x200000 block, and a stream file of a mod folder
    /// named with the hash vicerpf gave before (that block's u32) still replaces its stream.
    #[test]
    fn a_header_with_every_flag_reads_as_the_games_reader_walks_it() {
        let mut d = b"ADAT".to_vec();
        for v in [0xFF61_0001u32, 2, 0x3C, 0, 0x1_0000, 0xAAAA_0001, 0xBBBB_0002, 0xCCCC_0003, 0x1111 | 1 << 29, 0x2222 | 1 << 29] {
            d.extend_from_slice(&v.to_le_bytes()); // flags, n, end; 0x400000; u16 starts 0 and 1; 0x200000; stream words
        }
        for at in [0x800u64, 0x1000] {
            d.extend_from_slice(&(0x55u64 << 56 | 0x800 << 28 | at).to_le_bytes());
        }
        for k in 0..2u8 {
            d.resize(0x800 * (k as usize + 1), 0);
            d.extend_from_slice(&3u16.to_le_bytes());
            d.extend_from_slice(&[0xF8, k, k]);
        }
        d.resize(0x1800, 0);
        let s = streams(&d).unwrap();
        assert_eq!(s.iter().map(|s| (s.hash, s.packets.clone())).collect::<Vec<_>>(), [(0x1111, vec![vec![0xF8, 0, 0]]), (0x2222, vec![vec![0xF8, 1, 1]])]);

        let other = Stream { hash: 0, packets: vec![vec![0xF8, 7, 7]; 3], samples: None, src: None, music: None };
        let file = std::env::temp_dir().join(format!("vicerpf-awc-{}.opus", std::process::id()));
        std::fs::write(&file, ogg_opus(&other).unwrap()).unwrap();
        let e = crate::unconvert::entry(&[], &vicerpf_core::platform::XBOX_SERIES, &d, "s.awc", 0, &[("001_bbbb0002.opus".into(), file.clone())]);
        let _ = std::fs::remove_file(file);
        let s = streams(&e.unwrap()).unwrap();
        assert_eq!((s[0].packets.len(), s[1].packets.clone()), (1, other.packets));
    }
}
