# Acontese AMD Legacy 0.4.0 para Windows

**O Acontese é gratuito, e sempre vai ser.** Se alguém vendeu para você, foi golpe. A página oficial é https://git.gtahub.st/baianoleek2/acontese-amd-legacy

## Como abrir

Use o atalho, ou abra `AconteseAMDLegacy.exe` na pasta em que instalou, e clique em **Jogar**. Nenhum arquivo do jogo foi alterado.

O lançador não é assinado, então o Windows pode mostrar o aviso do SmartScreen. O idioma fica no canto de baixo da barra lateral. Para pôr ou tirar o mod menu, use Configurações > Mods e avançado. No Windows ele só aparece com o jogo em janela (Alt+Enter).

**A primeira abertura é lenta.** Os shaders são preparados na sua placa. Quem vem da 0.3.0 passa por isso mais uma vez.

## Modos de gráfico

| Modo | Imagem interna | Para quê |
|---|---|---|
| Desempenho | 976×544 | Mais FPS. Só a correção da água |
| **Balanceado** | 1120×624 | O recomendado, com todas as correções de imagem |
| Qualidade | 1280×720 | Mais nítido, menos FPS |
| Ultra qualidade | 1488×832 | **Não recomendado.** Só para desenvolvimento |

A saída é sempre 1920×1080, com limite de 30 FPS. Na RX 580 2048SP de 8 GB de referência, a 0.3.0 fez cerca de 15 FPS na cidade e na praia com o driver da AMD. O pacote foi calibrado só nessa placa.

## Página Correções

- **Memória da placa (8 GB).** Libera para o processador toda a memória da placa. Muda três valores do driver no registro, pede administrador e um reinício, e tem botão de desfazer. Leia os riscos na tela antes de aceitar. O lançador só oferece se a sua placa e a sua placa-mãe servirem.
- **Driver RADV (experimental).** Usa o driver livre do Linux só no processo do jogo. Só aparece liberado na placa e no driver que testamos.

## Se o jogo cair

- Salve com frequência e feche outros programas abertos.
- Deixe a **geração de quadros desligada**. Ela vem assim.
- Depois de uma queda, reinicie o PC antes de abrir o jogo de novo.
- Opcional: `AconteseAMDLegacy\aumentar_tdr_10s.reg` aumenta para 10 s o tempo que o Windows espera a placa responder. Execute como administrador e reinicie. `restaurar_tdr_padrao.reg` desfaz.

## Onde ficam as coisas

Tudo do lançador fica em `AconteseAMDLegacy`: saves e configurações em `data`, shaders em `cache`, registros em `logs`. O jogo, os saves e as configurações ficam quando você desinstala.

**Para trazer saves de outro port,** use a página Saves: ela procura no computador ou abre uma pasta ou um `.zip`. Também há dois saves prontos. Os que já estavam no lugar vão para um backup.

**Para desinstalar,** use Configurações > Mods e avançado > Desinstalar, ou Aplicativos instalados no Windows. Se você fez a correção de memória, desfaça antes na página Correções.

As camadas do OBS e do RivaTuner ficam desligadas no processo do jogo. No OBS, use Captura de Tela ou Captura de Janela.

## Código-fonte e licenças

O lançador e o motor são GPL-3.0-or-later. Os códigos-fonte completos estão nos anexos da mesma versão, em https://git.gtahub.st/baianoleek2/acontese-amd-legacy/releases. Créditos em `AconteseAMDLegacy/PROVENANCE.md` e licenças em `AconteseAMDLegacy/licencas`.

## English

**Acontese is free, and always will be.** If someone sold it to you, it was a scam.

Use the shortcut, or open `AconteseAMDLegacy.exe` where you installed it, and press **Play**. Pick your language at the bottom of the sidebar. The first start is slow because shaders are prepared on your card. To uninstall, undo the memory fix on the Fixes page if you applied it, then use Settings > Mods and advanced > Uninstall or Installed apps in Windows. The game, your saves and your settings stay.
