use crate::dxcontainer::{
    DxShaderStage, ParsedDxShader, build_compute_pso_record, build_graphics_pso_record,
    extract_dxbc_containers_from_blob, parse_dxbc_container,
};
use crate::game_cache::{GameShaderProfile, PrecacheKind};
use crate::pso_store::read_pso_records;
use crate::worker::{WorkerFaultInjection, WorkerPsoJob};
use flate2::read::{GzDecoder, ZlibDecoder};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const UE_PAK_MAGIC: u32 = 0x5A6F_12E1;
const UE_UTOC_MAGIC: &[u8; 16] = b"-==--==--==--==-";
const UE_PIPELINE_CACHE_MAGIC: u64 = 0x5049_5045_4341_4348;
const UE_PIPELINE_CACHE_EOF: u64 = 0x454F_462D_4D41_524B;
const EXO_UE_PAIR_MAGIC: &[u8; 8] = b"EXOPAIR1";
const MAX_INDEX_BYTES: usize = 128 * 1024 * 1024;
const MAX_ENTRY_BYTES: usize = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 250_000;
const MAX_STRING_BYTES: usize = 4096;
const MAX_SHADER_EXTRACTION_JOBS: usize = 20_000;
const MAX_LOOSE_SHADER_FILE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UePakHeader {
    pub version: u32,
    pub index_offset: u64,
    pub index_size: u64,
    pub encrypted_index: bool,
    pub file_bytes: u64,
    #[serde(default)]
    pub compression_methods: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UeUtocHeader {
    pub version: u32,
    pub header_size: u32,
    pub entry_count: u32,
    pub compressed_block_count: u32,
    pub compressed_block_entry_size: u32,
    pub compression_method_name_count: u32,
    pub compression_method_name_len: u32,
    pub compression_block_size: u32,
    pub directory_index_size: u32,
    pub container_flags: u8,
    pub file_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UeCompression {
    None,
    Zlib,
    Gzip,
    Zstd,
    Lz4,
    Oodle,
    Unknown,
}

impl UeCompression {
    pub fn from_name(name: &str) -> Self {
        let lower = name.trim().to_ascii_lowercase();
        if lower.is_empty() || lower == "none" {
            Self::None
        } else if lower.contains("zlib") {
            Self::Zlib
        } else if lower.contains("gzip") {
            Self::Gzip
        } else if lower.contains("zstd") {
            Self::Zstd
        } else if lower.contains("lz4") {
            Self::Lz4
        } else if lower.contains("oodle") {
            Self::Oodle
        } else {
            Self::Unknown
        }
    }
}

#[derive(Debug, Clone)]
pub struct ArchiveEntryPayload {
    pub virtual_path: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct ArchiveScanResult {
    pub entries: Vec<ArchiveEntryPayload>,
    pub encrypted: bool,
    pub oodle_skipped: usize,
    pub bytes_read: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UePipelineCacheInfo {
    pub version: u32,
    pub game_version: u32,
    pub platform: u32,
    pub valid_eof: bool,
    pub pairings: Vec<UePipelinePairing>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UePipelinePairing {
    pub vs_hash: Option<String>,
    pub ps_hash: Option<String>,
    pub cs_hash: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ExtractedGamePipelines {
    pub jobs: Vec<WorkerPsoJob>,
    pub archives_scanned: usize,
    pub encrypted_archives: usize,
    pub oodle_skipped: usize,
    pub shaders_found: usize,
    pub bytes_scanned: u64,
    pub notes: Vec<String>,
}

struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.buf.len().saturating_sub(self.pos)
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        if end > self.buf.len() {
            return None;
        }
        let s = &self.buf[self.pos..end];
        self.pos = end;
        Some(s)
    }

    fn read_u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn read_u32(&mut self) -> Option<u32> {
        let s = self.take(4)?;
        Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn read_i32(&mut self) -> Option<i32> {
        let s = self.take(4)?;
        Some(i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn read_u64(&mut self) -> Option<u64> {
        let s = self.take(8)?;
        Some(u64::from_le_bytes([
            s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
        ]))
    }

    fn read_fstring(&mut self) -> Option<String> {
        let len = self.read_i32()?;
        if len == 0 {
            return Some(String::new());
        }
        if len > 0 {
            let n = len as usize;
            if n > MAX_STRING_BYTES {
                return None;
            }
            let raw = self.take(n)?;
            let trimmed = raw.strip_suffix(&[0]).unwrap_or(raw);
            Some(String::from_utf8_lossy(trimmed).into_owned())
        } else {
            let units = len.checked_neg()? as usize;
            if units > MAX_STRING_BYTES {
                return None;
            }
            let raw = self.take(units.checked_mul(2)?)?;
            let mut u16s = Vec::with_capacity(units);
            for &[lo, hi] in raw.as_chunks::<2>().0 {
                u16s.push(u16::from_le_bytes([lo, hi]));
            }
            if u16s.last() == Some(&0) {
                u16s.pop();
            }
            Some(String::from_utf16_lossy(&u16s))
        }
    }
}

fn strip_ue_mount_prefix(mount: &str) -> String {
    let mut s = mount.replace('\\', "/");
    while let Some(rest) = s
        .strip_prefix("../")
        .or_else(|| s.strip_prefix("./"))
        .or_else(|| s.strip_prefix('/'))
    {
        s = rest.to_string();
    }
    if s == ".." || s == "." {
        String::new()
    } else {
        s
    }
}

pub fn sanitize_virtual_path(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.len() > MAX_STRING_BYTES || raw.contains('\0') {
        return None;
    }
    let normalized = raw.replace('\\', "/");
    if normalized.contains(':') {
        return None;
    }
    let mut parts = Vec::new();
    for seg in normalized.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            return None;
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

fn is_shader_relevant_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".ushaderbytecode")
        || lower.ends_with(".upipelinecache")
        || lower.ends_with(".ushaderprecache")
        || lower.ends_with(".cso")
        || lower.ends_with(".dxil")
        || lower.ends_with(".dxbc")
}

pub fn decompress_lz4_block(src: &[u8], expected_len: usize, max_len: usize) -> Option<Vec<u8>> {
    let cap = expected_len.min(max_len);
    if expected_len > max_len {
        return None;
    }
    let mut out = Vec::with_capacity(cap.min(1024 * 1024));
    let mut ip = 0usize;
    while ip < src.len() {
        let token = src[ip];
        ip += 1;
        let mut lit_len = (token >> 4) as usize;
        if lit_len == 15 {
            loop {
                let extra = *src.get(ip)? as usize;
                ip += 1;
                lit_len = lit_len.checked_add(extra)?;
                if lit_len > max_len {
                    return None;
                }
                if extra != 255 {
                    break;
                }
            }
        }
        let lit_end = ip.checked_add(lit_len)?;
        if lit_end > src.len() || out.len().checked_add(lit_len)? > max_len {
            return None;
        }
        out.extend_from_slice(&src[ip..lit_end]);
        ip = lit_end;
        if ip >= src.len() {
            break;
        }
        let off_lo = *src.get(ip)? as usize;
        let off_hi = *src.get(ip + 1)? as usize;
        ip += 2;
        let offset = off_lo | (off_hi << 8);
        if offset == 0 || offset > out.len() {
            return None;
        }
        let mut match_len = ((token & 0x0F) as usize).checked_add(4)?;
        if (token & 0x0F) == 15 {
            loop {
                let extra = *src.get(ip)? as usize;
                ip += 1;
                match_len = match_len.checked_add(extra)?;
                if match_len > max_len {
                    return None;
                }
                if extra != 255 {
                    break;
                }
            }
        }
        if out.len().checked_add(match_len)? > max_len {
            return None;
        }
        for _ in 0..match_len {
            let b = out[out.len() - offset];
            out.push(b);
        }
    }
    Some(out)
}

pub fn decompress_ue_payload(
    raw: &[u8],
    method: UeCompression,
    expected_uncompressed: usize,
) -> Option<Vec<u8>> {
    if expected_uncompressed > MAX_ENTRY_BYTES {
        return None;
    }
    match method {
        UeCompression::None => {
            if raw.len() > MAX_ENTRY_BYTES {
                return None;
            }
            Some(raw.to_vec())
        }
        UeCompression::Zlib => {
            let dec = ZlibDecoder::new(raw);
            let mut limited = dec.take((MAX_ENTRY_BYTES as u64) + 1);
            let mut out = Vec::new();
            limited.read_to_end(&mut out).ok()?;
            if out.len() > MAX_ENTRY_BYTES {
                return None;
            }
            Some(out)
        }
        UeCompression::Gzip => {
            let dec = GzDecoder::new(raw);
            let mut limited = dec.take((MAX_ENTRY_BYTES as u64) + 1);
            let mut out = Vec::new();
            limited.read_to_end(&mut out).ok()?;
            if out.len() > MAX_ENTRY_BYTES {
                return None;
            }
            Some(out)
        }
        UeCompression::Zstd => {
            let dec = zstd::stream::read::Decoder::new(raw).ok()?;
            let mut limited = dec.take((MAX_ENTRY_BYTES as u64) + 1);
            let mut out = Vec::new();
            limited.read_to_end(&mut out).ok()?;
            if out.len() > MAX_ENTRY_BYTES {
                return None;
            }
            Some(out)
        }
        UeCompression::Lz4 => decompress_lz4_block(raw, expected_uncompressed, MAX_ENTRY_BYTES),
        UeCompression::Oodle | UeCompression::Unknown => None,
    }
}

pub fn inspect_pak_header(path: &Path) -> Option<UePakHeader> {
    let mut file = File::open(path).ok()?;
    let file_bytes = file.metadata().ok()?.len();
    for footer_size in [221u64, 204, 172, 168, 45, 44] {
        if file_bytes < footer_size {
            continue;
        }
        if file.seek(SeekFrom::End(-(footer_size as i64))).is_err() {
            continue;
        }
        let mut buf = vec![0u8; footer_size as usize];
        if file.read_exact(&mut buf).is_err() {
            continue;
        }
        for offset in [0usize, 16, 17] {
            if offset + 24 > buf.len() {
                continue;
            }
            let magic = u32::from_le_bytes(buf[offset..offset + 4].try_into().ok()?);
            if magic == UE_PAK_MAGIC {
                let version = u32::from_le_bytes(buf[offset + 4..offset + 8].try_into().ok()?);
                let index_offset =
                    u64::from_le_bytes(buf[offset + 8..offset + 16].try_into().ok()?);
                let index_size = u64::from_le_bytes(buf[offset + 16..offset + 24].try_into().ok()?);
                let encrypted_index = offset > 0 && buf[offset - 1] != 0;
                if version <= 12 && index_offset <= file_bytes {
                    let mut compression_methods = Vec::new();
                    let methods_start = offset + 44;
                    if version >= 8 && methods_start + 32 <= buf.len() {
                        let slots = ((buf.len() - methods_start) / 32).min(5);
                        for slot in 0..slots {
                            let base = methods_start + slot * 32;
                            let raw = &buf[base..base + 32];
                            let end = raw.iter().position(|&b| b == 0).unwrap_or(32);
                            let name = String::from_utf8_lossy(&raw[..end]).trim().to_string();
                            if !name.is_empty() {
                                compression_methods.push(name);
                            }
                        }
                    }
                    return Some(UePakHeader {
                        version,
                        index_offset,
                        index_size,
                        encrypted_index,
                        file_bytes,
                        compression_methods,
                    });
                }
            }
        }
    }
    None
}

pub fn inspect_utoc_header(path: &Path) -> Option<UeUtocHeader> {
    let mut file = File::open(path).ok()?;
    let file_bytes = file.metadata().ok()?.len();
    if file_bytes < 48 {
        return None;
    }
    let read_len = (file_bytes as usize).min(144);
    let mut buf = vec![0u8; read_len];
    file.read_exact(&mut buf).ok()?;
    if &buf[0..16] != UE_UTOC_MAGIC {
        return None;
    }
    let version = u32::from_le_bytes(buf[16..20].try_into().ok()?);
    let header_size = u32::from_le_bytes(buf[24..28].try_into().ok()?);
    let entry_count = u32::from_le_bytes(buf[28..32].try_into().ok()?);
    let compressed_block_count = u32::from_le_bytes(buf[32..36].try_into().ok()?);
    let compressed_block_entry_size = if buf.len() >= 40 {
        u32::from_le_bytes(buf[36..40].try_into().ok()?)
    } else {
        12
    };
    let compression_method_name_count = if buf.len() >= 44 {
        u32::from_le_bytes(buf[40..44].try_into().ok()?)
    } else {
        0
    };
    let compression_method_name_len = if buf.len() >= 48 {
        u32::from_le_bytes(buf[44..48].try_into().ok()?)
    } else {
        32
    };
    let compression_block_size = if buf.len() >= 52 {
        u32::from_le_bytes(buf[48..52].try_into().ok()?)
    } else {
        65536
    };
    let directory_index_size = if buf.len() >= 56 {
        u32::from_le_bytes(buf[52..56].try_into().ok()?)
    } else {
        0
    };
    let container_flags = if buf.len() >= 73 { buf[72] } else { 0 };
    Some(UeUtocHeader {
        version,
        header_size,
        entry_count,
        compressed_block_count,
        compressed_block_entry_size,
        compression_method_name_count,
        compression_method_name_len,
        compression_block_size,
        directory_index_size,
        container_flags,
        file_bytes,
    })
}

#[derive(Debug, Clone)]
struct PakEntryMeta {
    path: String,
    offset: u64,
    compressed_size: u64,
    uncompressed_size: u64,
    compression_method_idx: u32,
    encrypted: bool,
    blocks: Vec<(u64, u64)>,
}

fn pak_entry_header_size(version: u32, compression_idx: u32, block_count: usize) -> u64 {
    let mut sz = 8 + 8 + 8 + 4 + 20;
    if version >= 3 {
        if compression_idx != 0 {
            sz += 4 + (block_count as u64) * 16;
        }
        sz += 5;
    }
    sz
}

fn resolve_pak_compression(header: &UePakHeader, method_idx: u32) -> UeCompression {
    if method_idx == 0 {
        return UeCompression::None;
    }
    if header.version >= 8 {
        let idx = (method_idx - 1) as usize;
        if let Some(name) = header.compression_methods.get(idx) {
            return UeCompression::from_name(name);
        }
    }
    match method_idx {
        1 => UeCompression::Zlib,
        2 => UeCompression::Gzip,
        3 => UeCompression::Zstd,
        4 => UeCompression::Lz4,
        _ => UeCompression::Unknown,
    }
}

fn decode_encoded_pak_entry(
    encoded: &[u8],
    offset_in_blob: usize,
    path: String,
    version: u32,
) -> Option<PakEntryMeta> {
    let mut cur = Cursor::new(encoded.get(offset_in_blob..)?);
    let flags = cur.read_u32()?;
    let is_offset_32 = ((flags >> 31) & 1) != 0;
    let is_uncomp_32 = ((flags >> 30) & 1) != 0;
    let is_size_32 = ((flags >> 29) & 1) != 0;
    let compression_method_idx = (flags >> 23) & 0x3F;
    let encrypted = ((flags >> 22) & 1) != 0;
    let block_count = ((flags >> 6) & 0xFFFF) as usize;
    let block_size_shift = flags & 0x3F;

    let offset = if is_offset_32 {
        cur.read_u32()? as u64
    } else {
        cur.read_u64()?
    };
    let uncompressed_size = if is_uncomp_32 {
        cur.read_u32()? as u64
    } else {
        cur.read_u64()?
    };
    let compressed_size = if compression_method_idx != 0 {
        if is_size_32 {
            cur.read_u32()? as u64
        } else {
            cur.read_u64()?
        }
    } else {
        uncompressed_size
    };

    let mut blocks = Vec::new();
    let header_sz = pak_entry_header_size(version, compression_method_idx, block_count);
    if block_count > 0 && block_count <= 4096 {
        if block_count == 1 && !encrypted {
            blocks.push((header_sz, header_sz.saturating_add(compressed_size)));
        } else {
            let mut rel = header_sz;
            for _ in 0..block_count {
                let bsz = cur.read_u32()? as u64;
                let end = rel.saturating_add(bsz);
                blocks.push((rel, end));
                rel = if encrypted { (end + 15) & !15 } else { end };
            }
        }
    }
    let _ = block_size_shift;
    Some(PakEntryMeta {
        path,
        offset,
        compressed_size,
        uncompressed_size,
        compression_method_idx,
        encrypted,
        blocks,
    })
}

fn parse_legacy_pak_entry(
    cur: &mut Cursor<'_>,
    version: u32,
    path: String,
) -> Option<PakEntryMeta> {
    let offset = cur.read_u64()?;
    let compressed_size = cur.read_u64()?;
    let uncompressed_size = cur.read_u64()?;
    let compression_method_idx = cur.read_u32()?;
    cur.take(20)?;
    let mut blocks = Vec::new();
    if version >= 3 && compression_method_idx != 0 {
        let count = cur.read_u32()? as usize;
        if count > 4096 {
            return None;
        }
        for _ in 0..count {
            let s = cur.read_u64()?;
            let e = cur.read_u64()?;
            blocks.push((s, e));
        }
    }
    let encrypted = if version >= 3 {
        let flags = cur.read_u8()?;
        let _block_size = cur.read_u32()?;
        (flags & 1) != 0
    } else {
        false
    };
    Some(PakEntryMeta {
        path,
        offset,
        compressed_size,
        uncompressed_size,
        compression_method_idx,
        encrypted,
        blocks,
    })
}

fn extract_pak_entry_bytes(
    file: &mut File,
    header: &UePakHeader,
    entry: &PakEntryMeta,
    oodle_skipped: &mut usize,
) -> Option<Vec<u8>> {
    if entry.encrypted {
        return None;
    }
    if entry.uncompressed_size as usize > MAX_ENTRY_BYTES
        || entry.compressed_size as usize > MAX_ENTRY_BYTES
    {
        return None;
    }
    let method = resolve_pak_compression(header, entry.compression_method_idx);
    if method == UeCompression::Oodle {
        *oodle_skipped += 1;
        return None;
    }
    if method == UeCompression::Unknown {
        return None;
    }

    let hdr_sz = pak_entry_header_size(
        header.version,
        entry.compression_method_idx,
        entry.blocks.len(),
    );
    if method == UeCompression::None {
        let data_off = entry.offset.checked_add(hdr_sz)?;
        if data_off.checked_add(entry.uncompressed_size)? > header.file_bytes {
            return None;
        }
        file.seek(SeekFrom::Start(data_off)).ok()?;
        let mut buf = vec![0u8; entry.uncompressed_size as usize];
        file.read_exact(&mut buf).ok()?;
        return Some(buf);
    }

    if !entry.blocks.is_empty() {
        let mut out = Vec::with_capacity((entry.uncompressed_size as usize).min(4 * 1024 * 1024));
        for &(start, end) in &entry.blocks {
            if end < start {
                return None;
            }
            let abs_start = if header.version >= 5 {
                entry.offset.checked_add(start)?
            } else {
                start
            };
            let len = (end - start) as usize;
            if len > MAX_ENTRY_BYTES || abs_start.checked_add(len as u64)? > header.file_bytes {
                return None;
            }
            file.seek(SeekFrom::Start(abs_start)).ok()?;
            let mut raw = vec![0u8; len];
            file.read_exact(&mut raw).ok()?;
            let remaining = (entry.uncompressed_size as usize).saturating_sub(out.len());
            let decomp = decompress_ue_payload(&raw, method, remaining)?;
            if out.len().checked_add(decomp.len())? > MAX_ENTRY_BYTES {
                return None;
            }
            out.extend_from_slice(&decomp);
        }
        return Some(out);
    }

    let data_off = entry.offset.checked_add(hdr_sz)?;
    if data_off.checked_add(entry.compressed_size)? > header.file_bytes {
        return None;
    }
    file.seek(SeekFrom::Start(data_off)).ok()?;
    let mut raw = vec![0u8; entry.compressed_size as usize];
    file.read_exact(&mut raw).ok()?;
    decompress_ue_payload(&raw, method, entry.uncompressed_size as usize)
}

pub fn read_pak_shader_entries(path: &Path) -> ArchiveScanResult {
    let mut result = ArchiveScanResult::default();
    let Some(header) = inspect_pak_header(path) else {
        return result;
    };
    if header.encrypted_index {
        result.encrypted = true;
        return result;
    }
    let idx_size = header.index_size as usize;
    if idx_size == 0
        || idx_size > MAX_INDEX_BYTES
        || header
            .index_offset
            .checked_add(header.index_size)
            .is_none_or(|end| end > header.file_bytes)
    {
        return result;
    }
    let Ok(mut file) = File::open(path) else {
        return result;
    };
    if file.seek(SeekFrom::Start(header.index_offset)).is_err() {
        return result;
    }
    let mut idx_buf = vec![0u8; idx_size];
    if file.read_exact(&mut idx_buf).is_err() {
        return result;
    }
    result.bytes_read = result.bytes_read.saturating_add(idx_buf.len() as u64);

    let mut cur = Cursor::new(&idx_buf);
    let Some(raw_mount) = cur.read_fstring() else {
        return result;
    };
    let mount_point = strip_ue_mount_prefix(&raw_mount);
    let mut matched_entries: Vec<PakEntryMeta> = Vec::new();

    if header.version >= 10 {
        let Some(_path_hash_seed) = cur.read_u64() else {
            return result;
        };
        let Some(has_path_hash) = cur.read_u32() else {
            return result;
        };
        if has_path_hash != 0 && cur.take(8 + 8 + 20).is_none() {
            return result;
        }
        let Some(has_full_dir) = cur.read_u32() else {
            return result;
        };
        let mut full_dir_loc: Option<(u64, u64)> = None;
        if has_full_dir != 0 {
            let Some(off) = cur.read_u64() else {
                return result;
            };
            let Some(sz) = cur.read_u64() else {
                return result;
            };
            if cur.take(20).is_none() {
                return result;
            }
            full_dir_loc = Some((off, sz));
        }
        let Some(encoded_sz) = cur.read_u32() else {
            return result;
        };
        if encoded_sz as usize > MAX_INDEX_BYTES {
            return result;
        }
        let Some(encoded_blob) = cur.take(encoded_sz as usize) else {
            return result;
        };
        let encoded_owned = encoded_blob.to_vec();

        let legacy_files = cur.read_u32().unwrap_or(0).min(MAX_ENTRIES as u32);
        let mut legacy_entries = Vec::new();
        for _ in 0..legacy_files {
            if let Some(e) = parse_legacy_pak_entry(&mut cur, header.version, String::new()) {
                legacy_entries.push(e);
            } else {
                break;
            }
        }

        if let Some((dir_off, dir_sz)) = full_dir_loc
            && (dir_sz as usize) <= MAX_INDEX_BYTES
            && dir_off
                .checked_add(dir_sz)
                .is_some_and(|end| end <= header.file_bytes)
            && file.seek(SeekFrom::Start(dir_off)).is_ok()
        {
            let mut dir_buf = vec![0u8; dir_sz as usize];
            if file.read_exact(&mut dir_buf).is_ok() {
                result.bytes_read = result.bytes_read.saturating_add(dir_buf.len() as u64);
                let mut dcur = Cursor::new(&dir_buf);
                let dir_count = dcur.read_u32().unwrap_or(0).min(MAX_ENTRIES as u32);
                for _ in 0..dir_count {
                    let Some(dir_name) = dcur.read_fstring() else {
                        break;
                    };
                    let Some(file_count) = dcur.read_u32() else {
                        break;
                    };
                    for _ in 0..file_count.min(MAX_ENTRIES as u32) {
                        let Some(file_name) = dcur.read_fstring() else {
                            break;
                        };
                        let Some(enc_off) = dcur.read_i32() else {
                            break;
                        };
                        let joined = format!("{mount_point}/{dir_name}/{file_name}");
                        let Some(clean) = sanitize_virtual_path(&joined) else {
                            continue;
                        };
                        if !is_shader_relevant_path(&clean) {
                            continue;
                        }
                        if enc_off >= 0 {
                            if let Some(meta) = decode_encoded_pak_entry(
                                &encoded_owned,
                                enc_off as usize,
                                clean,
                                header.version,
                            ) {
                                matched_entries.push(meta);
                            }
                        } else {
                            let idx = (-enc_off - 1) as usize;
                            if let Some(mut meta) = legacy_entries.get(idx).cloned() {
                                meta.path = clean;
                                matched_entries.push(meta);
                            }
                        }
                    }
                }
            }
        }
    } else {
        let count = cur.read_u32().unwrap_or(0).min(MAX_ENTRIES as u32);
        for _ in 0..count {
            let Some(name) = cur.read_fstring() else {
                break;
            };
            let joined = format!("{mount_point}/{name}");
            let clean = sanitize_virtual_path(&joined).unwrap_or_default();
            let Some(meta) = parse_legacy_pak_entry(&mut cur, header.version, clean) else {
                break;
            };
            if !meta.path.is_empty() && is_shader_relevant_path(&meta.path) {
                matched_entries.push(meta);
            }
        }
    }

    for entry in matched_entries {
        if entry.encrypted {
            result.encrypted = true;
            continue;
        }
        if let Some(data) =
            extract_pak_entry_bytes(&mut file, &header, &entry, &mut result.oodle_skipped)
        {
            result.bytes_read = result.bytes_read.saturating_add(data.len() as u64);
            result.entries.push(ArchiveEntryPayload {
                virtual_path: entry.path,
                data,
            });
        }
    }
    result
}

fn read_be_u40(buf: &[u8]) -> u64 {
    ((buf[0] as u64) << 32)
        | ((buf[1] as u64) << 24)
        | ((buf[2] as u64) << 16)
        | ((buf[3] as u64) << 8)
        | (buf[4] as u64)
}

fn read_le_u40(buf: &[u8]) -> u64 {
    (buf[0] as u64)
        | ((buf[1] as u64) << 8)
        | ((buf[2] as u64) << 16)
        | ((buf[3] as u64) << 24)
        | ((buf[4] as u64) << 32)
}

fn read_le_u24(buf: &[u8]) -> u32 {
    (buf[0] as u32) | ((buf[1] as u32) << 8) | ((buf[2] as u32) << 16)
}

#[derive(Debug, Clone)]
struct IoDirEntry {
    name: u32,
    first_child: u32,
    next_sibling: u32,
    first_file: u32,
}

#[derive(Debug, Clone)]
struct IoFileEntry {
    name: u32,
    next_file: u32,
    user_data: u32,
}

fn collect_utoc_dir_paths(
    dirs: &[IoDirEntry],
    files: &[IoFileEntry],
    strings: &[String],
    dir_idx: usize,
    prefix: &str,
    depth: usize,
    out: &mut Vec<(String, u32)>,
) {
    if depth > 64 || dir_idx >= dirs.len() || out.len() >= MAX_ENTRIES {
        return;
    }
    let d = &dirs[dir_idx];
    let dir_part = strings
        .get(d.name as usize)
        .map(String::as_str)
        .unwrap_or("");
    let next_prefix = if prefix.is_empty() {
        dir_part.to_string()
    } else if dir_part.is_empty() {
        prefix.to_string()
    } else {
        format!("{prefix}/{dir_part}")
    };

    let mut f_idx = d.first_file;
    let mut guard = 0usize;
    while f_idx != u32::MAX && guard < MAX_ENTRIES {
        guard += 1;
        let Some(fe) = files.get(f_idx as usize) else {
            break;
        };
        if let Some(fname) = strings.get(fe.name as usize) {
            let full = if next_prefix.is_empty() {
                fname.clone()
            } else {
                format!("{next_prefix}/{fname}")
            };
            if let Some(clean) = sanitize_virtual_path(&full)
                && is_shader_relevant_path(&clean)
            {
                out.push((clean, fe.user_data));
            }
        }
        f_idx = fe.next_file;
    }

    let mut child = d.first_child;
    let mut cguard = 0usize;
    while child != u32::MAX && cguard < MAX_ENTRIES {
        cguard += 1;
        collect_utoc_dir_paths(
            dirs,
            files,
            strings,
            child as usize,
            &next_prefix,
            depth + 1,
            out,
        );
        child = dirs
            .get(child as usize)
            .map(|c| c.next_sibling)
            .unwrap_or(u32::MAX);
    }
}

pub fn read_utoc_shader_entries(utoc_path: &Path) -> ArchiveScanResult {
    let mut result = ArchiveScanResult::default();
    let Some(header) = inspect_utoc_header(utoc_path) else {
        return result;
    };
    if (header.container_flags & 0x02) != 0 {
        result.encrypted = true;
        return result;
    }
    if header.file_bytes as usize > MAX_INDEX_BYTES
        || header.entry_count as usize > MAX_ENTRIES
        || header.compressed_block_count as usize > MAX_ENTRIES * 4
    {
        return result;
    }
    let ucas_path = utoc_path.with_extension("ucas");
    if !ucas_path.is_file() {
        return result;
    }
    let Ok(toc_bytes) = fs::read(utoc_path) else {
        return result;
    };
    result.bytes_read = result.bytes_read.saturating_add(toc_bytes.len() as u64);

    let hdr_size = (header.header_size as usize).max(144);
    if hdr_size > toc_bytes.len() {
        return result;
    }
    let mut cur = Cursor::new(&toc_bytes[hdr_size..]);
    let entry_count = header.entry_count as usize;
    if cur.take(entry_count.saturating_mul(12)).is_none() {
        return result;
    }

    let mut offsets_lengths: Vec<(u64, u64)> = Vec::with_capacity(entry_count.min(4096));
    for _ in 0..entry_count {
        let Some(raw) = cur.take(10) else {
            return result;
        };
        let off = read_be_u40(&raw[0..5]);
        let len = read_be_u40(&raw[5..10]);
        offsets_lengths.push((off, len));
    }

    let block_entry_sz = (header.compressed_block_entry_size as usize).max(12);
    let block_count = header.compressed_block_count as usize;
    let mut comp_blocks: Vec<(u64, u32, u32, u8)> = Vec::with_capacity(block_count.min(4096));
    for _ in 0..block_count {
        let Some(raw) = cur.take(block_entry_sz) else {
            return result;
        };
        if raw.len() < 12 {
            return result;
        }
        let off = read_le_u40(&raw[0..5]);
        let comp_sz = read_le_u24(&raw[5..8]);
        let uncomp_sz = read_le_u24(&raw[8..11]);
        let method_idx = raw[11];
        comp_blocks.push((off, comp_sz, uncomp_sz, method_idx));
    }

    let method_count = (header.compression_method_name_count as usize).min(16);
    let method_len = (header.compression_method_name_len as usize).clamp(1, 128);
    let mut methods = vec![UeCompression::None];
    for _ in 0..method_count {
        let Some(raw) = cur.take(method_len) else {
            return result;
        };
        let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
        let name = String::from_utf8_lossy(&raw[..end]);
        methods.push(UeCompression::from_name(&name));
    }

    if (header.container_flags & 0x04) != 0 {
        let Some(hash_sz) = cur.read_u32() else {
            return result;
        };
        if cur.take(hash_sz as usize).is_none()
            || cur.take(hash_sz as usize).is_none()
            || cur.take(block_count.saturating_mul(20)).is_none()
        {
            return result;
        }
    }

    let dir_idx_sz = header.directory_index_size as usize;
    if dir_idx_sz == 0 || dir_idx_sz > cur.remaining() || dir_idx_sz > MAX_INDEX_BYTES {
        return result;
    }
    let Some(dir_slice) = cur.take(dir_idx_sz) else {
        return result;
    };
    let mut dcur = Cursor::new(dir_slice);
    let Some(raw_mount) = dcur.read_fstring() else {
        return result;
    };
    let mount_point = strip_ue_mount_prefix(&raw_mount);
    let dir_count = dcur.read_u32().unwrap_or(0).min(MAX_ENTRIES as u32) as usize;
    let mut dirs = Vec::with_capacity(dir_count.min(4096));
    for _ in 0..dir_count {
        let (Some(name), Some(first_child), Some(next_sibling), Some(first_file)) = (
            dcur.read_u32(),
            dcur.read_u32(),
            dcur.read_u32(),
            dcur.read_u32(),
        ) else {
            return result;
        };
        dirs.push(IoDirEntry {
            name,
            first_child,
            next_sibling,
            first_file,
        });
    }
    let file_count = dcur.read_u32().unwrap_or(0).min(MAX_ENTRIES as u32) as usize;
    let mut files = Vec::with_capacity(file_count.min(4096));
    for _ in 0..file_count {
        let (Some(name), Some(next_file), Some(user_data)) =
            (dcur.read_u32(), dcur.read_u32(), dcur.read_u32())
        else {
            return result;
        };
        files.push(IoFileEntry {
            name,
            next_file,
            user_data,
        });
    }
    let str_count = dcur.read_u32().unwrap_or(0).min(MAX_ENTRIES as u32) as usize;
    let mut strings = Vec::with_capacity(str_count.min(4096));
    for _ in 0..str_count {
        let Some(s) = dcur.read_fstring() else {
            return result;
        };
        strings.push(s);
    }

    let mut matched = Vec::new();
    if !dirs.is_empty() {
        collect_utoc_dir_paths(&dirs, &files, &strings, 0, &mount_point, 0, &mut matched);
    }
    if matched.is_empty() {
        return result;
    }

    let Ok(mut ucas) = File::open(&ucas_path) else {
        return result;
    };
    let ucas_len = ucas.metadata().map(|m| m.len()).unwrap_or(0);
    let block_size = (header.compression_block_size as u64).max(1);

    for (vpath, chunk_idx) in matched {
        let Some(&(chunk_off, chunk_len)) = offsets_lengths.get(chunk_idx as usize) else {
            continue;
        };
        if chunk_len == 0 || chunk_len as usize > MAX_ENTRY_BYTES {
            continue;
        }
        let first_block = (chunk_off / block_size) as usize;
        let last_block = ((chunk_off + chunk_len - 1) / block_size) as usize;
        if last_block >= comp_blocks.len() {
            continue;
        }
        let mut combined = Vec::with_capacity((chunk_len as usize).min(4 * 1024 * 1024));
        let mut ok = true;
        for &(blk_off, comp_sz, uncomp_sz, method_idx) in &comp_blocks[first_block..=last_block] {
            let method = methods
                .get(method_idx as usize)
                .copied()
                .unwrap_or(UeCompression::Unknown);
            if method == UeCompression::Oodle {
                result.oodle_skipped += 1;
                ok = false;
                break;
            }
            if blk_off
                .checked_add(comp_sz as u64)
                .is_none_or(|e| e > ucas_len)
                || comp_sz as usize > MAX_ENTRY_BYTES
            {
                ok = false;
                break;
            }
            if ucas.seek(SeekFrom::Start(blk_off)).is_err() {
                ok = false;
                break;
            }
            let mut raw = vec![0u8; comp_sz as usize];
            if ucas.read_exact(&mut raw).is_err() {
                ok = false;
                break;
            }
            let Some(dec) = decompress_ue_payload(&raw, method, uncomp_sz as usize) else {
                ok = false;
                break;
            };
            if combined
                .len()
                .checked_add(dec.len())
                .is_none_or(|n| n > MAX_ENTRY_BYTES)
            {
                ok = false;
                break;
            }
            combined.extend_from_slice(&dec);
        }
        if !ok {
            continue;
        }
        let start_in_first = (chunk_off % block_size) as usize;
        let end_in_buf = start_in_first.saturating_add(chunk_len as usize);
        if end_in_buf <= combined.len() {
            let slice = combined[start_in_first..end_in_buf].to_vec();
            result.bytes_read = result.bytes_read.saturating_add(slice.len() as u64);
            result.entries.push(ArchiveEntryPayload {
                virtual_path: vpath,
                data: slice,
            });
        }
    }
    result
}

pub fn parse_ushaderbytecode(data: &[u8], max_shaders: usize) -> Vec<ParsedDxShader> {
    if data.len() < 32 || data.len() > MAX_ENTRY_BYTES {
        return Vec::new();
    }
    let mut shaders = extract_dxbc_containers_from_blob(data, max_shaders);
    if !shaders.is_empty() {
        return shaders;
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut pos = 0usize;
    while pos + 8 <= data.len() && shaders.len() < max_shaders {
        let b0 = data[pos];
        let b1 = data[pos + 1];
        let is_zlib = b0 == 0x78 && matches!(b1, 0x01 | 0x5E | 0x9C | 0xDA);
        let is_zstd = data.get(pos..pos + 4) == Some(&[0x28, 0xB5, 0x2F, 0xFD]);
        if is_zlib || is_zstd {
            let method = if is_zstd {
                UeCompression::Zstd
            } else {
                UeCompression::Zlib
            };
            let window = &data[pos..data.len().min(pos + 2 * 1024 * 1024)];
            if let Some(dec) = decompress_ue_payload(window, method, MAX_ENTRY_BYTES) {
                let found = extract_dxbc_containers_from_blob(
                    &dec,
                    max_shaders.saturating_sub(shaders.len()),
                );
                for sh in found {
                    if seen.insert(sh.blake3_hex.clone()) {
                        shaders.push(sh);
                    }
                }
            }
            pos = pos.saturating_add(4);
        } else {
            pos += 1;
        }
    }
    shaders
}

pub fn parse_upipelinecache(data: &[u8]) -> Option<UePipelineCacheInfo> {
    if data.len() < 32 || data.len() > MAX_ENTRY_BYTES {
        return None;
    }
    let magic = u64::from_le_bytes(data[0..8].try_into().ok()?);
    if magic != UE_PIPELINE_CACHE_MAGIC && &data[0..4] != b"PSOC" {
        return None;
    }
    let version = u32::from_le_bytes(data[8..12].try_into().ok()?);
    let game_version = u32::from_le_bytes(data[12..16].try_into().ok()?);
    let platform = u32::from_le_bytes(data[16..20].try_into().ok()?);
    let valid_eof = data.len() >= 8
        && u64::from_le_bytes(data[data.len() - 8..].try_into().ok()?) == UE_PIPELINE_CACHE_EOF;

    let mut pairings = Vec::new();
    if let Some(rel) = data.windows(8).position(|w| w == EXO_UE_PAIR_MAGIC) {
        let mut cur = Cursor::new(&data[rel + 8..]);
        let count = cur
            .read_u32()
            .unwrap_or(0)
            .min(MAX_SHADER_EXTRACTION_JOBS as u32);
        for _ in 0..count {
            let Some(kind) = cur.read_u8() else {
                break;
            };
            match kind {
                0 => {
                    let Some(cs_hash) = cur.read_fstring() else {
                        break;
                    };
                    if !cs_hash.is_empty() {
                        pairings.push(UePipelinePairing {
                            vs_hash: None,
                            ps_hash: None,
                            cs_hash: Some(cs_hash),
                        });
                    }
                }
                1 => {
                    let Some(vs_hash) = cur.read_fstring() else {
                        break;
                    };
                    let Some(ps_hash) = cur.read_fstring() else {
                        break;
                    };
                    if !vs_hash.is_empty() {
                        pairings.push(UePipelinePairing {
                            vs_hash: Some(vs_hash),
                            ps_hash: if ps_hash.is_empty() {
                                None
                            } else {
                                Some(ps_hash)
                            },
                            cs_hash: None,
                        });
                    }
                }
                _ => break,
            }
        }
    }

    Some(UePipelineCacheInfo {
        version,
        game_version,
        platform,
        valid_eof,
        pairings,
    })
}

fn collect_loose_dx_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 4 || out.len() >= 256 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_loose_dx_files(&p, depth + 1, out);
        } else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
            let lower = ext.to_ascii_lowercase();
            if matches!(
                lower.as_str(),
                "cso" | "dxil" | "dxbc" | "ushaderbytecode" | "upipelinecache" | "ushaderprecache"
            ) {
                out.push(p);
            }
        }
    }
}

pub fn extract_game_shader_jobs(
    profile: &GameShaderProfile,
    recorded_pso_path: Option<&Path>,
) -> ExtractedGamePipelines {
    let mut out = ExtractedGamePipelines::default();
    let mut shaders_by_hash: HashMap<String, ParsedDxShader> = HashMap::new();
    let mut pairings: Vec<UePipelinePairing> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut next_index = 0u32;

    if let Some(rec_path) = recorded_pso_path
        && rec_path.is_file()
        && let Ok(records) = read_pso_records(rec_path)
    {
        for rec in records {
            if out.jobs.len() >= MAX_SHADER_EXTRACTION_JOBS {
                break;
            }
            if seen_keys.insert(rec.key_hex.clone()) {
                out.jobs.push(WorkerPsoJob {
                    index: next_index,
                    label: format!("recorded:{}", &rec.key_hex[..rec.key_hex.len().min(12)]),
                    record: rec,
                    fault: WorkerFaultInjection::None,
                });
                next_index += 1;
            }
        }
    }

    let mut payload_buffers: Vec<(String, Vec<u8>)> = Vec::new();

    for art in &profile.precache_artifacts {
        let art_path = Path::new(&art.path);
        match art.kind {
            PrecacheKind::UePak => {
                out.archives_scanned += 1;
                let scan = read_pak_shader_entries(art_path);
                if scan.encrypted {
                    out.encrypted_archives += 1;
                }
                out.oodle_skipped += scan.oodle_skipped;
                out.bytes_scanned = out.bytes_scanned.saturating_add(scan.bytes_read);
                for entry in scan.entries {
                    payload_buffers.push((entry.virtual_path, entry.data));
                }
            }
            PrecacheKind::UeIoStore => {
                out.archives_scanned += 1;
                let scan = read_utoc_shader_entries(art_path);
                if scan.encrypted {
                    out.encrypted_archives += 1;
                }
                out.oodle_skipped += scan.oodle_skipped;
                out.bytes_scanned = out.bytes_scanned.saturating_add(scan.bytes_read);
                for entry in scan.entries {
                    payload_buffers.push((entry.virtual_path, entry.data));
                }
            }
            PrecacheKind::UePipelineCache | PrecacheKind::UeShaderBytecode => {
                if let Ok(meta) = fs::metadata(art_path)
                    && meta.len() <= MAX_LOOSE_SHADER_FILE_BYTES
                    && let Ok(bytes) = fs::read(art_path)
                {
                    out.bytes_scanned = out.bytes_scanned.saturating_add(bytes.len() as u64);
                    payload_buffers.push((art.path.clone(), bytes));
                }
            }
            _ => {}
        }
    }

    let mut loose_files = Vec::new();
    collect_loose_dx_files(Path::new(&profile.install_dir), 0, &mut loose_files);
    for path in loose_files {
        if let Ok(meta) = fs::metadata(&path)
            && meta.len() <= MAX_LOOSE_SHADER_FILE_BYTES
            && let Ok(bytes) = fs::read(&path)
        {
            out.bytes_scanned = out.bytes_scanned.saturating_add(bytes.len() as u64);
            payload_buffers.push((path.display().to_string(), bytes));
        }
    }

    for (name, bytes) in payload_buffers {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".upipelinecache") || lower.ends_with(".ushaderprecache") {
            if let Some(info) = parse_upipelinecache(&bytes) {
                pairings.extend(info.pairings);
            }
            continue;
        }
        if lower.ends_with(".cso") || lower.ends_with(".dxil") || lower.ends_with(".dxbc") {
            if let Some(parsed) = parse_dxbc_container(&bytes) {
                shaders_by_hash
                    .entry(parsed.blake3_hex.clone())
                    .or_insert(parsed);
            }
            continue;
        }
        for parsed in parse_ushaderbytecode(&bytes, MAX_SHADER_EXTRACTION_JOBS) {
            shaders_by_hash
                .entry(parsed.blake3_hex.clone())
                .or_insert(parsed);
        }
    }

    out.shaders_found = shaders_by_hash.len();

    let mut used_vs_ps: HashSet<String> = HashSet::new();
    for pair in &pairings {
        if out.jobs.len() >= MAX_SHADER_EXTRACTION_JOBS {
            break;
        }
        if let Some(ref cs_h) = pair.cs_hash
            && let Some(cs) = shaders_by_hash.get(cs_h)
            && let Ok(rec) = build_compute_pso_record(cs)
            && seen_keys.insert(rec.key_hex.clone())
        {
            out.jobs.push(WorkerPsoJob {
                index: next_index,
                label: format!("ue-cs:{}", &cs.blake3_hex[..12]),
                record: rec,
                fault: WorkerFaultInjection::None,
            });
            next_index += 1;
            used_vs_ps.insert(cs.blake3_hex.clone());
        }
        if let Some(ref vs_h) = pair.vs_hash
            && let Some(vs) = shaders_by_hash.get(vs_h)
        {
            let ps = pair.ps_hash.as_deref().and_then(|h| shaders_by_hash.get(h));
            if let Ok(rec) = build_graphics_pso_record(vs, ps)
                && seen_keys.insert(rec.key_hex.clone())
            {
                out.jobs.push(WorkerPsoJob {
                    index: next_index,
                    label: format!("ue-gfx:{}", &vs.blake3_hex[..12]),
                    record: rec,
                    fault: WorkerFaultInjection::None,
                });
                next_index += 1;
                used_vs_ps.insert(vs.blake3_hex.clone());
                if let Some(p) = ps {
                    used_vs_ps.insert(p.blake3_hex.clone());
                }
            }
        }
    }

    let mut sorted_hashes: Vec<String> = shaders_by_hash.keys().cloned().collect();
    sorted_hashes.sort();

    let mut unpaired_vs = Vec::new();
    let mut unpaired_ps = Vec::new();
    for h in sorted_hashes {
        if out.jobs.len() >= MAX_SHADER_EXTRACTION_JOBS {
            break;
        }
        let Some(shader) = shaders_by_hash.get(&h) else {
            continue;
        };
        if shader.stage == DxShaderStage::Compute {
            if let Ok(rec) = build_compute_pso_record(shader)
                && seen_keys.insert(rec.key_hex.clone())
            {
                out.jobs.push(WorkerPsoJob {
                    index: next_index,
                    label: format!("cs:{}", &shader.blake3_hex[..12]),
                    record: rec,
                    fault: WorkerFaultInjection::None,
                });
                next_index += 1;
            }
        } else if shader.stage == DxShaderStage::Vertex && !used_vs_ps.contains(&h) {
            unpaired_vs.push(shader);
        } else if shader.stage == DxShaderStage::Pixel && !used_vs_ps.contains(&h) {
            unpaired_ps.push(shader);
        }
    }

    if unpaired_vs.len() == 1
        && unpaired_ps.len() <= 1
        && out.jobs.len() < MAX_SHADER_EXTRACTION_JOBS
        && let Ok(rec) = build_graphics_pso_record(unpaired_vs[0], unpaired_ps.first().copied())
        && seen_keys.insert(rec.key_hex.clone())
    {
        out.jobs.push(WorkerPsoJob {
            index: next_index,
            label: format!("gfx:{}", &unpaired_vs[0].blake3_hex[..12]),
            record: rec,
            fault: WorkerFaultInjection::None,
        });
    }

    if out.encrypted_archives > 0 {
        out.notes.push(format!(
            "{} encrypted UE archive(s) skipped (keys are never embedded)",
            out.encrypted_archives
        ));
    }
    if out.oodle_skipped > 0 {
        out.notes.push(format!(
            "{} Oodle-compressed UE entry(ies) skipped (proprietary codec)",
            out.oodle_skipped
        ));
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_cache::scan_game_directory_full;
    use crate::pso_dx12::Dx12WarmContext;
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn write_fstring(out: &mut Vec<u8>, s: &str) {
        let len = (s.len() + 1) as i32;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(s.as_bytes());
        out.push(0);
    }

    fn build_synthetic_pak_v11(entries: &[(&str, &[u8], &str)]) -> Vec<u8> {
        let mut pak = Vec::new();
        let mut encoded_entries = Vec::new();
        let mut dir_map: Vec<(&str, &str, i32)> = Vec::new();

        let method_names = ["Zlib", "Zstd", "LZ4"];

        for &(rel_path, payload, comp_name) in entries {
            let entry_off = pak.len() as u64;
            let (method_idx, stored_bytes) = match comp_name {
                "Zlib" => {
                    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
                    enc.write_all(payload).unwrap();
                    (1u32, enc.finish().unwrap())
                }
                "Zstd" => (2u32, zstd::stream::encode_all(payload, 1).unwrap()),
                "LZ4" => {
                    let mut lz4 = Vec::new();
                    let len = payload.len();
                    let hi = len.min(15) as u8;
                    lz4.push(hi << 4);
                    if len >= 15 {
                        let mut rem = len - 15;
                        while rem >= 255 {
                            lz4.push(255);
                            rem -= 255;
                        }
                        lz4.push(rem as u8);
                    }
                    lz4.extend_from_slice(payload);
                    (3u32, lz4)
                }
                _ => (0u32, payload.to_vec()),
            };

            let block_count = if method_idx != 0 { 1usize } else { 0usize };
            let hdr_sz = pak_entry_header_size(11, method_idx, block_count);
            pak.extend_from_slice(&vec![0u8; hdr_sz as usize]);
            pak.extend_from_slice(&stored_bytes);

            let enc_off = encoded_entries.len() as i32;
            let flags: u32 = (1 << 31)
                | (1 << 30)
                | (1 << 29)
                | ((method_idx & 0x3F) << 23)
                | (((block_count as u32) & 0xFFFF) << 6);
            encoded_entries.extend_from_slice(&flags.to_le_bytes());
            encoded_entries.extend_from_slice(&(entry_off as u32).to_le_bytes());
            encoded_entries.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            if method_idx != 0 {
                encoded_entries.extend_from_slice(&(stored_bytes.len() as u32).to_le_bytes());
            }

            let (dir, fname) = rel_path.rsplit_once('/').unwrap_or(("", rel_path));
            dir_map.push((dir, fname, enc_off));
        }

        let full_dir_offset = pak.len() as u64;
        let mut full_dir = Vec::new();
        full_dir.extend_from_slice(&(dir_map.len() as u32).to_le_bytes());
        for (dir, fname, enc_off) in dir_map {
            write_fstring(&mut full_dir, dir);
            full_dir.extend_from_slice(&1u32.to_le_bytes());
            write_fstring(&mut full_dir, fname);
            full_dir.extend_from_slice(&enc_off.to_le_bytes());
        }
        pak.extend_from_slice(&full_dir);

        let index_offset = pak.len() as u64;
        let mut index = Vec::new();
        write_fstring(&mut index, "../../../");
        index.extend_from_slice(&0u64.to_le_bytes());
        index.extend_from_slice(&0u32.to_le_bytes());
        index.extend_from_slice(&1u32.to_le_bytes());
        index.extend_from_slice(&full_dir_offset.to_le_bytes());
        index.extend_from_slice(&(full_dir.len() as u64).to_le_bytes());
        index.extend_from_slice(&[0u8; 20]);
        index.extend_from_slice(&(encoded_entries.len() as u32).to_le_bytes());
        index.extend_from_slice(&encoded_entries);
        index.extend_from_slice(&0u32.to_le_bytes());
        pak.extend_from_slice(&index);

        let mut footer = vec![0u8; 221];
        footer[16] = 0;
        footer[17..21].copy_from_slice(&UE_PAK_MAGIC.to_le_bytes());
        footer[21..25].copy_from_slice(&11u32.to_le_bytes());
        footer[25..33].copy_from_slice(&index_offset.to_le_bytes());
        footer[33..41].copy_from_slice(&(index.len() as u64).to_le_bytes());
        for (i, name) in method_names.iter().enumerate() {
            let base = 17 + 44 + i * 32;
            footer[base..base + name.len()].copy_from_slice(name.as_bytes());
        }
        pak.extend_from_slice(&footer);
        pak
    }

    fn build_synthetic_pipeline_cache(pairings: &[UePipelinePairing]) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(&UE_PIPELINE_CACHE_MAGIC.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&100u32.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&[0u8; 16]);
        buf.extend_from_slice(EXO_UE_PAIR_MAGIC);
        buf.extend_from_slice(&(pairings.len() as u32).to_le_bytes());
        for p in pairings {
            if let Some(ref cs) = p.cs_hash {
                buf.push(0);
                write_fstring(&mut buf, cs);
            } else if let Some(ref vs) = p.vs_hash {
                buf.push(1);
                write_fstring(&mut buf, vs);
                write_fstring(&mut buf, p.ps_hash.as_deref().unwrap_or(""));
            }
        }
        buf.extend_from_slice(&UE_PIPELINE_CACHE_EOF.to_le_bytes());
        buf
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "exo-ue-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_synthetic_ue_pak_footer() {
        let p = temp_dir("footer").join("sample.pak");
        let mut data = vec![0u8; 1024];
        let mut footer = vec![0u8; 204];
        footer[16] = 0;
        footer[17..21].copy_from_slice(&UE_PAK_MAGIC.to_le_bytes());
        footer[21..25].copy_from_slice(&11u32.to_le_bytes());
        footer[25..33].copy_from_slice(&512u64.to_le_bytes());
        footer[33..41].copy_from_slice(&256u64.to_le_bytes());
        data.extend_from_slice(&footer);
        fs::write(&p, &data).unwrap();
        let hdr = inspect_pak_header(&p).expect("should parse UE pak footer");
        assert_eq!(hdr.version, 11);
        assert_eq!(hdr.index_offset, 512);
        assert_eq!(hdr.index_size, 256);
        let _ = fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn parses_synthetic_utoc_header() {
        let p = temp_dir("utoc-hdr").join("sample.utoc");
        let mut hdr = [0u8; 144];
        hdr[0..16].copy_from_slice(UE_UTOC_MAGIC);
        hdr[16..20].copy_from_slice(&7u32.to_le_bytes());
        hdr[24..28].copy_from_slice(&144u32.to_le_bytes());
        hdr[28..32].copy_from_slice(&1200u32.to_le_bytes());
        hdr[32..36].copy_from_slice(&400u32.to_le_bytes());
        fs::write(&p, hdr).unwrap();
        let parsed = inspect_utoc_header(&p).expect("should parse utoc");
        assert_eq!(parsed.version, 7);
        assert_eq!(parsed.entry_count, 1200);
        let _ = fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn extracts_real_compute_and_graphics_shaders_from_v11_pak_zlib_zstd_lz4_and_pipeline_cache() {
        let root = temp_dir("pak-v11-full");
        let paks_dir = root.join("Game").join("Content").join("Paks");
        fs::create_dir_all(&paks_dir).unwrap();

        let (cs_blobs, _) = Dx12WarmContext::compile_hlsl_corpus_with_seed(2, 2, 5501).unwrap();
        let vs_hlsl = r#"
struct VsIn { float3 pos : POSITION; };
float4 main(VsIn input) : SV_Position { return float4(input.pos, 1.0); }
"#;
        let ps_hlsl = r#"
float4 main() : SV_Target0 { return float4(1.0, 0.5, 0.25, 1.0); }
"#;
        let vs_bytes = Dx12WarmContext::compile_hlsl_source(vs_hlsl, "main", "vs_5_0").unwrap();
        let ps_bytes = Dx12WarmContext::compile_hlsl_source(ps_hlsl, "main", "ps_5_0").unwrap();

        let vs_hash = blake3::hash(&vs_bytes).to_hex().to_string();
        let ps_hash = blake3::hash(&ps_bytes).to_hex().to_string();

        let mut bytecode_lib_a = b"FSHA_SYNTH_HEADER".to_vec();
        bytecode_lib_a.extend_from_slice(&cs_blobs[0]);
        bytecode_lib_a.extend_from_slice(&vs_bytes);

        let mut bytecode_lib_b = b"FSHA_SYNTH_ZSTD".to_vec();
        bytecode_lib_b.extend_from_slice(&cs_blobs[1]);

        let mut bytecode_lib_c = b"FSHA_SYNTH_LZ4".to_vec();
        bytecode_lib_c.extend_from_slice(&ps_bytes);

        let pso_cache = build_synthetic_pipeline_cache(&[UePipelinePairing {
            vs_hash: Some(vs_hash),
            ps_hash: Some(ps_hash),
            cs_hash: None,
        }]);

        let pak_bytes = build_synthetic_pak_v11(&[
            (
                "Game/Content/ShaderArchive-Global.ushaderbytecode",
                &bytecode_lib_a,
                "Zlib",
            ),
            (
                "Game/Content/ShaderArchive-Extra.ushaderbytecode",
                &bytecode_lib_b,
                "Zstd",
            ),
            (
                "Game/Content/ShaderArchive-Pixel.ushaderbytecode",
                &bytecode_lib_c,
                "LZ4",
            ),
            (
                "Game/Content/Game_PCD3D_SM5.upipelinecache",
                &pso_cache,
                "None",
            ),
            ("../../evil/traversal.ushaderbytecode", &cs_blobs[0], "None"),
        ]);
        fs::write(paks_dir.join("pakchunk0-Windows.pak"), &pak_bytes).unwrap();

        let profile = scan_game_directory_full(
            "steam:999001",
            "Synthetic UE5",
            "steam",
            &root,
            None,
            None,
            false,
            None,
        );
        let extracted = extract_game_shader_jobs(&profile, None);
        assert_eq!(extracted.archives_scanned, 1);
        assert_eq!(extracted.encrypted_archives, 0);
        assert_eq!(extracted.shaders_found, 4);
        assert_eq!(extracted.jobs.len(), 3);

        let ctx = Dx12WarmContext::new().unwrap();
        for job in &extracted.jobs {
            let rs = ctx
                .create_root_signature(&job.record.root_sig_blob)
                .unwrap();
            let _pso = ctx.create_pso_from_record(&rs, &job.record).unwrap();
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_synthetic_utoc_ucas_iostore_with_zstd_shader_archive() {
        let root = temp_dir("utoc-full");
        let paks_dir = root.join("Game").join("Content").join("Paks");
        fs::create_dir_all(&paks_dir).unwrap();

        let (cs_blobs, _) = Dx12WarmContext::compile_hlsl_corpus_with_seed(2, 2, 7701).unwrap();
        let mut payload = b"UE5_IOSTORE_SHADERS".to_vec();
        payload.extend_from_slice(&cs_blobs[0]);
        payload.extend_from_slice(&cs_blobs[1]);
        let compressed = zstd::stream::encode_all(payload.as_slice(), 1).unwrap();

        let ucas_path = paks_dir.join("pakchunk0-Windows.ucas");
        fs::write(&ucas_path, &compressed).unwrap();

        let mut dir_idx = Vec::new();
        write_fstring(&mut dir_idx, "../../../");
        dir_idx.extend_from_slice(&1u32.to_le_bytes());
        dir_idx.extend_from_slice(&0u32.to_le_bytes());
        dir_idx.extend_from_slice(&u32::MAX.to_le_bytes());
        dir_idx.extend_from_slice(&u32::MAX.to_le_bytes());
        dir_idx.extend_from_slice(&0u32.to_le_bytes());
        dir_idx.extend_from_slice(&1u32.to_le_bytes());
        dir_idx.extend_from_slice(&1u32.to_le_bytes());
        dir_idx.extend_from_slice(&u32::MAX.to_le_bytes());
        dir_idx.extend_from_slice(&0u32.to_le_bytes());
        dir_idx.extend_from_slice(&2u32.to_le_bytes());
        write_fstring(&mut dir_idx, "Content");
        write_fstring(&mut dir_idx, "Global.ushaderbytecode");

        let mut utoc = vec![0u8; 144];
        utoc[0..16].copy_from_slice(UE_UTOC_MAGIC);
        utoc[16..20].copy_from_slice(&5u32.to_le_bytes());
        utoc[24..28].copy_from_slice(&144u32.to_le_bytes());
        utoc[28..32].copy_from_slice(&1u32.to_le_bytes());
        utoc[32..36].copy_from_slice(&1u32.to_le_bytes());
        utoc[36..40].copy_from_slice(&12u32.to_le_bytes());
        utoc[40..44].copy_from_slice(&1u32.to_le_bytes());
        utoc[44..48].copy_from_slice(&32u32.to_le_bytes());
        utoc[48..52].copy_from_slice(&65536u32.to_le_bytes());
        utoc[52..56].copy_from_slice(&(dir_idx.len() as u32).to_le_bytes());
        utoc[72] = 0x01;

        utoc.extend_from_slice(&[0u8; 12]);
        let mut off_len = [0u8; 10];
        let len_u64 = payload.len() as u64;
        off_len[5] = ((len_u64 >> 32) & 0xFF) as u8;
        off_len[6] = ((len_u64 >> 24) & 0xFF) as u8;
        off_len[7] = ((len_u64 >> 16) & 0xFF) as u8;
        off_len[8] = ((len_u64 >> 8) & 0xFF) as u8;
        off_len[9] = (len_u64 & 0xFF) as u8;
        utoc.extend_from_slice(&off_len);

        let mut blk = [0u8; 12];
        let csz = compressed.len() as u32;
        let usz = payload.len() as u32;
        blk[5] = (csz & 0xFF) as u8;
        blk[6] = ((csz >> 8) & 0xFF) as u8;
        blk[7] = ((csz >> 16) & 0xFF) as u8;
        blk[8] = (usz & 0xFF) as u8;
        blk[9] = ((usz >> 8) & 0xFF) as u8;
        blk[10] = ((usz >> 16) & 0xFF) as u8;
        blk[11] = 1;
        utoc.extend_from_slice(&blk);

        let mut method_name = [0u8; 32];
        method_name[..4].copy_from_slice(b"Zstd");
        utoc.extend_from_slice(&method_name);
        utoc.extend_from_slice(&dir_idx);

        let utoc_path = paks_dir.join("pakchunk0-Windows.utoc");
        fs::write(&utoc_path, &utoc).unwrap();

        let scan = read_utoc_shader_entries(&utoc_path);
        assert!(!scan.encrypted);
        assert_eq!(scan.entries.len(), 1);
        let shaders = parse_ushaderbytecode(&scan.entries[0].data, 16);
        assert_eq!(shaders.len(), 2);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn hostile_and_fuzzed_pak_utoc_lz4_and_pipeline_cache_inputs_never_panic() {
        let root = temp_dir("fuzz");
        let pak_path = root.join("bad.pak");
        let utoc_path = root.join("bad.utoc");
        let ucas_path = root.join("bad.ucas");

        let mut seed = 0x1234_5678_9ABC_DEF0u64;
        for case in 0..256 {
            let len = (case * 23) % 512;
            let mut buf = vec![0u8; len];
            for b in &mut buf {
                seed = seed
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                *b = (seed >> 28) as u8;
            }
            let _ = decompress_lz4_block(&buf, 4096, 8192);
            let _ = parse_ushaderbytecode(&buf, 16);
            let _ = parse_upipelinecache(&buf);
            if case < 32 {
                fs::write(&pak_path, &buf).unwrap();
                let _ = read_pak_shader_entries(&pak_path);
                fs::write(&utoc_path, &buf).unwrap();
                fs::write(&ucas_path, &buf).unwrap();
                let _ = read_utoc_shader_entries(&utoc_path);
            }
        }

        assert!(sanitize_virtual_path("../../Windows/System32/cmd.exe").is_none());
        assert!(sanitize_virtual_path("C:\\evil\\file.cso").is_none());
        assert_eq!(
            sanitize_virtual_path("Game\\Content\\Global.ushaderbytecode").as_deref(),
            Some("Game/Content/Global.ushaderbytecode")
        );

        let mut enc_pak = vec![0u8; 512];
        let mut footer = vec![0u8; 204];
        footer[16] = 1;
        footer[17..21].copy_from_slice(&UE_PAK_MAGIC.to_le_bytes());
        footer[21..25].copy_from_slice(&11u32.to_le_bytes());
        footer[25..33].copy_from_slice(&64u64.to_le_bytes());
        footer[33..41].copy_from_slice(&128u64.to_le_bytes());
        enc_pak.extend_from_slice(&footer);
        fs::write(&pak_path, &enc_pak).unwrap();
        let enc_scan = read_pak_shader_entries(&pak_path);
        assert!(enc_scan.encrypted);
        assert!(enc_scan.entries.is_empty());

        let _ = fs::remove_dir_all(&root);
    }
}
