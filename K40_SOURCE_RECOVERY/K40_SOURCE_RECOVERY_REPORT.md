# K.40.0-R — Relatório de recuperação da fonte

Data: 2026-12-27  
Escopo: leitura, cópia de segurança e auditoria. Não houve compilação, instalação, alteração de configuração, port ou gameplay.

## Veredito

**K40_SOURCE_NOT_RECOVERABLE_YET** — `ambient.rs` foi recuperado exatamente. Não foi comprovada uma cópia K.40 exata ou patch reversível completo para `by_hash.rs`, `emit/mod.rs` e `lower.rs`. A fonte ativa não foi substituída.

## Backup independente

Área criada: `K40_SOURCE_RECOVERY/` dentro de `AconteseAMDLegacy`.

- `active_source_full/`: cópia integral da árvore ativa, 7.418 arquivos; contagem igual à origem no momento da cópia.
- `evidence/`: cópias do binário K.40, launcher, configurações, manifesto de água, relatórios anteriores, logs A/B e candidatos de arquivos em ZIP.
- `evidence/RECOVERY_BACKUP_SHA256.csv`: inventário SHA-256 do backup e evidências. O próprio CSV é excluído de sua lista para evitar auto-hash.
- `RECONSTRUCTION_PROPOSAL/RECONSTRUCTION_PLAN.md`: plano isolado e bloqueios; não contém uma árvore falsa apresentada como K.40.

Binário K.40 verificado: 22.946.816 bytes, SHA-256 `9A54F9D8DB34A923801E57FE66BF997C5009AFE83616401865C1FD734619782B`.  
`rx580_env.txt`: SHA-256 `7BCCB60926691B5AD77623EFA6B1292B31ED4D21386BD753143DF76853805651`; SOFT e MDI não estão habilitados no arquivo persistente.

## Resultado por arquivo

| Arquivo | Resultado | Origem/conclusão |
|---|---|---|
| `ambient.rs` | **Recuperado exato** — `9292136603FA0BE7562456B5FC9EE7270949C0B6566AF880D2CCC20BC96E8FA1` (63.939 B) | `out/k395_backup/src/ambient.rs`; coincide com a entrada intencional do manifesto K.40. Preserva `float low = min(ambient_floor, 0.5 * dot(mean, LUMA));`. |
| `by_hash.rs` | **Não recuperado** — ativo `CD3B7CD48F2A4CF6CE1EC8EAD337EDDC874CEC6D0581F5FEFFAA66C4E15A6144` (33.479 B) | Nenhum snapshot exato encontrado nos caminhos/ZIPs auditados; os candidatos v0.4.0, v0.4.1, baseline e v0.5.0 têm hashes diferentes. |
| `emit/mod.rs` | **Não recuperado** — ativo `F0E499F12C92E62F033A5F34FAFC8A8043B9AC59471101AB4B5F39BA710E0192` (80.112 B) | `src-baseline` difere apenas na linha que reexporta `estimate_alone`, mas baseline não tem proveniência K.40 comprovada; sem restauração especulativa. |
| `lower.rs` | **Não recuperado** — ativo `050D6AA5D18A01A1FE062ADD37781982996719610D8550B129E6A6955F28976B` (781.633 B) | Deltas incluem ALONE e mudanças independentes no lowering/divisão de grupos. A base disponível não permite separar com prova todos os patches K.39/K.40. |
| `draw.rs` | K.40 protegido exato — `1B1317585EBC1B5E1D45077EB5CD66FB168F60C3B8B8BB987383A40FB7DD0E5D` | Hash intacto. Nenhum port Fast Geometry foi feito. |

## Busca de origens

Foram examinados os backups `out` K.39/K.40, `src-baseline`, a árvore ativa, snapshots/manifestos, diretórios de build, repositório histórico e arquivos ZIP localizados em Acontese_Fase_K2, acontese-041-src, Downloads e anexos Codex. A varredura leu 60 ZIPs e achou nove entradas pertinentes, todas versões conhecidas v0.4.0/v0.4.1/v0.5.0; nenhuma corresponde aos hashes ativos ou prova uma fonte K.40.

