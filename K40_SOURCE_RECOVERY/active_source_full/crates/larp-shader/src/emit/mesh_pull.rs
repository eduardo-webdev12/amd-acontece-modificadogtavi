//! Mesh programs on a host without mesh shaders (Polaris). The mesh program is
//! lowered as a compute program (`lower::with_mesh_as_compute`) that writes each
//! group's indices and outputs to a block of the root UAV
//! `u<SLOT_MESH_OUT>` ([`MeshLayout`]); the draw that follows is a plain
//! triangle list of `primitives * 3` vertices an instance, an instance a group, through the vertex
//! shader made here, which reads its corner of its primitive from the block and
//! writes the mesh program's vertex outputs and the primitive outputs the pixel
//! shader reads (the same for the three corners). A culled primitive's corners
//! all land on one point outside the clip volume.

use super::bitcode::{Attr, Bin, Term, V, pred};
use super::container::SigElement;
use super::shader::{MESH_CULLED, MeshLayout, SLOT_MESH_OUT, Shader};
use super::{HostShader, HwStage, signature};
use crate::ShaderError;
use crate::dxbc::{Container, FourCC, u32_at};

fn sig(c: &Container, fourcc: FourCC) -> Result<Vec<SigElement>, ShaderError> {
    match c.part(fourcc) {
        Some(part) => signature(part.data),
        None => Ok(Vec::new()),
    }
}

/// acontese-amdlegacy: for each element of `elements` (a signature part's, whose rows
/// `container::signature` sorts by register), its element id. The compute form writes an
/// element's values at its id (`Shader::outputs`, `Shader::prims`), and the two orders differ
/// when elements share a register (TEXCOORD0.xyz and COLOR1.w of the map's terrain read each
/// other's values). `PSV0` lists the elements by id, the program's inputs, then its outputs,
/// then its primitive outputs: `prims` says which of the last two.
fn element_ids(c: &Container, elements: &[SigElement], prims: bool) -> Result<Vec<u32>, ShaderError> {
    const CUT: ShaderError = ShaderError::Malformed("a mesh program's PSV0 without its signature");
    let psv = c.part(FourCC::PSV0).ok_or(CUT)?.data;
    let info = u32_at(psv, 0)? as usize;
    let count = |at: usize| psv.get(4 + at).map(|&n| usize::from(n)).ok_or(CUT);
    let (inputs, outputs, primitives) = (count(28)?, count(29)?, count(30)?);
    let mut at = 4 + info;
    let resources = u32_at(psv, at)? as usize;
    at += 4;
    if resources > 0 {
        at += 4 + resources * u32_at(psv, at)? as usize;
    }
    at += 4 + u32_at(psv, at)? as usize;
    at += 4 + 4 * u32_at(psv, at)? as usize;
    if elements.is_empty() {
        return Ok(Vec::new());
    }
    let stride = u32_at(psv, at)? as usize;
    at += 4;
    let (first, n) = if prims { (inputs + outputs, primitives) } else { (inputs, outputs) };
    // Each element's register (none when not allocated), first column and semantic kind.
    let listed = (first..first + n)
        .map(|i| {
            let e = psv.get(at + stride * i..at + stride * i + 16).ok_or(CUT)?;
            let row = (e[10] & 0x40 != 0).then_some(u32::from(e[9]));
            Ok((row, e[10] >> 4 & 3, e[11]))
        })
        .collect::<Result<Vec<_>, ShaderError>>()?;
    elements
        .iter()
        .map(|e| {
            listed
                .iter()
                .position(|&(row, col, kind)| match e.row {
                    Some(_) => row == e.row && col == e.col,
                    None => row.is_none() && kind == e.kind,
                })
                .map(|id| id as u32)
                .ok_or(ShaderError::Malformed("a mesh output its PSV0 does not list"))
        })
        .collect()
}

