# Configuração e migração do lançador

O executável é `AconteseAMDLegacy.exe` no Windows e `AconteseAMDLegacy-linux` no Linux. O motor, a calibração e os dados ficam na subpasta `AconteseAMDLegacy`, ao lado dele:

| Caminho | Conteúdo |
|---|---|
| `AconteseAMDLegacy.toml` (`AconteseAMDLegacy-linux.toml` no Linux) | Configuração do lançador |
| `engine/amd` | Motor e dependências gráficas |
| `engine/amd/mods` | Mods em DLL ou ASI, carregados só com a chave **Mod menu** ligada |
| `data` | Saves e configurações do jogo |
| `cache` (e `cache-radv`, com o RADV no Windows) | Shaders preparados na sua placa |
| `logs` | Registros da última partida |
| `saves_prontos` | Os saves que vêm com o lançador |
| `fundos` | Opcional: imagens PNG ou JPG suas, que entram no rodízio do fundo do lançador |

**Trazer saves de outra instalação:** na página Saves, use **Procurar neste computador** ou escolha a pasta da outra instalação, a de dados dela, a dos saves ou um `.zip`. Se houver mais de um lugar com saves ali dentro, o lançador usa o mais novo e pergunta antes. Os saves que já estavam no lugar vão para `data/<título>_backup_<número>`, que aparece em **Backups** com o botão **Restaurar este**.

Um save sozinho (a pasta com os arquivos `0`, `1` e `manifest`) também serve: o lançador monta a estrutura que o motor espera e mantém os ajustes do jogo que já estavam ali. Os saves prontos ficam em `saves_prontos`. Não servem o `0` sem os outros dois, `.rar`, `.7z` e saves tirados direto do console.

No Linux, se o jogo estiver num disco do Windows ou numa pasta sem permissão de escrita, o programa fica em `~/.local/share/AconteseAMDLegacy/app`, e o jogo é só lido. No Windows, sem permissão de escrita, fica em `%LOCALAPPDATA%\Programs\AconteseAMDLegacy`. A pasta também pode ser escolhida na instalação.

Se o executável estiver na pasta do jogo, o lançador a seleciona e dispensa o assistente. Os perfis das versões anteriores migram sozinhos: `rx580`, "Onda 2" e **RX 580 Qualidade (1080p)** viram **Balanceado**, e **RX 580 Desempenho (720p)** vira **Desempenho**. Um TOML marcado como **Personalizado** mantém os ajustes manuais. Da 0.2.0 para trás, os saves continuam no lugar em que estavam; o `rx580_env.txt`, o `controls.ini` e a pasta `fundos` antigos não são herdados.

O idioma escolhido na barra lateral vale para o lançador e para o menu F10. O do motor também pode ser mudado sozinho em Configurações > Aparência. O idioma do jogo em si é o da instalação.

O lançador usa o arquivo `MicrosoftGame.Config` da instalação selecionada para identificar o executável e as configurações do título.

`rx580_env.txt` é opcional. Use uma atribuição `CHAVE=valor` por linha, com `#` para comentários. O leitor aceita as famílias `LARP_`, `VKD3D_` e `DXVK_`, além de `DISABLE_VULKAN_OBS_CAPTURE` e `DISABLE_RTSS_LAYER`, que desligam as camadas do OBS e do RivaTuner no processo do jogo. As correções de imagem dos modos entram depois dele. O arquivo também limita o jogo a 30 FPS (`LARP_FRAME_CAP=30`): para passar disso, mude essa linha além da taxa de quadros do lançador.

A consulta às Releases e a instalação pelo atualizador continuam desativadas.

## Linha de comando

| Opção | O que faz |
|---|---|
| `--play` | Abre o jogo direto |
| `--instalar <pasta do jogo>` (no instalador) | Instala sem telas. Aceita `--destino <pasta>`, `--idioma <código>`, `--modo <desempenho, balanceado, qualidade ou ultra>`, `--mod-menu` e `--sem-atalhos` |
| `--desinstalar` | Pergunta e remove. Com `--sem-perguntar`, remove direto |
| `--simular` | Mostra o comando e o ambiente, sem abrir o jogo |
| `--testar-vulkan <arquivo>` | Testa o driver Vulkan escrevendo e lendo 64 MB na placa |
| `--diagnosticar-correcao <arquivo>` (Windows) | Grava o que o lançador viu sobre a memória da placa. Não muda nada |
| `--testar-proton <arquivo>` (Linux) | Prepara o Proton e roda um comando do motor, sem abrir o jogo |