O checkout ativo não é Git. O repositório histórico disponível termina em K.32, sem objeto/branch/tag K.40 comprovado. Os executáveis encontrados em `target/release` pertencem à tentativa ALONE (`A78FC0BF3AB6EA614F233106D0E262936850195C27C33BCD3B911CB80A37E0AA`), não ao K.40 instalado. Assim, não existe confirmação de que esses diretórios sejam os fontes usados para compilar o binário K.40.

## Auditoria das mudanças ALONE e ROUGH

- `by_hash.rs`: o delta ALONE identificável contém a tabela `DIFFUSE` com três programas e dwords omitidos, `estimate_alone()` lendo `LARP_AMBIENT`/`LARP_AMBIENT_ALONE`, seleção gated por `estimate_alone() > 0`, estado de lowering `unstored` e teste de unicidade da tabela. O arquivo também tem mudanças sem relação com ALONE, por exemplo `LARP_SPLIT_GROUPS` e `LARP_LOOP_MOST`; não é seguro substituir o arquivo inteiro pelo baseline.
- `emit/mod.rs`: o delta observado em relação ao `src-baseline` é o reexport `estimate_alone`; isso identifica a mudança, mas não transforma o baseline em snapshot K.40.
- `lower.rs`: os blocos ALONE identificáveis fazem propagação de destino omitido (`unstored`) por fontes `Phi`/`Select` e retornam cedo em `image_store` quando o destino é omitido. O arquivo também contém mudanças de divisão/lowering de waves; revertê-lo inteiro apagaria alterações não ALONE.
- `ambient.rs`: a cópia pré-restauração salva no checkpoint mostra `#ifdef ALONE` em `keep` (ajuste de `share.x`) e `raise` (early-out e gravação/escalonamento da luz estimada, incluindo dados temporais). A cópia K.40 restaurada não contém esses blocos. Sua expressão noturna aprovada está preservada.
- `ROUGH`: não foi encontrada alteração atribuível a `LARP_AMBIENT_ROUGH` nesses quatro arquivos da fonte ativa. O experimento histórico foi ALONE isolado; não há patch ROUGH a remover nesta árvore restaurada.

Essas identificações são por diferenças e trechos nomeados, não uma reconstrução byte a byte dos três shaders.

## Integridade da água

Manifesto original `out/k40_night_merge_backup/SHA256_MANIFEST_K40.txt`, SHA-256 `77156EB6C85FCACA3CBF76EE7A278F00A4D792D5ECC828015DAE084418613F15`. Recalculei hash e tamanho de cada linha contra o arquivo atual: **12/12 MATCH**, zero ausentes e zero divergências. Isso inclui `ambient.rs` K.40 intencional, `draw.rs`, os shaders/arquivos específicos e os cinco arquivos de controle instalados. O manifesto original foi preservado no checkpoint e na nova área.

## Build readiness e próximo passo

**Build readiness: NÃO APROVADO.** Faltam a origem exata de três arquivos centrais, a cadeia de patches K.39/K.40 que os produziu, e a confirmação de correspondência da árvore com o binário K.40. Imports, módulos e APIs não foram validados contra uma fonte comprovadamente coerente. Não foram executados testes nem build.

Próximo passo tecnicamente seguro: localizar a pasta/backup de build usada para gerar o K.40 ou um patch/commit completo com hashes verificáveis. Até lá, preservar o checkpoint e não compilar. O Fast Geometry continua fora deste trabalho; `Wait::MeshBoth` não existe na K.40 e nenhum gate foi portado.


## Catálogo de candidatos e datas

As datas abaixo são os `LastWriteTime` observados nos arquivos/entradas ZIP; são metadados auxiliares, não prova de origem. Nenhum candidato abaixo é K.40 exato.