/// The block layout of the mesh program `mesh` (its usual translation, as
/// [`HostShader::dxil`]): the same as its compute form writes.
pub fn mesh_layout(mesh: &[u8]) -> Result<MeshLayout, ShaderError> {
    let c = Container::parse(mesh)?;
    let psv = c
        .part(FourCC::PSV0)
        .ok_or(ShaderError::Malformed("a mesh program without PSV0"))?
        .data;
    let at = |o: usize| -> Result<u32, ShaderError> { Ok(u32_at(psv, 4 + o)?) };
    let half = |o: usize| -> Result<u32, ShaderError> {
        let b = psv
            .get(4 + o..6 + o)
            .ok_or(ShaderError::Malformed("truncated PSV0"))?;
        Ok(u32::from(u16::from_le_bytes([b[0], b[1]])))
    };
    let (max_vertices, max_primitives) = (half(12)?, half(14)?);
    let threads = at(36)?;
    let outputs = sig(&c, FourCC::OSG1)?.len() as u32;
    let prims = sig(&c, FourCC::PSG1)?.len() as u32;
    Ok(MeshLayout::new(
        threads,
        max_vertices,
        max_primitives,
        outputs,
        prims,
    ))
}

/// The vertex shader that draws what the compute form of the mesh program
/// `mesh` wrote, for the pixel shader `ps` (both translations' containers).
pub fn mesh_pull_vs(mesh: &[u8], ps: Option<&[u8]>) -> Result<HostShader, ShaderError> {
    let unsupported = |what| ShaderError::Unsupported { offset: 0, what };
    let layout = mesh_layout(mesh)?;
    let c = Container::parse(mesh)?;
    let vertex_outputs = sig(&c, FourCC::OSG1)?;
    let prim_outputs = sig(&c, FourCC::PSG1)?;
    let vertex_ids = element_ids(&c, &vertex_outputs, false)?;
    let prim_ids = element_ids(&c, &prim_outputs, true)?;
    let ps_inputs = match ps {
        Some(ps) => sig(&Container::parse(ps)?, FourCC::ISG1)?,
        None => Vec::new(),
    };
    if vertex_outputs.iter().any(|e| e.row.is_none()) {
        return Err(unsupported("a mesh vertex output without a register"));
    }
    let Some(position) = vertex_outputs
        .iter()
        .position(|e| e.kind == 3 && e.comp == 9 && e.cols == 4)
    else {
        return Err(unsupported("a mesh program without a four-component position"));
    };

    // Outputs: (element, where in the block: vertex or primitive element n, and the
    // columns the block holds of it). The host checks the link of a vertex shader to the
    // pixel shader by register: every element the pixel shader reads comes from an output
    // of its name at its register, of its component type and with all its columns (vkd3d's
    // `vkd3d_validate_shader_io_signatures`). So the outputs are the pixel shader's
    // inputs as it declares them, each from the mesh element of its name (the position
    // and the clip and cull distances among them); the position and distances it does
    // not read follow them.
    let mut outputs: Vec<SigElement> = Vec::new();
    let mut sources: Vec<(bool, u32, u8)> = Vec::new();
    let find = |name: &str, index: u32| {
        let at = |list: &Vec<SigElement>| {
            list.iter().position(|e| e.name.eq_ignore_ascii_case(name) && e.index == index)
        };
        at(&vertex_outputs)
            .map(|n| (false, n))
            .or_else(|| at(&prim_outputs).map(|n| (true, n)))
    };
    for wanted in ps_inputs.iter().filter(|i| i.row.is_some()) {
        let Some((primitive, n)) = find(&wanted.name, wanted.index) else {
            // Values the rasterizer makes (primitive id, front face, sample index, ...).
            if wanted.kind == 0 {
                return Err(unsupported("a pixel input the mesh program does not write"));
            }
            continue;
        };
        let from = if primitive { &prim_outputs[n] } else { &vertex_outputs[n] };
        if primitive && matches!(from.kind, 10 | 30) {
            continue;
        }
        if primitive && from.kind != 0 {
            return Err(unsupported("a mesh primitive output of a system value"));
        }
        let mut e = wanted.clone();
        e.interp = match (primitive, e.kind, e.comp) {
            (true, _, _) => 1,
            (false, 3, _) => 4,
            (false, _, 9) => 2,
            _ => 1,
        };
        e.usage = (1 << e.cols) - 1;
        e.half = false;
        outputs.push(e);
        sources.push((primitive, n as u32, from.cols));
    }
    let mut next = outputs
        .iter()
        .filter_map(|o| o.row)
        .map(|r| r + 1)
        .max()
        .unwrap_or(0);
    for (n, e) in vertex_outputs.iter().enumerate() {
        let taken = outputs
            .iter()
            .any(|o| o.name.eq_ignore_ascii_case(&e.name) && o.index == e.index);
        if taken || !matches!(e.kind, 3 | 6 | 7) {
            continue;
        }
        let mut e = e.clone();
        e.interp = if e.kind == 3 { 4 } else { 2 };
        e.usage = (1 << e.cols) - 1;
        e.row = Some(next);
        e.col = 0;
        next += 1;
        sources.push((false, n as u32, e.cols));
        outputs.push(e);
    }

    let mut s = Shader::new(false);
    let vid_row = 0;
    s.inputs = vec![SigElement {
        name: "SV_VertexID".into(),
        index: 0,
        kind: 1,
        comp: 5,
        interp: 0,
        row: Some(vid_row),
        col: 0,
        cols: 1,
        usage: 1,
        half: false,
    }, SigElement {
        name: "SV_InstanceID".into(),
        index: 0,
        kind: 2,
        comp: 5,
        interp: 0,
        row: Some(vid_row + 1),
        col: 0,
        cols: 1,
        usage: 1,
        half: false,
    }];
    s.outputs = outputs;
    let b = s.entry;
    let i32t = s.t.i32;
    let k = |s: &mut Shader, v: u32| s.m.i32(v);

    let iu = s.m.undef(i32t);
    let args = [k(&mut s, 0), k(&mut s, 0), s.m.i8(0), iu];
    let vid = s.op(b, "loadInput.i32", Attr::ReadNone, i32t, 4, &args);
    // An instance a group: its primitive and the corner of it.
    let iu = s.m.undef(i32t);
    let args = [k(&mut s, 1), k(&mut s, 0), s.m.i8(0), iu];
    let group = s.op(b, "loadInput.i32", Attr::ReadNone, i32t, 4, &args);
    let three = k(&mut s, 3);
    let prim = s.m.bin(b, Bin::UDiv, vid, three);
    let prim3 = s.m.bin(b, Bin::Mul, prim, three);
    let corner = s.m.bin(b, Bin::Sub, vid, prim3);
    let bytes = k(&mut s, layout.group_bytes());
    let block = s.m.bin(b, Bin::Mul, group, bytes);
    // acontese-amdlegacy (LARP_MESH_PULL_MDI): o bloco da parte começa em StartVertexLocation
    // * 256 bytes depois do UAV do banco (op 256, SM 6.8; o dxil-spirv a lê como BaseVertex sem
    // olhar o modelo, opcodes_dxil_builtins.cpp:70). Assim um ExecuteIndirect(draw, n) desenha n
    // partes de um lote com o UAV na base do banco, cada registro com o seu deslocamento. O
    // SV_VertexID continua a partir de 0 (o dxil-spirv subtrai BaseVertex). Draws com
    // StartVertexLocation 0 (diretos, os do split de sempre) leem como antes. Só `1` liga (o
    // mesmo teste de `mesh_pull_mdi` no larp-gpu; o modo pso/serie1 vem de
    // LARP_MESH_PULL_MDI_MODO, que não muda este DXIL).
    let block = if std::env::var("LARP_MESH_PULL_MDI").is_ok_and(|v| v.trim() == "1") {
        let first = s.op(b, "startVertexLocation.i32", Attr::ReadNone, i32t, 256, &[]);
        let k8 = k(&mut s, 8);
        let first = s.m.bin(b, Bin::Shl, first, k8);
        s.m.bin(b, Bin::Add, block, first)
    } else {
        block
    };

    let h = s.root_uav_handle(SLOT_MESH_OUT);
    s.flags |= super::shader::flags::UAVS_EVERY_STAGE;
    let ret = s.m.named_struct("dx.types.ResRet.i32", vec![i32t; 5]);
    let load4 = |s: &mut Shader, at: V, mask: u8| -> V {
        let (iu, m, align) = (s.m.undef(i32t), s.m.i8(mask), s.m.i32(4));
        s.op(b, "rawBufferLoad.i32", Attr::ReadOnly, ret, 139, &[h, at, iu, m, align])
    };

    let k2 = k(&mut s, 2);
    let pidx = s.m.bin(b, Bin::Shl, prim, k2);
    let at = s.m.bin(b, Bin::Add, block, pidx);
    let word = load4(&mut s, at, 1);
    let word = s.m.extract(b, word, 0);
    let cull_bit = k(&mut s, MESH_CULLED);
    let cull = s.m.bin(b, Bin::And, word, cull_bit);
    let zero = k(&mut s, 0);
    let culled = s.m.cmp(b, pred::NE, cull, zero);
    // acontese-amdlegacy: a culled primitive (one the group did not emit, past its count, or
    // culled by the program) writes its corner away from the view and reads nothing more: the
    // waves of the slots past a group's count skip every vertex and primitive read.
    // Only with `LARP_MESH_PULL_EXIT=1`: measured slower (r66 16.3 fps without, r67 14.9 with).
    let far = s.m.f32(2.0f32.to_bits());
    let one = s.m.f32(1.0f32.to_bits());
    let wave_exit = std::env::var("LARP_MESH_PULL_WAVE_EXIT").is_ok_and(|v| v.trim() == "1");
    let exit_early = wave_exit || std::env::var("LARP_MESH_PULL_EXIT").is_ok_and(|v| v.trim() == "1");
    let (gone, live) = if exit_early { (s.m.new_block(), s.m.new_block()) } else { (b, b) };
    if exit_early {
        let cond = if wave_exit {
            s.flags |= super::shader::flags::WAVE_OPS;
            s.op(b, "waveAllTrue", Attr::NoUnwind, s.t.i1, 114, &[culled])
        } else {
            culled
        };
        s.m.terminate(b, Term::CondBr(cond, gone, live));
        let fz = s.m.f32(0);
        for id in 0..s.outputs.len() {
            let cols = s.outputs[id].cols;
            let float = s.outputs[id].comp == 9;
            for col in 0..cols {
                let is_position = sources.get(id).is_some_and(|&(primitive, n, _)| !primitive && n as usize == position);
                let v = match (float, is_position) {
                    (true, true) => if col == 3 { one } else { far },
                    (true, false) => fz,
                    (false, _) => zero,
                };
                let name = if float { "storeOutput.f32" } else { "storeOutput.i32" };
                let args = [k(&mut s, id as u32), k(&mut s, 0), s.m.i8(col), v];
                s.op(gone, name, Attr::NoUnwind, s.t.void, 5, &args);
            }
        }
        s.m.terminate(gone, Term::Ret);
    }
    let b = live;
    let load4 = |s: &mut Shader, at: V, mask: u8| -> V {
        let (iu, m, align) = (s.m.undef(i32t), s.m.i8(mask), s.m.i32(16));
        s.op(b, "rawBufferLoad.i32", Attr::ReadOnly, ret, 139, &[h, at, iu, m, align])
    };
    let ten = k(&mut s, 10);
    let shift = s.m.bin(b, Bin::Mul, corner, ten);
    let idx = s.m.bin(b, Bin::LShr, word, shift);
    let mask10 = k(&mut s, 0x3ff);
    let idx = s.m.bin(b, Bin::And, idx, mask10);
    // An index past the block's vertices reads vertex 0.
    let nv = k(&mut s, layout.vertices.max(1));
    let inside = s.m.cmp(b, pred::IULT, idx, nv);
    let idx = s.m.select(b, inside, idx, zero);

    let vstride = k(&mut s, layout.vertex_stride());
    let vplace = s.m.bin(b, Bin::Mul, idx, vstride);
    let voff = k(&mut s, layout.vertex_offset());
    let vbase = s.m.bin(b, Bin::Add, block, voff);
    let vbase = s.m.bin(b, Bin::Add, vbase, vplace);
    let pstride = k(&mut s, layout.primitive_stride());
    let pplace = s.m.bin(b, Bin::Mul, prim, pstride);
    let poff = k(&mut s, layout.primitive_offset());
    let pbase = s.m.bin(b, Bin::Add, block, poff);
    let pbase = s.m.bin(b, Bin::Add, pbase, pplace);

    for (id, &(primitive, n, held)) in sources.iter().enumerate() {
        let base = if primitive { pbase } else { vbase };
        let held_at = if primitive { prim_ids[n as usize] } else { vertex_ids[n as usize] };
        let fixed = k(&mut s, held_at * 16);
        let at = s.m.bin(b, Bin::Add, base, fixed);
        let cols = s.outputs[id].cols;
        let float = s.outputs[id].comp == 9;
        let read = cols.min(held).max(1);
        let r = load4(&mut s, at, ((1u16 << read) - 1) as u8);
        for col in 0..cols {
            // Columns the mesh program does not write: zero.
            let bits = if col < read { s.m.extract(b, r, u32::from(col)) } else { zero };
            let mut v = if float {
                s.m.cast(b, super::bitcode::Cast::Bitcast, bits, s.t.f32)
            } else {
                bits
            };
            if !primitive && n as usize == position {
                let away = if col == 3 { one } else { far };
                v = s.m.select(b, culled, away, v);
            }
            let name = if float {
                "storeOutput.f32"
            } else {
                "storeOutput.i32"
            };
            let args = [k(&mut s, id as u32), k(&mut s, 0), s.m.i8(col), v];
            s.op(b, name, Attr::NoUnwind, s.t.void, 5, &args);
        }
    }
    s.m.terminate(b, Term::Ret);
    let root_uavs = s.root_uavs.iter().map(|r| r.0).collect();
    Ok(HostShader {
        stage: HwStage::Vs,
        dxil: s.finish(),
        user_data: Vec::new(),
        samplers: Vec::new(),
        static_samplers: Vec::new(),
        root_cbvs: Vec::new(),
        root_srvs: Vec::new(),
        root_uavs,
        root_indexed_views: Vec::new(),
        half_views: Vec::new(),
        half_accesses: 0,
        constant_reads: Vec::new(),
        slot_views: Vec::new(),
        lds_meetings: [0; 2],
    })
}

