//! Compiles D3D12 Memory Allocator and the layer's two C functions over it (`d3d12ma/`), for
//! `src/texheap.rs`. Only a Windows target has D3D12.

fn main() {
    // Sem certificado local, a variante indexada permanece indisponível.
    println!("cargo:rerun-if-env-changed=POSICAO_CERTIFICADO");
    let mut dados = Vec::new();
    if let Some(p) = std::env::var_os("POSICAO_CERTIFICADO") {
        let p = std::path::PathBuf::from(p);
        println!("cargo:rerun-if-changed={}", p.display());
        dados = std::fs::read(p).expect("ler certificado local");
        assert_eq!(dados.len(), 42 * 96);
    }
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("posicao.bin"), dados).unwrap();
    println!("cargo:rerun-if-changed=d3d12ma");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .include("d3d12ma")
        .file("d3d12ma/D3D12MemAlloc.cpp")
        .file("d3d12ma/shim.cpp")
        .warnings(false)
        .compile("larp_d3d12ma");
}
