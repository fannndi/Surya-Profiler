//! In-place DEX patcher for boolean methods.
//!
//! The patched method keeps its original `insns_size`; the two-instruction
//! body is followed by `nop` padding. No offset in the DEX moves, so the
//! `map_list`, class_data and every other code_item stay valid. Only the
//! header signature (SHA-1) and checksum (Adler-32) are refreshed.
//!
//! This is deliberately narrow: one method body, boolean return, no
//! try/catch items. The privacy targets (`WindowState.isSecureLocked` and
//! MIUI's `WindowStateAnimatorImpl.isAllowedDisableScreenshot`) match.

mod bytes;

use bytes::{refresh_header, skip_uleb, u16_at, u32_at, uleb};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DexPatch {
    pub method: String,
    pub code_off: u32,
    pub insns_size: u32,
}

fn string(b: &[u8], off: usize) -> Result<String, String> {
    // string_data_item: uleb128 utf16 length, then NUL-terminated MUTF-8.
    let (_, mut pos) = uleb(b, off)?;
    let start = pos;
    while *b
        .get(pos)
        .ok_or_else(|| format!("dex: unterminated string at {off}"))?
        != 0
    {
        pos += 1;
    }
    Ok(String::from_utf8_lossy(&b[start..pos]).into_owned())
}

struct Tables {
    strings: Vec<u32>,
    types: Vec<u32>,
    protos: Vec<(u32, u32, u32)>,  // return type, parameters_off, shorty
    methods: Vec<(u16, u16, u32)>, // class, proto, name
    class_defs: Vec<(u32, u32)>,   // class_idx, class_data_off
}

fn tables(b: &[u8]) -> Result<Tables, String> {
    let cap = |n: u32, item: usize, what: &str| -> Result<usize, String> {
        let n = n as usize;
        if n > b.len() / item.max(1) {
            return Err(format!("dex: implausible {what} count {n}"));
        }
        Ok(n)
    };
    let n = cap(u32_at(b, 56)?, 4, "string")?;
    let off = u32_at(b, 60)? as usize;
    let mut strings = Vec::with_capacity(n);
    for i in 0..n {
        strings.push(u32_at(b, off + i * 4)?);
    }

    let n = cap(u32_at(b, 64)?, 4, "type")?;
    let off = u32_at(b, 68)? as usize;
    let mut types = Vec::with_capacity(n);
    for i in 0..n {
        types.push(u32_at(b, off + i * 4)?);
    }

    let n = cap(u32_at(b, 72)?, 12, "proto")?;
    let off = u32_at(b, 76)? as usize;
    let mut protos = Vec::with_capacity(n);
    for i in 0..n {
        let p = off + i * 12;
        protos.push((u32_at(b, p + 4)?, u32_at(b, p + 8)?, u32_at(b, p)?));
    }

    let n = cap(u32_at(b, 88)?, 8, "method")?;
    let off = u32_at(b, 92)? as usize;
    let mut methods = Vec::with_capacity(n);
    for i in 0..n {
        let p = off + i * 8;
        methods.push((u16_at(b, p)?, u16_at(b, p + 2)?, u32_at(b, p + 4)?));
    }

    let n = cap(u32_at(b, 96)?, 32, "class")?;
    let off = u32_at(b, 100)? as usize;
    let mut class_defs = Vec::with_capacity(n);
    for i in 0..n {
        let p = off + i * 32;
        class_defs.push((u32_at(b, p)?, u32_at(b, p + 24)?));
    }

    Ok(Tables {
        strings,
        types,
        protos,
        methods,
        class_defs,
    })
}

fn type_desc(b: &[u8], t: &Tables, idx: u32) -> Result<String, String> {
    let s = *t
        .types
        .get(idx as usize)
        .ok_or_else(|| format!("dex: bad type index {idx}"))?;
    string_at(b, t, s)
}

fn string_at(b: &[u8], t: &Tables, idx: u32) -> Result<String, String> {
    let off = *t
        .strings
        .get(idx as usize)
        .ok_or_else(|| format!("dex: bad string index {idx}"))?;
    string(b, off as usize)
}

fn proto_desc(b: &[u8], t: &Tables, idx: u32) -> Result<String, String> {
    let (ret, params_off, _) = *t
        .protos
        .get(idx as usize)
        .ok_or_else(|| format!("dex: bad proto index {idx}"))?;
    let mut out = String::from("(");
    if params_off != 0 {
        let n = u32_at(b, params_off as usize)? as usize;
        for i in 0..n {
            let ty = u16_at(b, params_off as usize + 4 + i * 2)? as u32;
            out.push_str(&type_desc(b, t, ty)?);
        }
    }
    out.push(')');
    out.push_str(&type_desc(b, t, ret)?);
    Ok(out)
}

fn method_name(b: &[u8], t: &Tables, idx: u32) -> Result<(String, String), String> {
    let (_class_idx, proto_idx, name_idx) = *t
        .methods
        .get(idx as usize)
        .ok_or_else(|| format!("dex: bad method index {idx}"))?;
    Ok((
        string_at(b, t, name_idx)?,
        proto_desc(b, t, proto_idx as u32)?,
    ))
}