/// Whether the vertex shader `vs` links with the pixel shader `ps` as vkd3d-proton
/// checks it (`vkd3d_validate_shader_io_signatures`): each pixel input with a register
/// has an output of its name at that register, of its component type and with its
/// columns. The first that does not, as text.
pub fn link_check(vs: &[u8], ps: &[u8]) -> Result<(), String> {
    let outs = sig(&Container::parse(vs).map_err(|e| e.to_string())?, FourCC::OSG1).map_err(|e| e.to_string())?;
    let ins = sig(&Container::parse(ps).map_err(|e| e.to_string())?, FourCC::ISG1).map_err(|e| e.to_string())?;
    let mask = |e: &SigElement| ((1u16 << e.cols) - 1) << e.col;
    for i in ins.iter().filter(|i| i.row.is_some()) {
        let Some(o) = outs.iter().find(|o| o.name.eq_ignore_ascii_case(&i.name) && o.index == i.index) else {
            if i.kind == 0 {
                return Err(format!("no output for {}{}", i.name, i.index));
            }
            continue;
        };
        if o.row != i.row || o.comp != i.comp || mask(i) & !mask(o) != 0 {
            return Err(format!(
                "{}{}: in row {:?} col {} cols {} comp {}, out row {:?} col {} cols {} comp {}",
                i.name, i.index, i.row, i.col, i.cols, i.comp, o.row, o.col, o.cols, o.comp
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::container::{Psv, build, psv, signature};
    use super::*;

    fn element(name: &str, index: u32, kind: u8, row: u32, col: u8, cols: u8) -> SigElement {
        SigElement {
            name: name.into(),
            index,
            kind,
            comp: 9,
            interp: 2,
            row: Some(row),
            col,
            cols,
            usage: (1 << cols) - 1,
            half: false,
        }
    }

    /// Two elements of one register, the second column's element first by id (the map's
    /// terrain): each is found at its id, whatever the signature part's order.
    #[test]
    fn elements_of_one_register_are_found_by_id() {
        let outputs = [
            element("SV_Position", 0, 3, 0, 0, 4),
            element("COLOR", 1, 0, 1, 3, 1),
            element("TEXCOORD", 0, 0, 1, 0, 3),
        ];
        let state = psv(&Psv {
            stage: 13,
            flag: false,
            inputs: &[],
            outputs: &outputs,
            prims: &[],
            mesh: None,
            geometry: None,
            bindings: &[],
            threads: [128, 1, 1],
            wave_size: None,
        });
        let part = signature(&outputs, false);
        let bytes = build(&[(b"OSG1", &part[..]), (b"PSV0", &state[..])]);
        let c = Container::parse(&bytes).expect("a container");
        let listed = sig(&c, FourCC::OSG1).expect("a signature");
        let names: Vec<&str> = listed.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["SV_Position", "TEXCOORD", "COLOR"]);
        assert_eq!(element_ids(&c, &listed, false), Ok(vec![0, 2, 1]));
    }
}
