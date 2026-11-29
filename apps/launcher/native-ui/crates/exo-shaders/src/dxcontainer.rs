use crate::pso_format::{
    RecordedGraphicsState, RecordedInputElement, RecordedPsoKind, RecordedPsoRecord,
    compute_pso_key,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::{
    D3D_ROOT_SIGNATURE_VERSION_1, D3D12_APPEND_ALIGNED_ELEMENT, D3D12_BLEND_DESC, D3D12_BLEND_ONE,
    D3D12_BLEND_OP_ADD, D3D12_BLEND_ZERO, D3D12_COLOR_WRITE_ENABLE_ALL,
    D3D12_COMPARISON_FUNC_ALWAYS, D3D12_COMPARISON_FUNC_LESS, D3D12_CULL_MODE_BACK,
    D3D12_DEPTH_STENCIL_DESC, D3D12_DEPTH_STENCILOP_DESC, D3D12_DEPTH_WRITE_MASK_ALL,
    D3D12_DESCRIPTOR_RANGE, D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND, D3D12_DESCRIPTOR_RANGE_TYPE,
    D3D12_DESCRIPTOR_RANGE_TYPE_CBV, D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER,
    D3D12_DESCRIPTOR_RANGE_TYPE_SRV, D3D12_DESCRIPTOR_RANGE_TYPE_UAV, D3D12_FILL_MODE_SOLID,
    D3D12_LOGIC_OP_NOOP, D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE, D3D12_RASTERIZER_DESC,
    D3D12_RENDER_TARGET_BLEND_DESC, D3D12_ROOT_DESCRIPTOR_TABLE, D3D12_ROOT_PARAMETER,
    D3D12_ROOT_PARAMETER_0, D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE, D3D12_ROOT_SIGNATURE_DESC,
    D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT, D3D12_ROOT_SIGNATURE_FLAG_NONE,
    D3D12_SHADER_VISIBILITY_ALL, D3D12_STENCIL_OP_KEEP, D3D12SerializeRootSignature,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R32_FLOAT, DXGI_FORMAT_R32_SINT, DXGI_FORMAT_R32_UINT,
    DXGI_FORMAT_R32G32_FLOAT, DXGI_FORMAT_R32G32_SINT, DXGI_FORMAT_R32G32_UINT,
    DXGI_FORMAT_R32G32B32_FLOAT, DXGI_FORMAT_R32G32B32_SINT, DXGI_FORMAT_R32G32B32_UINT,
    DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_FORMAT_R32G32B32A32_SINT, DXGI_FORMAT_R32G32B32A32_UINT,
};

const DXBC_MAGIC: &[u8; 4] = b"DXBC";
const MAX_DXBC_BYTES: usize = 16 * 1024 * 1024;
const MAX_DXBC_PARTS: usize = 64;
const MAX_BINDINGS: usize = 4096;
const MAX_SIGNATURE_ELEMENTS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DxShaderStage {
    Pixel,
    Vertex,
    Geometry,
    Hull,
    Domain,
    Compute,
    Library,
    Mesh,
    Amplification,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DxResourceKind {
    Cbv,
    Srv,
    Uav,
    Sampler,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DxResourceBinding {
    pub kind: DxResourceKind,
    pub space: u32,
    pub register: u32,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DxSignatureElement {
    pub semantic_name: String,
    pub semantic_index: u32,
    pub mask: u8,
    pub component_type: u32,
    pub system_value_type: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedDxShader {
    pub blake3_hex: String,
    pub stage: DxShaderStage,
    pub model_major: u8,
    pub model_minor: u8,
    pub is_dxil: bool,
    pub embedded_root_sig: Option<Vec<u8>>,
    pub bindings: Vec<DxResourceBinding>,
    pub input_elements: Vec<DxSignatureElement>,
    pub rt_count: u32,
    pub bytecode: Vec<u8>,
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let slice = buf.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let slice = buf.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_cstr(buf: &[u8], off: usize, max_len: usize) -> Option<String> {
    if off >= buf.len() {
        return None;
    }
    let rem = &buf[off..];
    let limit = rem.len().min(max_len);
    let end = rem[..limit].iter().position(|&b| b == 0).unwrap_or(limit);
    let raw = &rem[..end];
    if raw.is_empty() || !raw.iter().all(|b| b.is_ascii_graphic() || *b == b'_') {
        return None;
    }
    std::str::from_utf8(raw).ok().map(str::to_string)
}

fn stage_from_program_type(pt: u16) -> DxShaderStage {
    match pt {
        0 => DxShaderStage::Pixel,
        1 => DxShaderStage::Vertex,
        2 => DxShaderStage::Geometry,
        3 => DxShaderStage::Hull,
        4 => DxShaderStage::Domain,
        5 => DxShaderStage::Compute,
        6 => DxShaderStage::Library,
        13 => DxShaderStage::Mesh,
        14 => DxShaderStage::Amplification,
        _ => DxShaderStage::Unknown,
    }
}

fn stage_from_psv_byte(b: u8) -> DxShaderStage {
    match b {
        1 => DxShaderStage::Pixel,
        2 => DxShaderStage::Vertex,
        3 => DxShaderStage::Geometry,
        4 => DxShaderStage::Hull,
        5 => DxShaderStage::Domain,
        6 => DxShaderStage::Compute,
        7 => DxShaderStage::Library,
        13 => DxShaderStage::Mesh,
        14 => DxShaderStage::Amplification,
        _ => DxShaderStage::Unknown,
    }
}

fn parse_rdef_bindings(chunk: &[u8]) -> Vec<DxResourceBinding> {
    let Some(rb_count) = read_u32_le(chunk, 8) else {
        return Vec::new();
    };
    let Some(rb_offset) = read_u32_le(chunk, 12) else {
        return Vec::new();
    };
    let target_ver = read_u16_le(chunk, 16).unwrap_or(0);
    let major = (target_ver >> 8) & 0xFF;
    let minor = target_ver & 0xFF;
    let is_sm51 = chunk.get(28..32) == Some(b"RD11") && (major > 5 || (major == 5 && minor >= 1));
    let stride = if is_sm51 { 40usize } else { 32usize };
    let count = (rb_count as usize).min(MAX_BINDINGS);
    let mut out = Vec::new();
    for i in 0..count {
        let Some(base) = (rb_offset as usize).checked_add(i.saturating_mul(stride)) else {
            break;
        };
        if base.saturating_add(stride) > chunk.len() {
            break;
        }
        let Some(input_type) = read_u32_le(chunk, base + 4) else {
            break;
        };
        let Some(bind_point) = read_u32_le(chunk, base + 20) else {
            break;
        };
        let Some(bind_count) = read_u32_le(chunk, base + 24) else {
            break;
        };
        let space = if is_sm51 {
            read_u32_le(chunk, base + 32).unwrap_or(0)
        } else {
            0
        };
        let kind = match input_type {
            0 => DxResourceKind::Cbv,
            1 | 2 | 5 | 7 => DxResourceKind::Srv,
            3 => DxResourceKind::Sampler,
            4 | 6 | 8 | 9 | 10 | 11 => DxResourceKind::Uav,
            _ => continue,
        };
        let normalized_count = if bind_count == 0 {
            u32::MAX
        } else {
            bind_count
        };
        out.push(DxResourceBinding {
            kind,
            space,
            register: bind_point,
            count: normalized_count,
        });
    }
    out
}

fn parse_psv0(chunk: &[u8]) -> (Option<DxShaderStage>, Vec<DxResourceBinding>) {
    let Some(runtime_size) = read_u32_le(chunk, 0) else {
        return (None, Vec::new());
    };
    let rt_size = runtime_size as usize;
    let Some(res_count_off) = 4usize.checked_add(rt_size) else {
        return (None, Vec::new());
    };
    if res_count_off > chunk.len() {
        return (None, Vec::new());
    }
    let stage = if rt_size >= 28 {
        chunk
            .get(4 + 24)
            .copied()
            .map(stage_from_psv_byte)
            .filter(|&s| s != DxShaderStage::Unknown)
    } else {
        None
    };
    let Some(res_count) = read_u32_le(chunk, res_count_off) else {
        return (stage, Vec::new());
    };
    if res_count == 0 {
        return (stage, Vec::new());
    }
    let Some(res_stride_off) = res_count_off.checked_add(4) else {
        return (stage, Vec::new());
    };
    let Some(res_stride) = read_u32_le(chunk, res_stride_off) else {
        return (stage, Vec::new());
    };
    let stride = res_stride as usize;
    if !(16..=64).contains(&stride) {
        return (stage, Vec::new());
    }
    let Some(table_start) = res_stride_off.checked_add(4) else {
        return (stage, Vec::new());
    };
    let count = (res_count as usize).min(MAX_BINDINGS);
    let mut out = Vec::new();
    for i in 0..count {
        let Some(base) = table_start.checked_add(i.saturating_mul(stride)) else {
            break;
        };
        if base.saturating_add(16) > chunk.len() {
            break;
        }
        let Some(res_type) = read_u32_le(chunk, base) else {
            break;
        };
        let Some(space) = read_u32_le(chunk, base + 4) else {
            break;
        };
        let Some(lower) = read_u32_le(chunk, base + 8) else {
            break;
        };
        let Some(upper) = read_u32_le(chunk, base + 12) else {
            break;
        };
        let kind = match res_type {
            1 => DxResourceKind::Cbv,
            2..=4 => DxResourceKind::Srv,
            5..=8 => DxResourceKind::Uav,
            9 => DxResourceKind::Sampler,
            _ => continue,
        };
        let bind_count = if upper == u32::MAX || upper < lower {
            u32::MAX
        } else {
            upper.saturating_sub(lower).saturating_add(1)
        };
        out.push(DxResourceBinding {
            kind,
            space,
            register: lower,
            count: bind_count,
        });
    }
    (stage, out)
}

fn parse_signature_chunk(chunk: &[u8], has_stream: bool) -> Vec<DxSignatureElement> {
    let Some(elem_count) = read_u32_le(chunk, 0) else {
        return Vec::new();
    };
    let stride = if has_stream { 28usize } else { 24usize };
    let count = (elem_count as usize).min(MAX_SIGNATURE_ELEMENTS);
    let mut out = Vec::new();
    for i in 0..count {
        let Some(base) = 8usize.checked_add(i.saturating_mul(stride)) else {
            break;
        };
        if base.saturating_add(stride) > chunk.len() {
            break;
        }
        let shift = if has_stream { 4 } else { 0 };
        let Some(name_off) = read_u32_le(chunk, base + shift) else {
            break;
        };
        let Some(semantic_index) = read_u32_le(chunk, base + shift + 4) else {
            break;
        };
        let Some(system_value_type) = read_u32_le(chunk, base + shift + 8) else {
            break;
        };
        let Some(component_type) = read_u32_le(chunk, base + shift + 12) else {
            break;
        };
        let mask = chunk.get(base + shift + 20).copied().unwrap_or(0);
        let Some(semantic_name) = read_cstr(chunk, name_off as usize, 64) else {
            continue;
        };
        out.push(DxSignatureElement {
            semantic_name,
            semantic_index,
            mask,
            component_type,
            system_value_type,
        });
    }
    out
}

pub fn parse_dxbc_container(data: &[u8]) -> Option<ParsedDxShader> {
    if data.len() < 32 || &data[0..4] != DXBC_MAGIC {
        return None;
    }
    let container_size = read_u32_le(data, 24)? as usize;
    let part_count = read_u32_le(data, 28)? as usize;
    if container_size < 32 || container_size > data.len() || container_size > MAX_DXBC_BYTES {
        return None;
    }
    if part_count == 0 || part_count > MAX_DXBC_PARTS {
        return None;
    }
    let table_end = 32usize.checked_add(part_count.checked_mul(4)?)?;
    if table_end > container_size {
        return None;
    }
    let container = &data[..container_size];

    let mut stage = DxShaderStage::Unknown;
    let mut model_major = 0u8;
    let mut model_minor = 0u8;
    let mut is_dxil = false;
    let mut has_code_part = false;
    let mut embedded_root_sig = None;
    let mut rdef_bindings = Vec::new();
    let mut psv_bindings = Vec::new();
    let mut psv_stage = None;
    let mut input_elements = Vec::new();
    let mut output_elements = Vec::new();

    for i in 0..part_count {
        let part_off = read_u32_le(container, 32 + i * 4)? as usize;
        if part_off < table_end || part_off.checked_add(8)? > container_size {
            return None;
        }
        let fourcc = &container[part_off..part_off + 4];
        let part_size = read_u32_le(container, part_off + 4)? as usize;
        let payload_start = part_off + 8;
        let payload_end = payload_start.checked_add(part_size)?;
        if payload_end > container_size {
            return None;
        }
        let payload = &container[payload_start..payload_end];
        match fourcc {
            b"SHEX" | b"SHDR" => {
                has_code_part = true;
                if let Some(ver) = read_u32_le(payload, 0) {
                    let pt = ((ver >> 16) & 0xFFFF) as u16;
                    stage = stage_from_program_type(pt);
                    model_major = ((ver >> 4) & 0xF) as u8;
                    model_minor = (ver & 0xF) as u8;
                }
            }
            b"DXIL" => {
                has_code_part = true;
                is_dxil = true;
                if let Some(ver) = read_u32_le(payload, 0) {
                    let pt = ((ver >> 16) & 0xFFFF) as u16;
                    stage = stage_from_program_type(pt);
                    model_major = ((ver >> 4) & 0xF) as u8;
                    model_minor = (ver & 0xF) as u8;
                }
            }
            b"RTS0" => {
                if !payload.is_empty() {
                    embedded_root_sig = Some(payload.to_vec());
                }
            }
            b"RDEF" => {
                rdef_bindings = parse_rdef_bindings(payload);
            }
            b"PSV0" => {
                let (st, binds) = parse_psv0(payload);
                psv_stage = st;
                psv_bindings = binds;
            }
            b"ISGN" => {
                input_elements = parse_signature_chunk(payload, false);
            }
            b"ISG1" => {
                input_elements = parse_signature_chunk(payload, true);
            }
            b"OSGN" => {
                output_elements = parse_signature_chunk(payload, false);
            }
            b"OSG1" => {
                output_elements = parse_signature_chunk(payload, true);
            }
            _ => {}
        }
    }

    if !has_code_part {
        return None;
    }
    if stage == DxShaderStage::Unknown
        && let Some(st) = psv_stage
    {
        stage = st;
    }
    if stage == DxShaderStage::Unknown {
        return None;
    }

    let bindings = if !psv_bindings.is_empty() {
        psv_bindings
    } else {
        rdef_bindings
    };

    let rt_count = if stage == DxShaderStage::Pixel {
        let targets = output_elements
            .iter()
            .filter(|e| e.semantic_name.eq_ignore_ascii_case("SV_Target"))
            .count() as u32;
        targets.clamp(1, 8)
    } else {
        1
    };

    let blake3_hex = blake3::hash(container).to_hex().to_string();
    Some(ParsedDxShader {
        blake3_hex,
        stage,
        model_major,
        model_minor,
        is_dxil,
        embedded_root_sig,
        bindings,
        input_elements,
        rt_count,
        bytecode: container.to_vec(),
    })
}

pub fn extract_dxbc_containers_from_blob(blob: &[u8], max_shaders: usize) -> Vec<ParsedDxShader> {
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut pos = 0usize;
    while pos + 32 <= blob.len() && out.len() < max_shaders {
        let Some(rel) = blob[pos..].windows(4).position(|w| w == DXBC_MAGIC) else {
            break;
        };
        let start = pos + rel;
        if let Some(parsed) = parse_dxbc_container(&blob[start..]) {
            let advance = parsed.bytecode.len().max(4);
            if seen.insert(parsed.blake3_hex.clone()) {
                out.push(parsed);
            }
            pos = start.saturating_add(advance);
        } else {
            pos = start.saturating_add(4);
        }
    }
    out
}

pub fn synthesize_root_signature_blob(
    shaders: &[&ParsedDxShader],
    allow_input_layout: bool,
) -> Result<Vec<u8>, String> {
    for shader in shaders {
        if let Some(ref embedded) = shader.embedded_root_sig
            && !embedded.is_empty()
        {
            return Ok(embedded.clone());
        }
    }

    let mut merged: BTreeMap<(DxResourceKind, u32), Vec<(u32, u32)>> = BTreeMap::new();
    for shader in shaders {
        for b in &shader.bindings {
            merged
                .entry((b.kind, b.space))
                .or_default()
                .push((b.register, b.count));
        }
    }

    let mut resource_ranges: Vec<D3D12_DESCRIPTOR_RANGE> = Vec::new();
    let mut sampler_ranges: Vec<D3D12_DESCRIPTOR_RANGE> = Vec::new();

    for ((kind, space), mut entries) in merged {
        entries.sort_unstable();
        entries.dedup();
        let range_type: D3D12_DESCRIPTOR_RANGE_TYPE = match kind {
            DxResourceKind::Cbv => D3D12_DESCRIPTOR_RANGE_TYPE_CBV,
            DxResourceKind::Srv => D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
            DxResourceKind::Uav => D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
            DxResourceKind::Sampler => D3D12_DESCRIPTOR_RANGE_TYPE_SAMPLER,
        };
        let mut coalesced: Vec<(u32, u32)> = Vec::new();
        for (reg, count) in entries {
            if let Some(last) = coalesced.last_mut() {
                if last.1 == u32::MAX {
                    continue;
                }
                let last_end = last.0.saturating_add(last.1);
                if reg <= last_end {
                    if count == u32::MAX {
                        last.1 = u32::MAX;
                    } else {
                        let new_end = reg.saturating_add(count).max(last_end);
                        last.1 = new_end.saturating_sub(last.0);
                    }
                    continue;
                }
            }
            coalesced.push((reg, count));
        }
        for (base_reg, count) in coalesced {
            let desc = D3D12_DESCRIPTOR_RANGE {
                RangeType: range_type,
                NumDescriptors: count,
                BaseShaderRegister: base_reg,
                RegisterSpace: space,
                OffsetInDescriptorsFromTableStart: D3D12_DESCRIPTOR_RANGE_OFFSET_APPEND,
            };
            if kind == DxResourceKind::Sampler {
                sampler_ranges.push(desc);
            } else {
                resource_ranges.push(desc);
            }
        }
    }

    let mut params: Vec<D3D12_ROOT_PARAMETER> = Vec::new();
    if !resource_ranges.is_empty() {
        params.push(D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: resource_ranges.len() as u32,
                    pDescriptorRanges: resource_ranges.as_ptr(),
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        });
    }
    if !sampler_ranges.is_empty() {
        params.push(D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: sampler_ranges.len() as u32,
                    pDescriptorRanges: sampler_ranges.as_ptr(),
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        });
    }

    let flags = if allow_input_layout {
        D3D12_ROOT_SIGNATURE_FLAG_ALLOW_INPUT_ASSEMBLER_INPUT_LAYOUT
    } else {
        D3D12_ROOT_SIGNATURE_FLAG_NONE
    };
    let rs_desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: params.len() as u32,
        pParameters: if params.is_empty() {
            std::ptr::null()
        } else {
            params.as_ptr()
        },
        NumStaticSamplers: 0,
        pStaticSamplers: std::ptr::null(),
        Flags: flags,
    };

    unsafe {
        let mut sig_blob: Option<ID3DBlob> = None;
        let mut err_blob: Option<ID3DBlob> = None;
        D3D12SerializeRootSignature(
            &rs_desc,
            D3D_ROOT_SIGNATURE_VERSION_1,
            &mut sig_blob,
            Some(&mut err_blob),
        )
        .map_err(|e| format!("D3D12SerializeRootSignature failed: {e}"))?;
        let sig_blob = sig_blob.ok_or_else(|| "empty root signature blob".to_string())?;
        let slice = std::slice::from_raw_parts(
            sig_blob.GetBufferPointer() as *const u8,
            sig_blob.GetBufferSize(),
        );
        Ok(slice.to_vec())
    }
}

fn pod_bytes<T>(val: &T) -> Vec<u8> {
    unsafe {
        std::slice::from_raw_parts((val as *const T) as *const u8, std::mem::size_of::<T>())
            .to_vec()
    }
}

fn dxgi_format_for_signature(mask: u8, component_type: u32) -> u32 {
    let lanes = (mask & 0x0F).count_ones();
    let fmt = match (component_type, lanes) {
        (1, 1) => DXGI_FORMAT_R32_UINT,
        (1, 2) => DXGI_FORMAT_R32G32_UINT,
        (1, 3) => DXGI_FORMAT_R32G32B32_UINT,
        (1, _) => DXGI_FORMAT_R32G32B32A32_UINT,
        (2, 1) => DXGI_FORMAT_R32_SINT,
        (2, 2) => DXGI_FORMAT_R32G32_SINT,
        (2, 3) => DXGI_FORMAT_R32G32B32_SINT,
        (2, _) => DXGI_FORMAT_R32G32B32A32_SINT,
        (_, 1) => DXGI_FORMAT_R32_FLOAT,
        (_, 2) => DXGI_FORMAT_R32G32_FLOAT,
        (_, 3) => DXGI_FORMAT_R32G32B32_FLOAT,
        _ => DXGI_FORMAT_R32G32B32A32_FLOAT,
    };
    fmt.0 as u32
}

pub fn default_graphics_state_for_vs_ps(
    vs: &ParsedDxShader,
    ps: Option<&ParsedDxShader>,
) -> RecordedGraphicsState {
    let mut blend = D3D12_BLEND_DESC::default();
    for rt in &mut blend.RenderTarget {
        *rt = D3D12_RENDER_TARGET_BLEND_DESC {
            BlendEnable: false.into(),
            LogicOpEnable: false.into(),
            SrcBlend: D3D12_BLEND_ONE,
            DestBlend: D3D12_BLEND_ZERO,
            BlendOp: D3D12_BLEND_OP_ADD,
            SrcBlendAlpha: D3D12_BLEND_ONE,
            DestBlendAlpha: D3D12_BLEND_ZERO,
            BlendOpAlpha: D3D12_BLEND_OP_ADD,
            LogicOp: D3D12_LOGIC_OP_NOOP,
            RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
        };
    }
    let raster = D3D12_RASTERIZER_DESC {
        FillMode: D3D12_FILL_MODE_SOLID,
        CullMode: D3D12_CULL_MODE_BACK,
        DepthClipEnable: true.into(),
        ..Default::default()
    };
    let default_stencil = D3D12_DEPTH_STENCILOP_DESC {
        StencilFailOp: D3D12_STENCIL_OP_KEEP,
        StencilDepthFailOp: D3D12_STENCIL_OP_KEEP,
        StencilPassOp: D3D12_STENCIL_OP_KEEP,
        StencilFunc: D3D12_COMPARISON_FUNC_ALWAYS,
    };
    let depth = D3D12_DEPTH_STENCIL_DESC {
        DepthEnable: false.into(),
        DepthWriteMask: D3D12_DEPTH_WRITE_MASK_ALL,
        DepthFunc: D3D12_COMPARISON_FUNC_LESS,
        StencilEnable: false.into(),
        StencilReadMask: 0xFF,
        StencilWriteMask: 0xFF,
        FrontFace: default_stencil,
        BackFace: default_stencil,
    };

    let mut input_elements = Vec::new();
    for el in &vs.input_elements {
        if el.system_value_type != 0 || el.semantic_name.to_ascii_uppercase().starts_with("SV_") {
            continue;
        }
        let format = dxgi_format_for_signature(el.mask, el.component_type);
        input_elements.push(RecordedInputElement {
            semantic_name: el.semantic_name.clone(),
            semantic_index: el.semantic_index,
            format,
            input_slot: 0,
            aligned_byte_offset: D3D12_APPEND_ALIGNED_ELEMENT,
            input_slot_class: 0,
            instance_data_step_rate: 0,
        });
    }

    let rt_count = ps.map(|p| p.rt_count).unwrap_or(1).clamp(1, 8);
    let mut rtv_formats = [0u32; 8];
    for fmt in rtv_formats.iter_mut().take(rt_count as usize) {
        *fmt = DXGI_FORMAT_R8G8B8A8_UNORM.0 as u32;
    }

    RecordedGraphicsState {
        blend_state_bytes: pod_bytes(&blend),
        sample_mask: u32::MAX,
        rasterizer_state_bytes: pod_bytes(&raster),
        depth_stencil_state_bytes: pod_bytes(&depth),
        ib_strip_cut_value: 0,
        primitive_topology_type: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE.0 as u32,
        num_render_targets: rt_count,
        rtv_formats,
        dsv_format: 0,
        sample_count: 1,
        sample_quality: 0,
        input_elements,
    }
}

pub fn build_compute_pso_record(cs: &ParsedDxShader) -> Result<RecordedPsoRecord, String> {
    if cs.stage != DxShaderStage::Compute {
        return Err("expected compute shader stage".into());
    }
    let root_sig_blob = synthesize_root_signature_blob(&[cs], false)?;
    let key_hex = compute_pso_key(&root_sig_blob, &cs.bytecode, 0);
    Ok(RecordedPsoRecord {
        key_hex,
        kind: RecordedPsoKind::Compute,
        root_sig_blob,
        vs: Vec::new(),
        ps: Vec::new(),
        ds: Vec::new(),
        hs: Vec::new(),
        gs: Vec::new(),
        cs: cs.bytecode.clone(),
        graphics_state: None,
        node_mask: 0,
    })
}

pub fn build_graphics_pso_record(
    vs: &ParsedDxShader,
    ps: Option<&ParsedDxShader>,
) -> Result<RecordedPsoRecord, String> {
    if vs.stage != DxShaderStage::Vertex {
        return Err("expected vertex shader stage".into());
    }
    let mut stages = vec![vs];
    if let Some(p) = ps {
        stages.push(p);
    }
    let root_sig_blob = synthesize_root_signature_blob(&stages, true)?;
    let gstate = default_graphics_state_for_vs_ps(vs, ps);
    let mut key_buf = Vec::new();
    key_buf.extend_from_slice(&vs.bytecode);
    if let Some(p) = ps {
        key_buf.extend_from_slice(&p.bytecode);
    }
    let key_hex = compute_pso_key(&root_sig_blob, &key_buf, 0);
    Ok(RecordedPsoRecord {
        key_hex,
        kind: RecordedPsoKind::Graphics,
        root_sig_blob,
        vs: vs.bytecode.clone(),
        ps: ps.map(|p| p.bytecode.clone()).unwrap_or_default(),
        ds: Vec::new(),
        hs: Vec::new(),
        gs: Vec::new(),
        cs: Vec::new(),
        graphics_state: Some(gstate),
        node_mask: 0,
    })
}

pub fn is_valid_dxbc_header(data: &[u8]) -> bool {
    data.len() >= 32
        && &data[0..4] == DXBC_MAGIC
        && read_u16_le(data, 20).is_some()
        && read_u32_le(data, 24).is_some_and(|sz| sz as usize >= 32 && sz as usize <= data.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pso_dx12::Dx12WarmContext;

    #[test]
    fn parses_fxc_compute_with_cbv_srv_uav_and_creates_real_dx12_pso() {
        let hlsl = r#"
cbuffer Params : register(b0) { float4 scale; };
StructuredBuffer<float4> srcBuf : register(t0);
RWStructuredBuffer<float4> dstBuf : register(u0);
[numthreads(8, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    dstBuf[id.x] = srcBuf[id.x] * scale;
}
"#;
        let bytecode = Dx12WarmContext::compile_hlsl_source(hlsl, "main", "cs_5_0").unwrap();
        let parsed = parse_dxbc_container(&bytecode).expect("valid dxbc compute");
        assert_eq!(parsed.stage, DxShaderStage::Compute);
        assert_eq!(parsed.model_major, 5);
        assert!(
            parsed
                .bindings
                .iter()
                .any(|b| b.kind == DxResourceKind::Cbv && b.register == 0)
        );
        assert!(
            parsed
                .bindings
                .iter()
                .any(|b| b.kind == DxResourceKind::Srv && b.register == 0)
        );
        assert!(
            parsed
                .bindings
                .iter()
                .any(|b| b.kind == DxResourceKind::Uav && b.register == 0)
        );

        let record = build_compute_pso_record(&parsed).unwrap();
        let ctx = Dx12WarmContext::new().unwrap();
        let rs = ctx.create_root_signature(&record.root_sig_blob).unwrap();
        let _pso = ctx.create_pso_from_record(&rs, &record).unwrap();
    }

    #[test]
    fn parses_fxc_graphics_vs_ps_with_texture_sampler_and_creates_real_dx12_pso() {
        let vs_hlsl = r#"
cbuffer Camera : register(b0) { float4x4 mvp; };
struct VsIn { float3 pos : POSITION; float2 uv : TEXCOORD0; };
struct VsOut { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
VsOut main(VsIn input) {
    VsOut o;
    o.pos = mul(float4(input.pos, 1.0), mvp);
    o.uv = input.uv;
    return o;
}
"#;
        let ps_hlsl = r#"
Texture2D tex0 : register(t0);
SamplerState samp0 : register(s0);
struct PsIn { float4 pos : SV_Position; float2 uv : TEXCOORD0; };
float4 main(PsIn input) : SV_Target0 {
    return tex0.Sample(samp0, input.uv);
}
"#;
        let vs_bytes = Dx12WarmContext::compile_hlsl_source(vs_hlsl, "main", "vs_5_0").unwrap();
        let ps_bytes = Dx12WarmContext::compile_hlsl_source(ps_hlsl, "main", "ps_5_0").unwrap();

        let vs = parse_dxbc_container(&vs_bytes).expect("valid vs");
        let ps = parse_dxbc_container(&ps_bytes).expect("valid ps");
        assert_eq!(vs.stage, DxShaderStage::Vertex);
        assert_eq!(ps.stage, DxShaderStage::Pixel);
        assert_eq!(vs.input_elements.len(), 2);
        assert_eq!(ps.rt_count, 1);

        let record = build_graphics_pso_record(&vs, Some(&ps)).unwrap();
        let ctx = Dx12WarmContext::new().unwrap();
        let rs = ctx.create_root_signature(&record.root_sig_blob).unwrap();
        let _pso = ctx.create_pso_from_record(&rs, &record).unwrap();
    }

    #[test]
    fn extracts_embedded_dxbc_containers_from_mixed_blob_and_survives_fuzz_mutations() {
        let (blobs, _) = Dx12WarmContext::compile_hlsl_corpus_with_seed(3, 2, 1234).unwrap();
        let mut mixed = Vec::new();
        mixed.extend_from_slice(b"RANDOM_HEADER_NOISE_DXBC_FAKE_");
        for b in &blobs {
            mixed.extend_from_slice(b);
            mixed.extend_from_slice(b"\x00\xFF\xAA\x55PADDING");
        }
        let found = extract_dxbc_containers_from_blob(&mixed, 16);
        assert_eq!(found.len(), 3);

        let mut seed = 0xDEAD_BEEF_CAFE_BABEu64;
        for case in 0..256 {
            let len = (case * 17) % 512;
            let mut buf = vec![0u8; len];
            for b in &mut buf {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                *b = (seed >> 24) as u8;
            }
            if buf.len() >= 4 {
                buf[0..4].copy_from_slice(DXBC_MAGIC);
            }
            let _ = parse_dxbc_container(&buf);
            let _ = extract_dxbc_containers_from_blob(&buf, 8);
        }
    }
}
