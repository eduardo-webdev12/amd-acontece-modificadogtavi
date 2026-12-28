# K.39.5 — Etapa 1: `LARP_AMBIENT_ALONE` (Isolado, sem `ROUGH`)

- **Data:** 2026-12-27
- **Binário testado:** `larp.exe` `22.979.072 B`, SHA-256 `A78FC0BF3AB6EA614F233106D0E262936850195C27C33BCD3B911CB80A37E0AA`
- **Config:** `1664x936`, `DittoSR Balanced`, `FG OFF`, `exposure=0.0`, `LARP_AMBIENT=0.30`, `LARP_AMBIENT_ALONE=1.15` (sem `LARP_AMBIENT_ROUGH`)
- **Log salvo:** `out/k395_stage1_alone/play_alone.log`
- **Confirmação de ativação:**
  - `stand-in for the indirect light: alone, the title's own not computed (LARP_AMBIENT_ALONE)`
  - `shader_cache_hits=0 shader_cache_misses=8724` (cache recompilado com nova chave `rules_for` tag `13`)

## Comparativo A/B (`1664×936`, `DittoSR Balanced`, `FG OFF`)

| Métrica | K.39 Batch 256 (`play_b_batch_256.log`) | Stage 1 ALONE (`play_alone.log`) | Oficial 0.5.0 (`play_050_test.log`) |
|---|---:|---:|---:|
| Média sessão (todas janelas >1000 draws) | 14,62 fps / 71,14 ms (13 win, 5.740 draws) | 12,94 fps / 79,14 ms (32 win, 6.193 draws) | 14,36 fps / 70,90 ms (53 win, 5.116 draws) |
| Faixa comparável (~2.750–5.970 draws) | 12,8–16,5 fps (média 14,5) | 13,4–15,9 fps (média 14,7) | 13,0–17,1 fps |
| CPU `prep` (faixa comparável) | 9,2–12,9 ms | 7,2–12,3 ms | 8,0–19,4 ms |
| GPU `timed` (faixa comparável) | 10,9–13,9 ms | 10,5–18,2 ms | 12,3–31,4 ms |
| Indirect executions | 615–690 (média 557,7) | 605–762 (média 652,8) | 440–735 (média 591,5) |
| P95 (faixa comparável) | 65,7–94,7 ms | 65,3–83,0 ms | 63,3–88,0 ms |
| VRAM dedicada | 6.693–6.748 MB | 6.880–6.969 MB | 6.949–6.951 MB |
| RAM compartilhada | 997–1.015 MB | 1.122–1.148 MB | 1.311 MB |
| Visual (água à noite) | OK | **REGRESSÃO: textura preta piscando só de noite** | OK (com `ROUGH` + `LARP_AMBIENT=0.8`) |

## Causa provável da textura preta piscando só à noite
1. `ALONE` sem `ROUGH` deixou `DIFFUSE` zerado em `CS_ScreenProbes_TemporalResolve_ReflectiveCaustics` (`0x34fb51b8a0312e82`, `[176, 184]`) e `CS_FinalGather_*` (`[112, 120]`), mas manteve os `11` `CS_ScreenProbes_*` ativos.
2. Em `keep()`, `share.x = 1.0 - share.x / max(dot(max(radiance[p], 0.0), LUMA), 1e-6);` oscila entre `0` e `1` quadro a quadro à noite quando `radiance[p]` é próximo de zero.
3. `LARP_AMBIENT=0.30` foi mantido (na 0.5.0 oficial é `0.8`) junto com `min(0.06, 0.5 * dot(mean, LUMA))`.

## Veredito
- **REJEITADO como alteração isolada.**
- **Rollback executado:** `larp.exe` restaurado para K.40 (`9A54F9D8DB34A923801E57FE66BF997C5009AFE83616401865C1FD734619782B`) e `rx580_env.txt` restaurado para `7BCCB60926691B5AD77623EFA6B1292B31ED4D21386BD753143DF76853805651` (sem `LARP_AMBIENT_ALONE`).
- *Nota:* a redução de indirects da 0.5.0 (`440–479`) não veio de `ALONE` isolado — os candidatos reais são `LARP_AMBIENT_ROUGH` (que pula os 11 `PROBES`) e `LARP_MESH_BATCH_FORM` (Fast Geometry Path em `draw.rs`).
