//! acontese-amdlegacy, só para medir: chaves trocadas com o jogo aberto (`LARP_NOITE_CTL=<arquivo>`,
//! uma linha com palavras `m=<máscara>` (`LARP_MESH_SOFT`) e `s=<máscara>` (`LARP_ASYNC_PASS`);
//! sem a palavra vale a variável).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

static M: AtomicU32 = AtomicU32::new(0);
/// Os trechos para a fila de computação (`s=`); `u32::MAX`: não disse.
static S: AtomicU32 = AtomicU32::new(u32::MAX);

/// Partes da névoa adiantada desligadas para comparar a imagem (`f=`): 1 sem a água na
/// profundidade, 2 sem o brilho refeito, 4 sem adiantar (a marcha ao lado, no lugar do jogo),
/// 8 a água na profundidade também sem adiantar (não deve mudar nada), 16 sem conferir a memória
/// que as texturas do jogo dividem.
static F: AtomicU32 = AtomicU32::new(0);

pub(crate) fn fog(bit: u32) -> bool {
    F.load(Relaxed) & bit != 0
}

/// Os trechos pedidos ao vivo, se foram ([`crate::beside`]).
pub(crate) fn stretches() -> Option<u32> {
    let s = S.load(Relaxed);
    (s != u32::MAX).then_some(s)
}

/// `LARP_MESH_SOFT` (máscara), as esperas dos lotes de geometria indexada: 1 só o que o lote
/// usa (os índices que o compute escreveu), em vez de passar o buffer pelo estado comum, que
/// espera os pixels e limpa os caches duas vezes por lote; 2 também na do primeiro lote da lista.
pub(crate) fn mesh() -> u32 {
    static UMA: OnceLock<()> = OnceLock::new();
    UMA.get_or_init(|| {
        let m = std::env::var("LARP_MESH_SOFT").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        M.store(m, Relaxed);
        let ctl = std::env::var_os("LARP_NOITE_CTL").filter(|v| !v.is_empty());
        tracing::info!(m, live = ctl.is_some(), "mesh emulation: the indexed batches' own waits (LARP_MESH_SOFT)");
        if let Some(ctl) = ctl {
            let _ = std::thread::Builder::new().name("larp-ctl".into()).spawn(move || {
                loop {
                    let texto = std::fs::read_to_string(&ctl).unwrap_or_default();
                    if let Some(m) = palavra(&texto, "m=") {
                        if M.swap(m, Relaxed) != m {
                            tracing::info!(m, "LARP_NOITE_CTL");
                        }
                    }
                    if let Some(s) = palavra(&texto, "s=") {
                        if S.swap(s, Relaxed) != s {
                            tracing::info!(s, "LARP_NOITE_CTL");
                        }
                    }
                    let f = palavra(&texto, "f=").unwrap_or(0);
                    if F.swap(f, Relaxed) != f {
                        tracing::info!(f, "LARP_NOITE_CTL");
                    }
                    std::thread::sleep(std::time::Duration::from_millis(200));
                }
            });
        }
    });
    M.load(Relaxed)
}

fn palavra(t: &str, nome: &str) -> Option<u32> {
    t.split_whitespace().find_map(|p| p.strip_prefix(nome)?.parse().ok())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_palavra_m_entre_outras() {
        assert_eq!(super::palavra("a=40 b=904 m=3 s=7\n", "m="), Some(3));
        assert_eq!(super::palavra("a=40 b=904 m=3 s=7\n", "s="), Some(7));
        assert_eq!(super::palavra("a=40 b=904", "m="), None);
    }
}
