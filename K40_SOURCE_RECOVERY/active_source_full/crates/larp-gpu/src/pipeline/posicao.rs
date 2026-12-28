//! Caminho experimental de posição. Sem certificado válido, só o caminho convencional.
use larp_shader::emit::{self, HostShader};
use std::sync::OnceLock;

const CERT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/posicao.bin"));
pub(crate) const BYTES: u64 = 128 * 3 * 4;
pub(crate) const ESPACO: u64 = 16 * 1024 * 1024;

/// Configuração runtime do buffer de índices (`LARP_MESH_IB`): `(bancos, bytes_por_banco)`.
/// Formatos: `"16"`, `"32"`, `"64"`, `"128"`, `"2x16"`, `"2x32"` (padrão: 1 banco de 16 MiB).
pub(crate) fn ib_config() -> (usize, u64) {
    static CFG: OnceLock<(usize, u64)> = OnceLock::new();
    *CFG.get_or_init(|| {
        let raw = std::env::var("LARP_MESH_IB").unwrap_or_default();
        let s = raw.trim().to_ascii_lowercase();
        let cfg = match s.as_str() {
            "32" | "1x32" => (1, 32 * 1024 * 1024),
            "64" | "1x64" => (1, 64 * 1024 * 1024),
            "128" | "1x128" => (1, 128 * 1024 * 1024),
            "2x16" => (2, 16 * 1024 * 1024),
            "2x32" => (2, 32 * 1024 * 1024),
            "4x16" => (4, 16 * 1024 * 1024),
            "4x32" => (4, 32 * 1024 * 1024),
            "2x64" => (2, 64 * 1024 * 1024),
            "3x64" => (3, 64 * 1024 * 1024),
            "4x64" => (4, 64 * 1024 * 1024),
            "8x16" => (8, 16 * 1024 * 1024),
            "8x32" => (8, 32 * 1024 * 1024),
            _ => (1, ESPACO),
        };
        tracing::info!(
            banks = cfg.0,
            bank_mb = cfg.1 >> 20,
            total_mb = (cfg.0 as u64 * cfg.1) >> 20,
            "piloto de posição: buffer de índices (LARP_MESH_IB)"
        );
        cfg
    })
}

pub(crate) fn modo() -> u8 {
    static MODO: OnceLock<u8> = OnceLock::new();
    *MODO.get_or_init(|| match std::env::var("LARP_MESH_VS").as_deref().map(str::trim) {
        Ok("2") => 2,
        Ok("1") if !CERT.is_empty() => 1,
        _ => 0,
    })
}

#[allow(dead_code)]
pub(crate) fn ativo() -> bool {
    modo() != 0
}

pub(crate) fn cache(dir: std::path::PathBuf) -> std::path::PathBuf {
    if modo() == 1 {
        dir.join("posicao-v1")
    } else {
        dir.join("piloto-controle-v1")
    }
}

pub(super) struct Par {
    pub(super) vs: HostShader,
    pub(super) cs: HostShader,
}

fn confere(f: &[u8], dados: &[u8]) -> bool {
    f == blake3::hash(dados).as_bytes()
}

