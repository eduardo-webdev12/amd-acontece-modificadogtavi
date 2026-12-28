# Patches gráficos do motor

Os patches foram extraídos de alterações da edição Acontese AMD Legacy sobre LarpCity AMD 1.2.4, revisão `1c9c236d3119fd7aef3443554e457739243f0692`. Os avisos de copyright e a licença GPL-3.0-or-later da base se aplicam aos trechos derivados. [Procedência](../../PROVENANCE.md)

| Patch | Conteúdo |
|---|---|
| `01-render-e-fsr.patch` | Correção do alinhamento horizontal na escala do render e mudanças no RCAS do FSR para HDR. |
| `02-componentes-graficos.patch` | Fontes de viés de mip, preparação de vertex pull para mesh shaders, adaptação de wave32 e composição do HUD na geração de quadros. |

Para conferir a aplicação, execute `git apply --check` com o caminho do patch a partir da base indicada. O segundo patch documenta componentes de uma integração maior. A verificação de aplicação cobre os trechos do diff. A compilação e os testes descritos no README usaram a árvore completa local da edição AMD Legacy.
