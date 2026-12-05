//! Little-endian DEX readers, ULEB128 and the header checksum refresh.

use sha1::{Digest, Sha1};

pub(super) fn u16_at(b: &[u8], off: usize) -> Result<u16, String> {
    let s = b
        .get(off..off + 2)
        .ok_or_else(|| format!("dex: u16 out of bounds at {off}"))?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

pub(super) fn u32_at(b: &[u8], off: usize) -> Result<u32, String> {
    let s = b
        .get(off..off + 4)
        .ok_or_else(|| format!("dex: u32 out of bounds at {off}"))?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub(super) fn uleb(b: &[u8], off: usize) -> Result<(u32, usize), String> {
    let mut value = 0u32;
    let mut shift = 0u32;
    let mut pos = off;
    loop {
        let byte = *b
            .get(pos)
            .ok_or_else(|| format!("dex: uleb out of bounds at {off}"))?;
        pos += 1;
        value |= ((byte & 0x7f) as u32) << shift;
        if byte & 0x80 == 0 {
            return Ok((value, pos));
        }
        shift += 7;
        if shift > 28 {
            return Err("dex: uleb too long".into());
        }
    }
}

pub(super) fn skip_uleb(b: &[u8], pos: usize) -> Result<usize, String> {
    Ok(uleb(b, pos)?.1)
}

/// signature = SHA-1(file[32..]); checksum = Adler-32(file[12..]).
pub(super) fn refresh_header(dex: &mut [u8]) {
    let digest = Sha1::digest(&dex[32..]);
    dex[12..32].copy_from_slice(&digest);
    let sum = adler32(&dex[12..]);
    dex[8..12].copy_from_slice(&sum.to_le_bytes());
}

fn adler32(data: &[u8]) -> u32 {
    const MOD: u64 = 65521;
    let mut a = 1u64;
    let mut b = 0u64;
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += x as u64;
            b += a;
        }
        a %= MOD;
        b %= MOD;
    }
    ((b as u32) << 16) | a as u32
}
