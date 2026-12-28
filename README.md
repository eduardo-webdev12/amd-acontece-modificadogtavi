# Acontese AMD Legacy — Edição Modificada RX 580 (K.40.1)

Evolução personalizada do **Acontese AMD Legacy** para Windows 10/11 x64 (`D3D12 → VKD3D-Proton → Vulkan`), construída a partir de testes comparativos e backports seletivos para extrair o máximo de fluidez, menor input lag e qualidade visual na **AMD Radeon RX 580 2048SP (8 GB)** com **Ryzen 5 4600G** e **16 GB RAM**.

---

## Histórico Completo de Investigação e Testes

### 1. Integração de Referências e Motores Testados
- **Acontese AMD Legacy (v0.4.0 / v0.4.1 / v0.5.0):** base principal do launcher, telemetria, cache `dstorage`, menu F10 e correções Polaris.
- **LARP (`larp.exe`):** motor gráfico principal, mantido e evoluído até a build **K.40.1** (sem retornar ao motor original sem otimizações).
- **Vodka Legacy & Old Wolf:** analisados e aproveitados para referências de estabilidade, perfis de memória, frame pacing e ajustes de renderização em GPUs AMD.
- **Sixmoon / Forks da comunidade:** investigados para backport seletivo de otimizações de CPU/GPU compatíveis com arquitetura Polaris (Wave64, sem mesh shaders nativos).

### 2. Correção Definitiva da Água (Protegida)
- Corrigidos os artefatos de água vermelha, piscadas e falhas de reflexão/refração em diferentes horários.
- Os **12 arquivos críticos da água** foram isolados e protegidos contra regressões nas fases seguintes.

### 3. Evolução de Iluminação Noturna e Interiores (`K.40` → `K.40.1`)
- **Backport seletivo da 0.5.0 (`K.40`):** incorporada em `ambient.rs` a melhoria noturna (`float low = min(ambient_floor, 0.5 * dot(mean, LUMA));`), recuperando a iluminação do céu noturno e postes sem perder as otimizações da K.39.
- **Correção de interiores (`K.40.1`):** implementado `LARP_AMBIENT_FLOOR_ROOM=0.06` com detecção de ambiente interno (`stencil & 8u`), mantendo `exposure=0.0` para evitar estouro de brilho em camas, janelas e paredes.

### 4. Testes A/B de GPU e Geometria na RX 580
- **Aprovados e ativos (`rx580_env.txt`):**
  - `VICTORY_WIDE_WAKE` ativo
  - `LARP_DESCRIPTOR_STRIPES=1`
  - `LARP_MESH_BANKS=2`
  - `LARP_MESH_IB=2x64`
  - `LARP_MESH_BATCH=256` (validado em teste A/B contra 128)
  - `LARP_MESH_SOFT=0`
- **Testados e rejeitados (mantidos desativados):**
  - `LARP_MESH_PULL_MDI=1`: rejeitado após teste A/B causar corrupção de texturas/geometria e queda de FPS.
  - `LARP_AMBIENT_ALONE`: suspenso após provocar piscadas de textura preta na água exclusivamente à noite.

### 5. Fluidez, Frame Generation e Menor Input Lag
- **Resolução e reconstrução:** `1664x936` com `DittoSR Performance` (`scaling_mode=5/6`) e `texture_detail=2 levels down` (`card_budget=8192`).
- **Frame Generation:** `FSR 2x` validado durante gameplay e direção, sem os rastros/artefatos anteriores.
- **Redução de Input Lag:** `antilag2=on` e `reflex=on` ativos na configuração final.
- **Sincronização F10:** controles do launcher sincronizados com o menu rápido F10 dentro do jogo.

---

## Hardware de Referência
- **GPU:** AMD Radeon RX 580 2048SP 8 GB (Polaris / GCN, Wave64)
- **CPU:** AMD Ryzen 5 4600G (6 núcleos / 12 threads)
- **RAM:** 16 GB
- **Sistema:** Windows 11 Pro x64

## Licença e Créditos
Software livre sob **GPL-3.0-or-later**, baseado no **Acontese AMD Legacy**, utilizando **LARP** (`larp.exe`), **Victory**, **vkd3d-proton** (`LGPL-2.1-or-later`), **Mesa / RADV** (`MIT`) e contribuições/referências da comunidade (**Old Wolf**, **Vodka Legacy** e testadores).