fn class_data(b: &[u8], off: u32) -> Result<Vec<(u32, u32)>, String> {
    let mut pos = off as usize;
    let static_fields = uleb(b, pos)?.0;
    pos = uleb(b, pos)?.1;
    let instance_fields = uleb(b, pos)?.0;
    pos = uleb(b, pos)?.1;
    let direct = uleb(b, pos)?.0;
    pos = uleb(b, pos)?.1;
    let virtual_count = uleb(b, pos)?.0;
    pos = uleb(b, pos)?.1;
    for _ in 0..static_fields + instance_fields {
        pos = skip_uleb(b, pos)?;
        pos = skip_uleb(b, pos)?;
    }
    let mut out = Vec::new();
    for count in [direct, virtual_count] {
        let mut idx = 0u32;
        for _ in 0..count {
            let (diff, p) = uleb(b, pos)?;
            pos = p;
            idx = idx
                .checked_add(diff)
                .ok_or_else(|| "dex: method index overflow".to_string())?;
            let (_, p) = uleb(b, pos)?;
            pos = p;
            let (code_off, p) = uleb(b, pos)?;
            pos = p;
            if code_off != 0 {
                out.push((idx, code_off));
            }
        }
    }
    Ok(out)
}

fn find_method(
    dex: &[u8],
    class_name: &str,
    method: &str,
    proto: &str,
) -> Result<(u32, u32), String> {
    let t = tables(dex)?;
    let data_off = t
        .class_defs
        .iter()
        .find(|(idx, _)| type_desc(dex, &t, *idx).is_ok_and(|s| s == class_name))
        .map(|(_, off)| *off)
        .ok_or_else(|| format!("class {class_name} not found"))?;
    if data_off == 0 {
        return Err(format!("class_data missing for {class_name}"));
    }
    for (idx, code_off) in class_data(dex, data_off)? {
        let (name, desc) = method_name(dex, &t, idx)?;
        if name == method && desc == proto {
            return Ok((idx, code_off));
        }
    }
    Err(format!("method {class_name}.{method}{proto} not found"))
}

/// True when the exact class/method/proto is present in this dex.
pub fn has_method(dex: &[u8], class_name: &str, method: &str, proto: &str) -> bool {
    find_method(dex, class_name, method, proto).is_ok()
}

/// Patches the method body to `const/4 v0, 0; return v0`.
pub fn patch_boolean_false(
    dex: &mut [u8],
    class_name: &str,
    method: &str,
    proto: &str,
) -> Result<DexPatch, String> {
    if dex.len() < 112 || &dex[..4] != b"dex\n" {
        return Err("dex: bad magic (compact dex is not supported)".into());
    }
    if u32_at(dex, 32)? as usize != dex.len() {
        return Err("dex: file_size mismatch".into());
    }
    if !proto.starts_with('(') || !proto.ends_with('Z') {
        return Err(format!(
            "{class_name}.{method}{proto} is not a boolean method"
        ));
    }
    let (_, code_off) = find_method(dex, class_name, method, proto)?;
    let regs = u16_at(dex, code_off as usize)?;
    let tries = u16_at(dex, code_off as usize + 6)?;
    let insns_size = u32_at(dex, code_off as usize + 12)?;
    if regs == 0 {
        return Err("dex: method has no registers".into());
    }
    if tries != 0 {
        return Err("dex: try/catch method is not supported".into());
    }
    if insns_size < 2 {
        return Err("dex: method body too small".into());
    }
    let insn_off = code_off as usize + 16;
    dex.get(insn_off..insn_off + (insns_size as usize) * 2)
        .ok_or_else(|| "dex: insns out of bounds".to_string())?;
    // const/4 v0, #0 ; return v0 ; nop * (insns_size - 2)
    dex[insn_off..insn_off + 2].copy_from_slice(&0x0012u16.to_le_bytes());
    dex[insn_off + 2..insn_off + 4].copy_from_slice(&0x000fu16.to_le_bytes());
    for i in 2..insns_size as usize {
        dex[insn_off + i * 2..insn_off + i * 2 + 2].copy_from_slice(&0u16.to_le_bytes());
    }
    // Debug positions refer to the old code; drop them.
    dex[code_off as usize + 8..code_off as usize + 12].copy_from_slice(&0u32.to_le_bytes());
    refresh_header(dex);
    Ok(DexPatch {
        method: method.to_string(),
        code_off,
        insns_size,
    })
}

/// Re-reads the patched method and checks the exact two-instruction body.
pub fn verify_false(dex: &[u8], class_name: &str, method: &str, proto: &str) -> Result<(), String> {
    let (_, code_off) = find_method(dex, class_name, method, proto)?;
    let at = code_off as usize;
    if u32_at(dex, at + 8)? != 0 {
        return Err("dex: debug_info_off was not cleared".into());
    }
    if u32_at(dex, at + 12)? < 2 {
        return Err("dex: insns_size is too small".into());
    }
    if u16_at(dex, at + 18)? != 0x000f {
        return Err("dex: return v0 missing".into());
    }
    if u16_at(dex, at + 16)? != 0x0012 {
        return Err("dex: const/4 v0 missing".into());
    }
    Ok(())
}