pub(super) fn traduzir(dados: &[u8], antigo: &HostShader) -> Option<Par> {
    let m = modo();
    if m == 0 {
        return None;
    }
    let (vs, cs) = if m == 2 {
        (
            emit::piloto_malha_completa(dados, true).ok()?,
            emit::piloto_malha_completa(dados, false).ok()?,
        )
    } else {
        let chave = blake3::hash(dados);
        let item = CERT
            .chunks_exact(96)
            .find(|c| &c[..32] == chave.as_bytes())?;
        let vs = emit::piloto_posicao(dados, true).ok()?;
        let cs = emit::piloto_posicao(dados, false).ok()?;
        if !confere(&item[32..64], &vs.dxil) || !confere(&item[64..], &cs.dxil) {
            tracing::warn!("piloto de posição: tradução diferente do controle, mantendo leitura");
            return None;
        }
        (vs, cs)
    };
    let cabe = |h: &HostShader| {
        h.user_data.iter().all(|x| antigo.user_data.contains(x))
            && h.root_cbvs.iter().all(|x| antigo.root_cbvs.contains(x))
            && h.root_srvs.iter().all(|x| antigo.root_srvs.contains(x))
            && h.samplers == antigo.samplers
    };
    if !cabe(&vs)
        || !cabe(&cs)
        || !vs.root_uavs.is_empty()
        || cs.root_uavs != antigo.root_uavs
        || !cs.root_uavs.contains(&emit::SLOT_MESH_OUT)
    {
        return None;
    }
    Some(Par { vs, cs })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn piloto_certificado() {
        if !CERT.is_empty() {
            assert_eq!(CERT.len(), 42 * 96);
            assert_eq!(
                CERT.chunks_exact(96)
                    .map(|c| &c[..32])
                    .collect::<std::collections::HashSet<_>>()
                    .len(),
                42
            );
        }
        let f = blake3::hash(b"controle");
        assert!(confere(f.as_bytes(), b"controle"));
        assert!(!confere(f.as_bytes(), b"outro"));
    }
    #[test]
    #[ignore = "requer o corpus privado local, usa somente CPU"]
    fn piloto_corpus() {
        emit::set_host_amd(true);
        emit::set_host_min_wave(64);
        emit::set_host_max_wave(64);
        emit::set_host_inline_rt(false);
        emit::set_view_heap_limit(999_999);
        emit::set_view_title_limit(1_000_000 - 2 - (1 << 17) - (1 << 18));
        let mut entradas = 0;
        let mut pares = 0;
        for item in std::fs::read_dir(std::env::var_os("PILOTO_CORPUS").unwrap()).unwrap() {
            let p = item.unwrap().path();
            if !p.to_string_lossy().ends_with(".mesh.cdxil") {
                continue;
            }
            entradas += 1;
            let bytes = std::fs::read(p).unwrap();
            let old = emit::translate_mesh_as_compute(&bytes).unwrap();
            if traduzir(&bytes, &old).is_some() {
                pares += 1;
                let mut diferente = bytes;
                diferente.push(0);
                assert!(traduzir(&diferente, &old).is_none());
            }
        }
        assert_eq!((entradas, pares), (263, 42));
    }
    #[test]
    #[ignore = "requer o corpus privado local, valida DXIL com dxil.dll"]
    fn piloto_completo_corpus() {
        use std::collections::BTreeMap;
        emit::set_host_amd(true);
        emit::set_host_min_wave(64);
        emit::set_host_max_wave(64);
        emit::set_host_inline_rt(false);
        emit::set_view_heap_limit(999_999);
        emit::set_view_title_limit(1_000_000 - 2 - (1 << 17) - (1 << 18));
        let dll = emit::validator::Validator::default_path();
        let mut val = emit::validator::Validator::load(dll.as_deref()).expect("dxil.dll");
        let mut total = 0usize;
        let mut ok_pairs = 0usize;
        let mut dxil_fail = 0usize;
        let mut first_dxil_err: Option<String> = None;
        let mut old_err = 0usize;
        let mut cabe_fail = 0usize;
        let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
        for item in std::fs::read_dir(std::env::var_os("PILOTO_CORPUS").unwrap()).unwrap() {
            let p = item.unwrap().path();
            if !p.to_string_lossy().ends_with(".mesh.cdxil") {
                continue;
            }
            total += 1;
            let bytes = std::fs::read(&p).unwrap();
            let Ok(old) = emit::translate_mesh_as_compute(&bytes) else {
                old_err += 1;
                continue;
            };
            let vs = match emit::piloto_malha_completa(&bytes, true) {
                Ok(v) => v,
                Err(e) => {
                    let s = e.to_string();
                    let short = s.split(": ").last().unwrap_or(&s).to_owned();
                    *reasons.entry(format!("vs: {short}")).or_default() += 1;
                    continue;
                }
            };
            let cs = match emit::piloto_malha_completa(&bytes, false) {
                Ok(c) => c,
                Err(e) => {
                    let s = e.to_string();
                    let short = s.split(": ").last().unwrap_or(&s).to_owned();
                    *reasons.entry(format!("cs: {short}")).or_default() += 1;
                    continue;
                }
            };
            let cabe = |h: &HostShader| {
                h.user_data.iter().all(|x| old.user_data.contains(x))
                    && h.root_cbvs.iter().all(|x| old.root_cbvs.contains(x))
                    && h.root_srvs.iter().all(|x| old.root_srvs.contains(x))
                    && h.samplers == old.samplers
            };
            if !cabe(&vs)
                || !cabe(&cs)
                || !vs.root_uavs.is_empty()
                || cs.root_uavs != old.root_uavs
                || !cs.root_uavs.contains(&emit::SLOT_MESH_OUT)
            {
                cabe_fail += 1;
                continue;
            }
            let mut vs_dxil = vs.dxil.clone();
            let mut cs_dxil = cs.dxil.clone();
            match (val.validate(&mut vs_dxil), val.validate(&mut cs_dxil)) {
                (Ok(()), Ok(())) => ok_pairs += 1,
                (Err(e), _) | (_, Err(e)) => {
                    dxil_fail += 1;
                    if first_dxil_err.is_none() {
                        first_dxil_err = Some(format!("{}: {e}", p.file_name().unwrap().to_string_lossy()));
                    }
                }
            }
        }
        println!("piloto_completo_corpus: total={total} ok_pairs={ok_pairs} dxil_fail={dxil_fail} old_err={old_err} cabe_fail={cabe_fail}");
        if let Some(err) = first_dxil_err {
            println!("  first_dxil_err: {err}");
        }
        for (r, n) in &reasons {
            println!("  reason {n:4}x {r}");
        }
        assert_eq!(dxil_fail, 0);
        assert!(ok_pairs >= 50, "poucos pares aceitos: {ok_pairs}");
    }
    #[test]
    fn piloto_grupos() {
        assert_eq!(BYTES, 1536);
        for base in [0u32, 704, 65535] {
            for g in 0..704 {
                for t in 0..128 {
                    let v = ((base + g) << 7) + t;
                    assert_eq!((v >> 7, v & 127), (base + g, t));
                    assert!(u64::from(g) * BYTES + u64::from(t) * 12 + 12 <= ESPACO);
                }
            }
        }
    }
}
