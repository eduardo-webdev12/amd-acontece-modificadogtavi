# Comparação Controlada — K.39 vs Oficial `0.5.0` (Windows / RX 580 2048SP)

**Hardware:** AMD Radeon RX 580 2048SP 8 GB, Ryzen 5 4600G, 16 GB RAM, Windows 11 Pro.  
**Configuração de teste:** `1664×936`, `DittoSR Balanced`, `FG OFF`, `exposure=0.0`, `LARP_MESH_IB=2x64`, `LARP_MESH_BATCH=256`, `LARP_DESCRIPTOR_STRIPES=1`, `LARP_MESH_PULL_MDI=0`, `reflection_quality=low`, `water_lighting_quality=low`, `water_reflection_ssr=off`.

## 1. Verificação oficial da release `0.5.0`
- `Instalar-AconteseAMDLegacy-0.5.0.exe` (`95.723.608 B`): `a348fa11cc9b85409acbf6345974f9f009631d040fb44f7835c4445e9137620f` (**MATCH**)
- `acontese-amd-legacy-v0.5.0-fontes.zip` (`13.985.707 B`): `ceb762fc75ca059d530a4d1d238ff8c834f22ac91cb514da538e7556298a3255` (**MATCH**)
- **Classificação:** **A** — todas as 15 DLLs/componentes (VKD3D, DXGI, FSR, DittoSR, RADV) e todos os **257 arquivos `shader-replace\`** são byte-a-byte idênticos entre K.39 e `0.5.0`. Somente `engine\amd\larp.exe` (`23.235.072 B`, `D9BF75D0...`) foi substituído.

## 2. Tabela A/B (`K.39 | 0.5.0 | DIFERENÇA`)

| Métrica | K.39 (`play_b_batch_256`) | `0.5.0` (`play_050_test`) | Diferença (`0.5.0` vs K.39) |
|---|---:|---:|---|
| **FPS nativo (FG OFF)** | `12,8 – 16,5` | **`13,0 – 16,7`** | `+0,2 fps` (empate prático) |
| **Frametime** | `60,4 – 78,3 ms` | **`59,9 – 77,2 ms`** | `-0,5 a -1,1 ms` |
| **P50** | `61,2 – 76,4 ms` | **`59,9 – 77,2 ms`** | `-1,3 ms` no pico |
| **P95** | `65,7 – 94,7 ms` | **`63,3 – 82,5 ms`** | **`-2,4 a -12,2 ms`** |
| **P99** | `66,8 – 99,6 ms` | **`64,1 – 84,1 ms`** | **`-2,7 a -15,5 ms`** |
| **CPU `preparing`** | `9,2 – 12,9 ms` | **`8,0 – 11,7 ms`** | **`-1,2 ms`** |
| **GPU timed** | `10,9 – 13,9 ms` | `23,0 – 29,5 ms` | *(mais passes instrumentados na 0.5.0)* |
| **Draws / frame** | `2.359 – 7.128` | **`1.922 – 4.320`** | Menos draws |
| **Execuções indiretas** | `615 – 690` | **`440 – 479`** | **`-175 a -211`** (`ALONE` + `ROUGH`) |
| **Barreiras (`COMMON`)** | `982–1.226` (`52–55`) | **`904–1.016` (`54–61`)** | `-78 a -210` totais |
| **VRAM dedicada** | **`6.693 – 6.925 MB`** | `6.949 – 6.951 MB` | `+25 a +256 MB` |
| **RAM compartilhada** | **`993 – 1.015 MB`** | `1.311 MB` | **`+296 a +318 MB`** *(sem `LARP_MESH_BANKS=2`)* |
| **Iluminação noturna / postes** | Escuro / chapado | **Muito boa** *(confirmado pelo usuário)* | **Grande ganho visual** |

## 3. Comparação de recursos
- **Exclusivos da K.39 (ausentes na `0.5.0`):** `LARP_MESH_BANKS=2`, `VICTORY_WIDE_WAKE`, `LARP_MVFG_ANTI_TRAIL`, `LARP_FG_AUTO_OFF_IN_VEHICLE`, `LARP_LOD_SCALE_MIN`, e F10 **`Agua: Corrigir piscando`** / **`Limpar historico (Reset)`**.
- **Novos na `0.5.0` (ausentes na K.39):** `LARP_AMBIENT_ALONE=1.15`, `LARP_AMBIENT_ROUGH=1`, **correção noturna** (`min(ambient_floor, 0.5 * dot(mean, LUMA))` + `LARP_AMBIENT_FLOOR_ROOM`), `LARP_MESH_SOFT=1`, `LARP_LATE_WATER=1`, fix da TV piscando, memória de luz interna e fix out-of-bounds VRAM.

## 4. Veredito: **MERGE SELETIVO**
- Em FPS médio puro, o empate é praticamente total (`+0,2 fps`), mas a **`0.5.0` venceu claramente em P95/P99 (`-12 a -15 ms`), `indirect` (`-175 a -211`) e sobretudo na iluminação noturna/postes**, enquanto a **K.39 venceu em RAM compartilhada (`-300 MB` via `LARP_MESH_BANKS=2`) e nos controles exclusivos do F10/FG**.
- **Plano recomendado:** restaurar nossa **K.39** como base principal (`RESTORE_K39.ps1`) e fazer **merge seletivo apenas da correção noturna/postes** (`ambient.rs:1484`: `min(ambient_floor, 0.5 * dot(mean, LUMA))` — só altera a noite, zero efeito de dia e na água) **após confirmação explícita**, já que `ambient.rs` faz parte dos 12 arquivos protegidos da água.

## 5. Backup e rollback
- **Backup completo K.39 (748 arquivos hashed):** `C:\Users\Admin\Desktop\Acontese_Fase_K2\Acontese_K39_BACKUP_PRE_050\`
- **Script de restauração:** `C:\Users\Admin\Desktop\Acontese_Fase_K2\Acontese_K39_BACKUP_PRE_050\RESTORE_K39.ps1`
- **Backup específico da água:** `C:\Users\Admin\Desktop\Acontese_Fase_K2\out\water_fix_k34_backup\` (`12/12` intactos).
