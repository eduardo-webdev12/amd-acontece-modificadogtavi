# Procedência dos componentes incluídos (v0.4.0)

- **Motor (`engine\amd\larp.exe`)**: compilado do código-fonte em `acontese-amd-legacy-v0.4.0-fontes.zip`.
- **vkd3d-proton (`d3d12.dll`, `d3d12core.dll`)**: compilação local da v3.2 com o patch RX 580 incluído nesta pasta. O código-fonte correspondente está em `vkd3d-proton-3.2-rx580-v0.4.0-fontes-correspondentes.zip`. É a mesma compilação da v0.3.0. Com o RADV, o lançador troca três bytes do `d3d12core.dll`, listados em `launcher/src/vkd3d.rs`. O `d3d12core.dll` traz dentro o dxil-spirv, de Hans-Kristian Arntzen para a Valve, e o que ele usa (MIT): avisos em `dxil-spirv-LICENSES.txt`.
- **DXVK (`dxgi.dll`)**: cópia registrada como 2.6.2, com a licença zlib desta pasta.
- **AMD FidelityFX / FSR** (`engine\amd\fsr`): DLLs da AMD sem alteração. Licença em `FidelityFX-LICENSE.txt`.
- **DirectX 12 Agility SDK 1.620.2** (`engine\amd\D3D12`): DLLs da Microsoft sem alteração. Termos em `AgilitySDK-LICENSE.txt`.
- **DittoSR 0.7.1** (`engine\amd\dittosr`), de Vancete: sem alteração. Licença MIT e avisos de terceiros na própria pasta.
- **Runtime Visual C++ x64 14.44** (`msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll`): redistribuível da Microsoft, usado pelo motor. O lançador não precisa dele. [Termos](https://learn.microsoft.com/visualstudio/releases/2022/redistribution)
- **RADV para Windows** (`engine\amd\radv`, só no pacote para Windows): Mesa com o backend de Lukas Lipp e um porte nosso para a RX 580. Não é uma versão oficial do Mesa. Avisos em `Mesa-RADV-LICENSES.txt`; patches no ZIP de fontes, em `third_party/mesa-radv-windows`.
- **Fontes do lançador para Linux**: Noto Sans, Barlow (SIL OFL 1.1) e Material Symbols (Apache-2.0), embutidas no executável. Licenças em `fontes-linux`.
- **Bibliotecas em Rust** do lançador e do motor: lista e avisos em `CRATES-LICENSES.txt`.
- **AMD D3D12 Memory Allocator e NVIDIA Image Scaling**, dentro do motor: MIT. Avisos em `D3D12MA-LICENSE.txt`, `D3D12MA-NOTICES.txt` e `NVIDIA-Image-Scaling-LICENSE.txt`.

Os substitutos gráficos em `engine\amd\shader-replace` são compilados das fontes HLSL do motor. Nenhum arquivo do jogo acompanha o pacote.
