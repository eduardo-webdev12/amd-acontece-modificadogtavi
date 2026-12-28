# Proposta de reconstrução K.40 — somente evidência, sem fonte substituída

## Resultado

A árvore executada pelo binário K.40 ainda não foi recuperada. Esta proposta preserva a cópia completa da fonte ativa em `active_source_full` e registra os candidatos conhecidos; não declara nenhum dos três arquivos de shader como K.40 exato.

## Arquivos em questão

| Arquivo | Fonte ativa | Cópia candidata conhecida | Diferença e confiança |
|---|---|---|---|
| `by_hash.rs` | `CD3B7CD48F2A4CF6CE1EC8EAD337EDDC874CEC6D0581F5FEFFAA66C4E15A6144` | `src-baseline`: `F0875A38E8BE24B2AE5DBEC65F90D3A7EB3D965D69D3CBF2D932075BD6AF1F8C`; v0.4.1 ZIP: `9F213C77099CC540DC78C8E7E5194A06C50C4F516344B4715938EB3A55591018` | Divergente; não é substituto. v0.4.0/v0.5.0 também têm hashes distintos. |
| `emit/mod.rs` | `F0E499F12C92E62F033A5F34FAFC8A8043B9AC59471101AB4B5F39BA710E0192` | `src-baseline`: `C7F4A3BB88F36E09F633983F642B0B5E0C4DE1BBEFC975042273F9C6AF5AB52D`; v0.4.1 ZIP: `714BBA38B5B1C35E52D7C94CD13CA6418D4E88398AB2732178B3938EA2A13106` | Baseline difere em uma linha que reexporta `estimate_alone`; ainda não prova identidade com K.40. |
| `lower.rs` | `050D6AA5D18A01A1FE062ADD37781982996719610D8550B129E6A6955F28976B` | `src-baseline`: `F86BE8F7A8116128B487E19232DB99253BCC2F926B8CE3014C1CF9B77044A125`; v0.4.1 ZIP: `843095491747D772D2995260CD23C67DBD144A305215BCF58211C2E2B4A6B8A4` | Divergente; além do ALONE, contém diferenças de lowering/group split. |
| `ambient.rs` | `9292136603FA0BE7562456B5FC9EE7270949C0B6566AF880D2CCC20BC96E8FA1` | `out/k395_backup/src/ambient.rs`, mesma hash | K.40 exato, confiança alta; a fórmula de noite aprovada está preservada. |

## Reconstrução segura proposta

1. Obter a árvore ou snapshot usado para produzir o binário K.40, ou um commit/patch chain verificável do mesmo ponto.
2. Conferir os três arquivos acima byte a byte contra esse artefato e registrar hashes/tamanhos.
3. Reaplicar somente patches K.39/K.40 cuja origem e ordem possam ser comprovadas. A mudança de iluminação noturna em `ambient.rs` deve permanecer exatamente como no snapshot aprovado.
4. Manter esta cópia em área separada, validar módulos/imports/API e comparar as mudanças com o binário K.40 antes de declarar build readiness.
5. Só então criar um checkpoint da árvore candidata. Não copiar a proposta para a fonte ativa.

## Bloqueios conhecidos

- O checkout da fonte ativa não tem `.git`; não há histórico/reflog local que associe os três arquivos ao binário K.40.
- O repositório histórico disponível é K.32; não foi encontrado objeto K.40 comprovável.
- Os artefatos `target/release/larp.exe` examinados são da tentativa ALONE (`A78FC0BF...`), não o binário K.40 instalado.
- A varredura dos ZIPs encontrados não localizou entradas com hashes iguais aos três arquivos ativos ou a hashes K.40 conhecidos.

**Veredito da proposta:** não construir uma árvore compilável a partir de versões parecidas. Aguardam-se os fontes/patches que correspondam à K.40.