| Candidato | Data observada | Bytes | SHA-256 | Versão provável / confiança |
|---|---|---:|---|---|
| `src-baseline/engine/.../by_hash.rs` | 2026-12-25 13:54:30 -03 | 29.844 | `F0875A38E8BE24B2AE5DBEC65F90D3A7EB3D965D69D3CBF2D932075BD6AF1F8C` | Baseline histórico, provavelmente até K.32; confiança alta quanto ao hash/origem, baixa como K.40. |
| `src-baseline/engine/.../mod.rs` | 2026-12-25 13:54:30 -03 | 81.807 | `C7F4A3BB88F36E09F633983F642B0B5E0C4DE1BBEFC975042273F9C6AF5AB52D` | Baseline histórico; não provado K.40. |
| `src-baseline/engine/.../lower.rs` | 2026-12-25 13:54:30 -03 | 788.232 | `F86BE8F7A8116128B487E19232DB99253BCC2F926B8CE3014C1CF9B77044A125` | Baseline histórico; não provado K.40. |
| `acontese-amd-legacy-v0.4.0-fontes.zip` → `by_hash.rs` | entrada 2026-12-23 10:35:12 -03; ZIP 2026-12-25 13:48:12 -03 | 29.194 | `569E8501EF26594EE82ADC65915533A1FC8505CFFCC87517473AE37920CEC862` | Oficial v0.4.0; alta confiança na versão, inadequado para restaurar K.40. |
| mesmo ZIP → `lower.rs` | entrada 2026-12-23 10:35:12 -03 | 771.070 | `4EC71A65F0D24887BF87CF42EDE785BD173ACF900D796D08F603866DA612ED48` | Oficial v0.4.0; não K.40. |
| mesmo ZIP → `mod.rs` | entrada 2026-12-23 10:35:12 -03 | 80.096 | `714BBA38B5B1C35E52D7C94CD13CA6418D4E88398AB2732178B3938EA2A13106` | Oficial v0.4.0; não K.40. |
| `acontese-amd-legacy-v0.4.1-fontes.zip` → `by_hash.rs` | entrada 2026-12-24 09:10:52 -03; ZIP 2026-12-26 21:19:22 -03 | 31.147 | `9F213C77099CC540DC78C8E7E5194A06C50C4F516344B4715938EB3A55591018` | Oficial v0.4.1; alta confiança na versão, hash diferente de K.40. |
| mesmo ZIP → `lower.rs` | entrada 2026-12-24 09:10:52 -03 | 781.012 | `843095491747D772D2995260CD23C67DBD144A305215BCF58211C2E2B4A6B8A4` | Oficial v0.4.1; não K.40. |
| mesmo ZIP → `mod.rs` | entrada 2026-12-24 09:10:52 -03 | 80.096 | `714BBA38B5B1C35E52D7C94CD13CA6418D4E88398AB2732178B3938EA2A13106` | Oficial v0.4.1; não K.40. |
| `acontese-amd-legacy-v0.5.0-fontes.zip` → `by_hash.rs` | entrada 2026-12-27 03:16:00 -03; ZIP 2026-12-27 10:37:12 -03 | 34.799 | `1A16C6682C81B7EEC00ED128BCF0BD44612AD154C583C1CCDD19FCBD814C4C64` | Oficial v0.5.0; alta confiança na versão, não usar como K.40. |
| mesmo ZIP → `lower.rs` | entrada 2026-12-27 03:16:00 -03 | 782.441 | `9A4BE374BC03DE2353E92074FC725A07D9BA38024D3B3E154D3773F67E0CE015` | Oficial v0.5.0; não K.40. |
| mesmo ZIP → `mod.rs` | entrada 2026-12-27 03:16:00 -03 | 80.378 | `B2E227BA77FD47C439BFF45EC16324752F957A740B20A75851329A22CDD6AB0F` | Oficial v0.5.0; não K.40. |

Os caminhos completos dos ZIPs e hashes de cada entrada também estão em `evidence/ZIP_SOURCE_CANDIDATES.csv`. A origem ativa K.40 (sem `.git`) e o checkout histórico K.32 foram registrados separadamente; não há branch, tag, commit ou objeto K.40 comprovado.
