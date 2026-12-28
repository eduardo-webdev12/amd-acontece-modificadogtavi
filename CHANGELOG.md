# Histórico de alterações

## 0.4.0

### Lançador

- **Instalador** para Windows e Linux, no lugar do ZIP. Acha o jogo, pergunta o idioma, o modo de gráfico e se você quer o mod menu, e põe tudo na pasta do jogo. Se o jogo estiver num disco do Windows aberto pelo Linux, ou numa pasta sem permissão de gravar, instala numa pasta do usuário e só lê o jogo. Atualiza por cima da 0.3.0 sem mexer em saves nem configurações.
- **Desinstalar** em Configurações > Mods e avançado, e em Aplicativos instalados no Windows. O jogo, os saves e as configurações ficam.
- **Linux.** O mesmo lançador, com janela própria em Wayland e X11. Prepara o jogo com um clique: baixa o Proton, o umu-launcher e o compilador de shaders da Microsoft dos endereços oficiais, confere o SHA-256 de cada um e guarda tudo em `~/.local/share/AconteseAMDLegacy`. O jogo entra no contêiner só para leitura. Não pede senha de administrador.
- **Página Saves**, na barra lateral. Mostra as suas partidas, com a data e quanto do jogo está feito, e traz as de outro port: procura no computador (larp, VIctory, vodka, Darner, LMScenova e versões antigas do Acontese), numa pasta ou num `.zip`. Os saves que já estavam no lugar vão para um backup, e dá para voltar a eles na mesma página. As datas são mantidas. Um save sozinho entra com os ajustes do jogo que já estavam ali.
- **Saves prontos:** um no começo da história, com o Jason em casa logo depois do prólogo, e um com 70% do jogo feito, que circula na comunidade.
- **Aviso na primeira abertura** de cada versão: o Acontese é gratuito, e quem vende não é da nossa equipe. Fica também em Configurações > Sobre.
- **Migrar os saves** agora troca a pasta inteira. Antes, copiava por cima, e o motor apagava o save trazido quando o que já estava ali tinha um número de versão maior.
- **Preparar shaders** agora prepara também os gráficos que o jogo desenha. O jogo cria mais de 80 mil pipelines e não diz quais usa, então uma instalação nova só preparava os de cálculo e travava ao desenhar cada coisa pela primeira vez. O pacote traz a lista dos que vimos em uso (`pipelines_do_jogo.txt`, só identificadores). O aviso "Shaders não compilados" some quando a preparação termina e volta se o driver mudar.
- **Performance Center:** FPS, memória e uso da placa saem do registro do motor. Antes, ele esperava um arquivo que o motor não grava.
- **Imagens de fundo** de volta no lançador, e agora também no instalador. A arte do jogo entra no rodízio, lida da cópia de quem joga.
- **Quatro modos de gráfico:** Desempenho, Balanceado (o padrão), Qualidade e Ultra qualidade, este marcado como não recomendado. Os perfis da 0.3.0 migram sozinhos. Trocar de modo não refaz o cache de shaders.
- **Sete idiomas:** português, inglês, espanhol, francês, russo, árabe (com a tela espelhada) e turco. O idioma escolhido vale também para o menu F10.
- **Página Correções, no Windows.** Verifica se o processador enxerga os 8 GB da placa e, se for o caso, oferece a correção com os riscos explicados, aceite e botão de desfazer. Só para as placas `6FDF` (testada) e `67DF` (não testada).
- **Driver RADV experimental no Windows**, usado só pelo processo do jogo. Liberado apenas para a placa e a versão de driver testadas. Depois de uma queda do sistema, o lançador volta sozinho ao driver da AMD.
- **Página Compatibilidade, no Linux:** mostra o que falta no sistema, com o comando da sua distribuição.
- **Mod menu:** desligado por padrão. O INDIANO MOD pode ser posto na instalação ou depois, em Configurações > Mods e avançado, e tirado ali mesmo. O motor não confunde mais a janela de um mod com a do jogo, que ficava toda branca.
- As opções que só servem para NVIDIA não aparecem mais em outras placas.

### Motor

- Água sem os espigões verdes (`LARP_COHERENT_VIEWS=0`).
- Os dois shaders da luz da água voltaram a funcionar na RX 580: eles exigiam ondas de 32 e a placa só tem de 64.
- Reflexo da pintura dos carros sem manchas claras (`LARP_OPAQUE_STATS=1`).
- Luz ambiente própria dentro de cômodos (`LARP_AMBIENT_ROOM`).
- Árvores e palmeiras nítidas de mais longe (`LARP_LOD_SCALE=0.28`).
- Segunda área de sombra opcional.
- Árabe no menu F10, com letras ligadas e texto da direita para a esquerda.

### Ao atualizar da 0.3.0

- A primeira partida prepara os shaders de novo, uma vez só, por causa da correção da água.

### Limitações conhecidas

- Travamentos intermitentes do driver da AMD no Windows, sem causa encontrada.
- Com o RADV no Windows, a memória compartilhada cresce ao longo da sessão. A causa está em estudo.
- No Windows, o mod menu só aparece com o jogo em janela, não em tela cheia (Alt+Enter alterna).
- O vidro da frente do aquário aparece rosado.
- Carros muito distantes usam modelos simples.

## 0.3.0

### Motor

- Shaders mais leves na RX 580: nova forma de tradução (`LARP_LEGACY_FORM=4`) que tira proteções desnecessárias de multiplicação. Medida na cidade em 1080p, baixou o quadro em cerca de 3,4 ms. Os shaders de água mantêm a proteção completa.
- Malha por vertex shader com buffer de índices (`LARP_MESH_VS=2`, `LARP_MESH_IB`, `LARP_MESH_BATCH`) no lugar de parte do trabalho em compute.
- Controle de passes por fase (`LARP_PHASE_RATE`), nível 6 de reflexos (`LARP_RT_SKIP_DEAD=6`) e preparo de pipelines a frio com limite de espera.
- vkd3d-proton recompilado com leitura opcional de estatísticas de shader da AMD, desligada por padrão.

### Lançador

- Perfil **RX 580 Qualidade (1080p)**, agora o padrão: 1920×1080, DittoSR Balanced, streaming de 3000 MB. Substitui o "Onda 2" de 720p, que migra sozinho. O "Onda 3" passa a se chamar **RX 580 Desempenho (720p)**.
- O ZIP pode ser extraído na pasta do jogo: o lançador acha o jogo e o motor e dispensa o assistente.
- Motor, saves, cache e logs ficam na subpasta `AconteseAMDLegacy`, sem se misturar com a pasta `data` do jogo. A pasta pode mudar de lugar depois do primeiro uso.
- Ao atualizar da 0.2.0, os saves continuam onde estavam e o cache de shaders recomeça, para não reaproveitar shaders do motor anterior.
- Aviso ao abrir quando a pasta não permite gravação.
- Executável de início direto em Configurações > Atalhos.
- "Preparar shaders" usa o mesmo ambiente e as mesmas opções do botão Jogar. Antes, o cache feito ali podia não servir para o jogo.
- O lançador não depende mais das DLLs do Visual C++.

### Limitações conhecidas

- Travamentos intermitentes do driver na placa de referência, sem causa encontrada.
- Em algumas sessões aparecem defeitos na superfície da água.
- O perfil de 720p não foi remedido com este motor.

## 0.2.0

### Motor e estabilidade

- Chaves de ambiente estritamente de log (`VKD3D_LOG_FILE`, `VKD3D_DEBUG`) passaram a ser ignoradas na identidade do manifesto de pipelines aquecidos (`warm-manifest-v1.bin`), evitando recompilação fria ao alternar pastas de log entre sessões.
- Melhorias de estabilidade sob captura de tela (OBS) e ajuste de barreiras opcionais para reduzir picos de quadro e quedas de driver na RX 580.

### Lançador

- Dois perfis RX 580 destravados e selecionáveis na tela inicial e no assistente:
  - **Onda 3 RX 580 Desempenho** (`rx580_o3_desempenho`): 1280×720, DittoSR em Ultra Desempenho e barreira otimizada, priorizando estabilidade e maior FPS (~17,7–18,2 FPS na cidade e na praia na instalação de referência).
  - **Onda 2 RX 580 Qualidade** (`rx580_o2_qualidade`): 1280×720, DittoSR em Desempenho, priorizando nitidez e detalhes visuais (~16,1–16,9 FPS na instalação de referência).
- Migração automática de configurações novas ou marcadas com o perfil `rx580` anterior para **Onda 3 RX 580 Desempenho**.

## 0.1.0

### Compatibilidade gráfica

- Ajuste no cálculo da resolução interna que corrige a tela branca observada no caso de largura em meia escala e altura alinhada de forma diferente.
- Compatibilidade de operações wave32 em hosts wave64 e componentes para converter mesh shaders em compute e vertex shaders.
- RCAS para nitidez do FSR, com tratamento da faixa HDR e de valores não finitos.
- Componentes de viés de textura e composição do HUD no MVFG. Ajustes experimentais ainda dependem de validação separada.

### Lançador

- Perfil RX 580 com 1280×720, FSR em Desempenho e geração de quadros desligada.
- Gráficos e configurações F10 preservados. Retirados o gerenciador de mods, o carregamento automático de mods e a ponte de controle de treinadores.
- Executável e atalhos com o nome Acontese AMD Legacy. A configuração antiga continua disponível após salvar no novo TOML.
- Identificação da instalação do título pelo manifesto local. Os arquivos de arte e o ícone herdado não são necessários ao build.
- Atualizador automático e instalação de pacotes pelo aplicativo permanecem desativados.
