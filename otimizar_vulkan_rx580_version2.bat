@echo off
REM ========================================================================
REM  Acontese AMD Legacy (RX 580 2048SP / Polaris) - Otimizador Vulkan v5.3
REM  BY: @_EUFROST
REM  Objetivo: Integrar correcao de luz/agua (wave64), diagnosticar/mitigar
REM            estouro em interiores e sair dos ~4.6 FPS (overhead de diag).
REM
REM  Novidades v5.3 (auditoria forense vulkan_v5_5 + correcao_luz_agua_rx580):
REM    1. LOGO INICIAL: 5 segundos exatos (timeout seguro + fallback ping)
REM       com assinatura obrigatoria "BY: @_EUFROST".
REM    2. CORRECAO LUZ/AGUA: nativa na nova versao do .exe (sem instalacao).
REM       Restauracao de backups antigos continua em [1] - [2] ou agua-restaurar.
REM    3. CORRECAO DO DIAGNOSTICO DE ~4.6 FPS:
REM       - Logs comprovaram: v5-5 (4.6 FPS / 218.7 ms / GPU 47% / prep 90.2 ms)
REM         rodou com LARP_CARD_TIMES=1 + VKD3D_DEBUG=warn + DXVK_LOG_LEVEL=warn
REM         gerando 12.578 fixmes GetClockCalibration e 2.48 MB de vkd3d.log!
REM       - Apenas 23 min antes, ANTES rodou a 14.1 FPS / 70.9 ms / GPU 98%!
REM       - Perfis [1]-[3] mantem CARD_TIMES=0 e VKD3D_DEBUG=none; [4]/[5]
REM         exibem aviso claro de queda de FPS.
REM       - Corrigido bug de ordem: snapshot ANTES agora salva rx580_env.txt
REM         e settings.ini ANTES de aplicar o novo perfil.
REM    4. TOGGLE ANTI-ESTOURO DE INTERIORES ([4] no menu, independente/reversivel):
REM       - Controla LARP_AMBIENT, LARP_AMBIENT_FLOOR, LARP_AMBIENT_MOST,
REM         LARP_FSR_RCAS e reflection_probe_view_distance sem mexer em patches
REM         experimentais. Niveis 1, 2 e 3; o 3 perde FPS.
REM    5. VALIDACOES, LOG E RELATORIO:
REM       - Log persistente em logs_otimizador\operacoes.log.
REM       - Checagem de larp.exe fechado em TODAS as opcoes que alteram arquivos.
REM       - Dry-run (menu [1] - [1] ou arg "dryrun"/"auditar") sem alterar arquivos do jogo.
REM       - :relatorio checa os hashes da agua (shader replaced / DNT) no play.log
REM         e usa CultureInfo::InvariantCulture (sem misturar virgula e ponto).
REM       - [6] Configuracoes/Testes em etapas; separa Preset Seguro v5.3 vs Visual Pesado v5.2 e recomenda
REM         DittoSR Balanced (evita forcar volumetrics high / ssr on sem aviso).
REM
REM  NAO altera chaves de shader/malha (preserva o cache de shaders!):
REM    LARP_LEGACY_FORM, LARP_MESH_VS, LARP_MESH_IB, LARP_MESH_BATCH,
REM    LARP_MESH_BATCH_GROUPS, LARP_MESH_BANK_MB, LARP_MESH_SPLIT_BATCH,
REM    LARP_MESH_PULL_WAVE_EXIT
REM  Mantido SEMPRE ligado (estabilidade AMD Windows):
REM    LARP_WINE_NO_SPARSE=1, LARP_ALLOW_NO_RT=1, LARP_ONE_QUEUE=1
REM  Arquivos originais visual_1c.txt e tc_o2a.txt NUNCA sao alterados.
REM  Coloque DENTRO da pasta AconteseAMDLegacy (ao lado de rx580_env.txt).
REM ========================================================================
setlocal EnableExtensions DisableDelayedExpansion
REM v5.3 i18n r1 - @_EUFROST - UTF-8 sem BOM, CRLF
set "UI_OLD_CP="
for /f "tokens=2 delims=:" %%C in ('chcp ^<nul 2^>nul') do for /f "tokens=1 delims=. " %%D in ("%%C") do set "UI_OLD_CP=%%D"
chcp 65001 <nul >nul 2>&1
set "CFG=%~dp0idioma_otimizador.cfg"
title Acontese AMD Legacy - Vulkan v5.3 - RX 580 - @_EUFROST

REM --- Duplo clique: roda o menu em um CMD filho para a janela nao sumir em caso de erro fatal ---
set "MODO_CLI="
if not "%~1"=="" set "MODO_CLI=1"
if defined MODO_CLI goto inicio
if defined OTIM_OK goto inicio
set "OTIM_OK=%TEMP%\otim_ok_%RANDOM%%RANDOM%.tmp"
set "UI_SELF=%~f0"
"%ComSpec%" /d /v:off /s /c ""%%UI_SELF%%""
if exist "%OTIM_OK%" goto saida_normal
echo.
call :carregar_idioma
setlocal EnableDelayedExpansion
echo([!T_ERR!] !T_UNEXPECTED!
endlocal
call :ui_pause
call :ui_cp
exit /b 1
:saida_normal
del /q "%OTIM_OK%" >nul 2>&1
call :ui_cp
exit /b 0
:inicio

set "BASE=%~dp0"
for %%I in ("%BASE%..") do set "GAMEDIR=%%~fI"
set "LAUNCHER=%GAMEDIR%\AconteseAMDLegacy.exe"
set "DATA_DIR=%BASE%data"
set "TOML_CFG=%BASE%AconteseAMDLegacy.toml"
if exist "%TOML_CFG%" (
    for /f "usebackq delims=" %%D in (`powershell -NoProfile -Command "$m = Select-String -LiteralPath $env:TOML_CFG -Pattern '^\s*data_dir\s*=\s*(.+)$' | Select-Object -First 1; if ($m) { $v = $m.Matches[0].Groups[1].Value.Trim().Trim([char]34) -replace '\\\\','\'; if (Test-Path -LiteralPath $v) { $v } }"`) do set "DATA_DIR=%%D"
)
if "%DATA_DIR:~-1%"=="\" set "DATA_DIR=%DATA_DIR:~0,-1%"
set "LOGS=%BASE%logs"
set "OPLOG_DIR=%BASE%logs_otimizador"
set "OPLOG=%OPLOG_DIR%\operacoes.log"
set "ENGINE=%BASE%engine\amd"
set "SR_DST=%ENGINE%\shader-replace"
set "ENV=%BASE%rx580_env.txt"
set "ENV_ORIG=%BASE%rx580_env_backup_otimizador.txt"
set "ENV_TMP=%BASE%rx580_env_sessao_tmp.txt"
set "FLAG=%BASE%otimizador_sessao_ativa.flag"
set "VIS_ORIG=%BASE%visual_1c.txt"
set "VIS_NEW=%BASE%visual_rx580_bonito.txt"
set "TC_ORIG=%BASE%tc_o2a.txt"
set "TC_NEW=%BASE%tc_rx580_bonito.txt"
set "LUZ_CFG=%BASE%luz_interior_otimizador.cfg"
set "BKP_ROOT=%BASE%backup"
set "BKP_AGUA_MAIN=%BKP_ROOT%\agua_original"
set "ALTO=8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"
set "EQUIL=381b4222-f694-41f0-9685-ff5bb260df2e"
set "CFG=%BASE%idioma_otimizador.cfg"

REM --- Hashes SHA-256 verificados dos shaders da agua (correcao_luz_agua_rx580.zip / DXC 1.10.2611) ---
set "W_A=926c46bab3b86bd6.compute.dxil"
set "W_B=6871d6e4b3ac9a10.compute.dxil"
set "W_A_SHA=63cef6149cf7e801a3f479a161fcbdb3330509ad1739b468a921e5856703790d"
set "W_B_SHA=6fb947aa13e356f7be6c875f8167720e2f0fc2e8c1d31a2759dc0e8669192e2a"
set "W_AH_SHA=51d4c3b17e9b250c86b51072244b5c3ad002b6ed85bfef94e81f85088aad2f2b"
set "W_BH_SHA=70637f7299db1b1fd8f00a2f0bea72a65a089c5e380094e08037a9b4dc211060"

set "USE_AMD_ISA=0"
set "CLI_NOPAUSE=0"
if /i "%~2"=="nopause" set "CLI_NOPAUSE=1"

call :carregar_idioma
call :carregar_luz_cfg

if /i "%~1"=="equilibrado"   set "OPCAO=1" & goto executar
if /i "%~1"=="2cascatas"     set "OPCAO=2" & goto executar
if /i "%~1"=="turbo60"       set "OPCAO=3" & goto executar
if /i "%~1"=="perfilgpu"     set "OPCAO=4" & goto executar
if /i "%~1"=="diag"          set "OPCAO=5" & goto executar
if /i "%~1"=="diag-isa"      set "OPCAO=5" & set "USE_AMD_ISA=1" & goto executar
if /i "%~1"=="settings"      goto ajustar_settings
if /i "%~1"=="restaurar"     goto restaurar
if /i "%~1"=="fixo"          goto aplicar_fixo
if /i "%~1"=="agua-restaurar" set "CLI_AGUA=1" & goto agua_restaurar_cli
if /i "%~1"=="agua-status"   set "CLI_AGUA=1" & goto agua_status_cli
if /i "%~1"=="dryrun"        goto dryrun
if /i "%~1"=="auditar"       goto dryrun
if /i "%~1"=="salvo"         goto jogar_salvo

call :logo
if not defined UI_LANG_FILE call :escolher_idioma
:menu
set "USE_AMD_ISA=0"
call :carregar_luz_cfg
cls
setlocal EnableDelayedExpansion
echo(========================================================================
echo(  Acontese AMD Legacy - !T_TITLE! v5.3 - RX 580   [@_EUFROST]
echo(  !T_SUB!
echo(========================================================================
echo(  !T_FOLDER!  !BASE!
echo(  !T_LIGHT!  [!LUZ_MODO!] !LUZ_DESC!
echo(
echo(  ========================  !T_START!  ========================
echo(  [1] !T_M1!
echo(  [2] !T_M2!
echo(  [3] !T_M3!
echo(
echo(  ========================  !T_CONFIG!  ========================
echo(  [4] !T_M4!
echo(  [5] !T_LANGUAGE!
echo(  [6] !T_M6!
echo(
echo(  [0] !T_EXIT!
echo(========================================================================
endlocal
set "OPCAO="
set /p "OPCAO=%T_CHOOSE% [0-6] > "
if "%OPCAO%"=="0" goto sair
if "%OPCAO%"=="1" goto menu_manutencao
if "%OPCAO%"=="2" goto menu_perfis
if "%OPCAO%"=="3" goto aplicar_fixo
if "%OPCAO%"=="4" goto menu_luz
if "%OPCAO%"=="5" goto trocar_idioma
if "%OPCAO%"=="6" goto ajustar_settings
goto menu

:sair
if defined OTIM_OK type nul >"%OTIM_OK%"
call :ui_cp
exit /b 0

REM ========================================================================
REM  SUBMENU [1] - AUDITAR / RESTAURAR
REM ========================================================================
:menu_manutencao
cls
echo ========================================================================
setlocal EnableDelayedExpansion
echo(  !T_MAINT!
endlocal
echo ========================================================================
setlocal EnableDelayedExpansion
echo(  [1] !T_AUDIT!
endlocal
setlocal EnableDelayedExpansion
echo(  [2] !T_RESTORE!
endlocal
setlocal EnableDelayedExpansion
echo(  [0] !T_BACK!
endlocal
echo ========================================================================
set "IN_OP="
set /p "IN_OP=%T_CHOOSE% [0-2] > "
if "%IN_OP%"=="0" goto menu
if "%IN_OP%"=="1" goto dryrun
if "%IN_OP%"=="2" goto restaurar
goto menu_manutencao

REM ========================================================================
REM  SUBMENU [2] - PERFIS (mesmos numeros internos 1-5 usados por :executar)
REM ========================================================================
:menu_perfis
cls
echo ========================================================================
setlocal EnableDelayedExpansion
echo(  !T_PROFILES!
endlocal
echo ========================================================================
setlocal EnableDelayedExpansion
echo(  [1] !T_SAVED!  -  !T_P1!
echo(
echo(  [2] !T_BALANCED! v5.3  -  !T_RECOMMENDED!  [~14 FPS / GPU ~98%%]
echo(      CARD_TIMES=0, VKD3D_DEBUG=none
echo(      !T_P2A! 6/8, 4/6, 3
echo(      !T_P2B!
echo(      KEPT_MIPS=384 MB. !T_P2C!
echo(      !T_P2D!  RCAS=0.20, AMBIENT=0.30
echo(
echo(  [3] !T_P3! v5.3  -  !T_P3A!
echo(      !T_P3B!  ^(v5.2^)
echo(
echo(  [4] !T_P4!  -  !T_P4A!
echo(      !T_P4B!
echo(      !T_P4C! 0.10, LOD_SCALE 0.16, KEPT_MIPS 256 MB, RCAS 0.20
echo(
echo(  [5] !T_P5!  [LARP_CARD_TIMES=1 / !T_LOWER!]
echo(      !T_P5A!
echo(
echo(  [6] !T_P6!  [fault + breadcrumbs + warn + CARD_TIMES=1]
echo(      [!T_WARN! ~4.6 FPS] !T_P6A!
echo(
endlocal
setlocal EnableDelayedExpansion
echo(  [0] !T_BACK!
endlocal
echo ========================================================================
set "OPCAO="
set /p "OPCAO=%T_CHOOSE% [0-6] > "
if "%OPCAO%"=="0" goto menu
if "%OPCAO%"=="1" goto jogar_salvo
if "%OPCAO%"=="2" set "OPCAO=1" & goto executar
if "%OPCAO%"=="3" set "OPCAO=2" & goto executar
if "%OPCAO%"=="4" set "OPCAO=3" & goto executar
if "%OPCAO%"=="5" set "OPCAO=4" & goto executar
if "%OPCAO%"=="6" set "OPCAO=5" & goto executar
goto menu_perfis

REM --- Perfil salvo: abre o .exe sem gravar rx580_env.txt, settings.ini ou energia ---
:jogar_salvo
if not exist "%LAUNCHER%" goto semlancador
call :exigir_jogo_fechado
if errorlevel 1 (set "RC=1" & goto fim)
REM So desfaz um perfil temporario que tenha sobrado de sessao interrompida.
if exist "%FLAG%" call :recuperar_env
set "OPCAO=salvo"
call :obter_stamp
set "RUN=%BASE%sessoes\%STAMP%_v53_%OPCAO%"
set "ANTES=%RUN%\antes"
set "DEPOIS=%RUN%\depois"
set "ZIP=%BASE%sessoes\vulkan_v53_%OPCAO%_%STAMP%.zip"
mkdir "%ANTES%" 2>nul
mkdir "%DEPOIS%" 2>nul
setlocal EnableDelayedExpansion
echo([!T_INFO!] !T_BEFORE! !ANTES! ...
endlocal
call :copiar_logs "%ANTES%"
call :checar
call :estabilidade
set "LOG_LVL=%T_INFO%"
set "LOG_MSG=%T_LOGBEGIN% - %T_SAVED% [%STAMP%]"
call :log_op
goto iniciar_jogo

:agua_restaurar_cli
call :agua_restaurar
set "RC=%errorlevel%"
if "%CLI_NOPAUSE%"=="0" call :ui_pause
call :ui_cp
exit /b %RC%

:agua_status_cli
call :agua_status
set "RC=%errorlevel%"
if "%CLI_NOPAUSE%"=="0" call :ui_pause
call :ui_cp
exit /b %RC%

:agua_restaurar
call :exigir_jogo_fechado
if errorlevel 1 exit /b 2
if not exist "%BKP_AGUA_MAIN%\%W_A%" (
setlocal EnableDelayedExpansion
echo([!T_ERR!] !T_NOBACK!
endlocal
    echo        "%BKP_AGUA_MAIN%"
    if exist "%BKP_ROOT%" (
setlocal EnableDelayedExpansion
echo(       !T_SNAPSHOTS! "!BKP_ROOT!"
endlocal
        dir /b /ad "%BKP_ROOT%\agua_original_*" 2>nul
    )
set "LOG_LVL=%T_ERR%"
set "LOG_MSG=%T_NOBACK%"
call :log_op
    exit /b 8
)
if not exist "%BKP_AGUA_MAIN%\%W_B%" (
setlocal EnableDelayedExpansion
echo([!T_ERR!] !T_MISSINGBK! - !W_B! ["!BKP_AGUA_MAIN!"]
endlocal
set "LOG_LVL=%T_ERR%"
set "LOG_MSG=%T_MISSINGBK% - %W_B%"
call :log_op
    exit /b 8
)
setlocal EnableDelayedExpansion
echo([!T_INFO!] !T_WATERSTART! !BKP_AGUA_MAIN!
endlocal
call :copia_atomica "%BKP_AGUA_MAIN%\%W_A%" "%SR_DST%\%W_A%" || exit /b 9
call :copia_atomica "%BKP_AGUA_MAIN%\%W_B%" "%SR_DST%\%W_B%" || exit /b 9
if exist "%BKP_AGUA_MAIN%\heap-2097152\%W_A%" if exist "%SR_DST%\heap-2097152" (
    call :copia_atomica "%BKP_AGUA_MAIN%\heap-2097152\%W_A%" "%SR_DST%\heap-2097152\%W_A%" || exit /b 9
)
if exist "%BKP_AGUA_MAIN%\heap-2097152\%W_B%" if exist "%SR_DST%\heap-2097152" (
    call :copia_atomica "%BKP_AGUA_MAIN%\heap-2097152\%W_B%" "%SR_DST%\heap-2097152\%W_B%" || exit /b 9
)
setlocal EnableDelayedExpansion
echo([!T_OK!] !T_WATERDONE!
endlocal
set "LOG_LVL=%T_OK%"
set "LOG_MSG=%T_WATERDONE% [%BKP_AGUA_MAIN%]"
call :log_op
call :agua_status
exit /b 0

:agua_status
echo.
setlocal EnableDelayedExpansion
echo(--- !T_WATERSTATUS! ^(SHA-256^) ---
endlocal
call :status_um_shader "%SR_DST%\%W_A%" "%W_A_SHA%" "base\%W_A%"
call :status_um_shader "%SR_DST%\%W_B%" "%W_B_SHA%" "base\%W_B%"
call :status_um_shader "%SR_DST%\heap-2097152\%W_A%" "%W_AH_SHA%" "heap-2097152\%W_A%"
call :status_um_shader "%SR_DST%\heap-2097152\%W_B%" "%W_BH_SHA%" "heap-2097152\%W_B%"
if exist "%BKP_AGUA_MAIN%\%W_A%" (
setlocal EnableDelayedExpansion
echo(  !T_BACKUP!  [!T_PRESENT!] "!BKP_AGUA_MAIN!"
endlocal
) else (
setlocal EnableDelayedExpansion
echo(  !T_BACKUP!  [!T_ABSENT!]
endlocal
)
exit /b 0

:status_um_shader
set "SH_PATH=%~1"
set "SH_EXP=%~2"
set "SH_LBL=%~3"
if not exist "%SH_PATH%" (
setlocal EnableDelayedExpansion
echo(  [!T_ABSENT!] !SH_LBL!
endlocal
    exit /b 1
)
set "SH_GOT="
for /f "usebackq delims=" %%H in (`powershell -NoProfile -Command "(Get-FileHash -LiteralPath $env:SH_PATH -Algorithm SHA256).Hash.ToLower()"`) do set "SH_GOT=%%H"
if not defined SH_GOT (
setlocal EnableDelayedExpansion
echo(  [!T_ERR!] !SH_LBL! - !T_READHASH!
endlocal
    exit /b 2
)
if /i "%SH_GOT%"=="%SH_EXP%" (
setlocal EnableDelayedExpansion
echo(  [!T_PATCHED!] !SH_LBL! ^(Wave64^)
endlocal
) else (
setlocal EnableDelayedExpansion
echo(  [!T_OTHERHASH!] !SH_LBL! ^(SHA-256 = !SH_GOT:~0,12!...^)
endlocal
)
exit /b 0

:verificar_sha256
set "V_PATH=%~1"
set "V_EXP=%~2"
set "V_LBL=%~3"
if not exist "%V_PATH%" (
setlocal EnableDelayedExpansion
echo(  [!T_ERR!] !T_MISSINGFILE! - "!V_PATH!"
endlocal
set "LOG_LVL=%T_ERR%"
set "LOG_MSG=SHA-256 - %T_MISSINGFILE% %V_LBL% (%V_PATH%)"
call :log_op
    exit /b 1
)
set "V_GOT="
for /f "usebackq delims=" %%H in (`powershell -NoProfile -Command "(Get-FileHash -LiteralPath $env:V_PATH -Algorithm SHA256).Hash.ToLower()"`) do set "V_GOT=%%H"
if /i not "%V_GOT%"=="%V_EXP%" (
setlocal EnableDelayedExpansion
echo(  [!T_ERR!] !T_MISMATCH! - !V_LBL!
endlocal
setlocal EnableDelayedExpansion
echo(         !T_EXPECTED!  !V_EXP!
endlocal
setlocal EnableDelayedExpansion
echo(         !T_OBTAINED!  !V_GOT!
endlocal
set "LOG_LVL=%T_ERR%"
set "LOG_MSG=%T_MISMATCH% - %V_LBL% - %T_OBTAINED%=%V_GOT% %T_EXPECTED%=%V_EXP%"
call :log_op
    exit /b 1
)
setlocal EnableDelayedExpansion
echo(  [!T_OK!] !T_VERIFIED! - !V_LBL!
endlocal
exit /b 0

:checar_igual_sha
set "C_PATH=%~1"
set "C_EXP=%~2"
if not exist "%C_PATH%" exit /b 1
set "C_GOT="
for /f "usebackq delims=" %%H in (`powershell -NoProfile -Command "(Get-FileHash -LiteralPath $env:C_PATH -Algorithm SHA256).Hash.ToLower()"`) do set "C_GOT=%%H"
if /i "%C_GOT%"=="%C_EXP%" exit /b 0
exit /b 1

:gravar_manifesto_sha256
set "M_DIR=%~1"
set "M_HEAP=%~2"
set "M_OUT=%M_DIR%\backup_sha256.txt"
powershell -NoProfile -Command "$d=$env:M_DIR; $h=$env:M_HEAP; $files=@($env:W_A,$env:W_B); if($h -eq '1'){ $files+=@('heap-2097152\'+$env:W_A,'heap-2097152\'+$env:W_B) }; $lines=@($env:T_BKCREATED+' '+(Get-Date -Format o)); foreach($f in $files){ $p=Join-Path $d $f; if(Test-Path -LiteralPath $p){ $hash=(Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLower(); $sz=(Get-Item -LiteralPath $p).Length; $lines+=($hash+'  '+$sz+'  '+$f) } }; $lines | Set-Content -LiteralPath $env:M_OUT -Encoding UTF8"
goto :eof

REM ========================================================================
REM  SUBMENU [L] - ILUMINACAO DE INTERIORES / ANTI-ESTOURO (REVERSIVEL)
REM ========================================================================
:menu_luz
call :carregar_luz_cfg
cls
echo ========================================================================
setlocal EnableDelayedExpansion
echo(  !T_LIGHTINGTITLE!  [3 / !T_LOWER!]
endlocal
echo ========================================================================
setlocal EnableDelayedExpansion
echo(  !T_CURRENT!  [!LUZ_MODO!] !LUZ_DESC!
endlocal
echo  LARP_AMBIENT=%LUZ_AMB% ^| FLOOR=%LUZ_FLOOR% ^| MOST=%LUZ_MOST% ^| RCAS=%LUZ_RCAS% ^| PROBE=%LUZ_PROBE% ^| FOG=%LUZ_FOG%/%LUZ_FOGL%
echo.
setlocal EnableDelayedExpansion
echo(  [1] !T_LIGHT1!  -  !T_TESTED! ~14.2 FPS
endlocal
echo       AMBIENT=0.30 ^| RCAS=0.20 ^| PROBE=12 ^| FOG=0.25/0.15
setlocal EnableDelayedExpansion
echo(  [2] !T_LIGHT2!  -  ~14.3 FPS
endlocal
echo       AMBIENT=0.22 ^| RCAS=0.20 ^| PROBE=12 ^| FOG=0.25/0.15
setlocal EnableDelayedExpansion
echo(  [3] !T_VISUAL! v5.2 - !T_LIGHT3!  [!T_WARN! - !T_LOWER!]
endlocal
echo       AMBIENT=0.30 ^| RCAS=1.00 ^| PROBE=30 ^| FOG=0.50/0.30
setlocal EnableDelayedExpansion
echo(      ~13.8 FPS. !T_LIGHTER!
endlocal
setlocal EnableDelayedExpansion
echo(  [0] !T_BACK!
endlocal
echo ========================================================================
set "L_OP="
set /p "L_OP=%T_CHOOSE% [0-3] > "
if "%L_OP%"=="0" goto menu
if "%L_OP%"=="1" set "L_NOVO=1" & set "L_MSG=%T_LIGHT1%" & goto salvar_luz
if "%L_OP%"=="2" set "L_NOVO=2" & set "L_MSG=%T_LIGHT2%" & goto salvar_luz
if "%L_OP%"=="3" set "L_NOVO=3" & set "L_MSG=%T_LIGHT3%" & goto salvar_luz
goto menu_luz

:salvar_luz
REM Redirecionamento no INICIO da linha para o numero nao virar canal de saida.
>"%LUZ_CFG%" echo LUZ_NIVEL=%L_NOVO%
findstr /x /c:"LUZ_NIVEL=%L_NOVO%" <"%LUZ_CFG%" >nul 2>&1
if errorlevel 1 goto salvar_luz_erro
set "LOG_LVL=%T_OK%"
set "LOG_MSG=%T_LIGHTSAVED% [%L_NOVO%] %L_MSG%"
call :log_op
call :carregar_luz_cfg
echo.
setlocal EnableDelayedExpansion
echo([!T_OK!] !T_LIGHTSAVED!  [!LUZ_MODO!] !LUZ_DESC!
endlocal
call :voltar_menu
goto menu

:salvar_luz_erro
echo.
setlocal EnableDelayedExpansion
echo([!T_ERR!] !T_SAVEFAIL!
endlocal
echo        "%LUZ_CFG%"
setlocal EnableDelayedExpansion
echo(       !T_WRITABLE!
endlocal
set "LOG_LVL=%T_ERR%"
set "LOG_MSG=%T_SAVEFAIL% - LUZ_NIVEL=%L_NOVO%"
call :log_op
call :voltar_menu
goto menu

:carregar_luz_cfg
set "LUZ_MODO=1"
if not exist "%LUZ_CFG%" goto luz_lida
for /f "tokens=1,* delims==" %%A in ('findstr /r /x /c:"LUZ_NIVEL=[1-3]" ^<"%LUZ_CFG%"') do set "LUZ_MODO=%%B"
REM Arquivo da versao anterior: LUZ_MODO 2 continua 2 e LUZ_MODO 5 vira 3.
findstr /x /c:"LUZ_MODO=2" <"%LUZ_CFG%" >nul 2>&1 && set "LUZ_MODO=2"
findstr /x /c:"LUZ_MODO=5" <"%LUZ_CFG%" >nul 2>&1 && set "LUZ_MODO=3"
:luz_lida
set "LUZ_AMB=0.30"
set "LUZ_FLOOR=0.06"
set "LUZ_MOST=1.0"
set "LUZ_RCAS=0.20"
set "LUZ_INI_SHARP=0.2"
set "LUZ_PROBE=12"
set "LUZ_FOG=0.25"
set "LUZ_FOGL=0.15"
set "LUZ_DESC=%T_LIGHT1% v5.3"
if "%LUZ_MODO%"=="2" (
    set "LUZ_AMB=0.22"
    set "LUZ_FLOOR=0.03"
    set "LUZ_MOST=0.80"
    set "LUZ_DESC=%T_LIGHT2%"
) else if "%LUZ_MODO%"=="3" (
    set "LUZ_RCAS=1"
    set "LUZ_INI_SHARP=1"
    set "LUZ_PROBE=30"
    set "LUZ_FOG=0.50"
    set "LUZ_FOGL=0.30"
    set "LUZ_DESC=%T_VISUAL% v5.2 (%T_LOWER%)"
) else (
    set "LUZ_MODO=1"
)
goto :eof

REM ========================================================================
REM  DRY-RUN / AUDITORIA PRE-EXECUCAO (NAO ALTERA ARQUIVOS DO JOGO)
REM ========================================================================
:dryrun
cls
echo ========================================================================
setlocal EnableDelayedExpansion
echo(  !T_AUDITHEAD!  [!T_READONLY!]
endlocal
echo ========================================================================
setlocal EnableDelayedExpansion
echo(  !T_FOLDER!   !BASE!
endlocal
setlocal EnableDelayedExpansion
echo(  !T_LAUNCHER!   !LAUNCHER!
endlocal
if exist "%LAUNCHER%" (
setlocal EnableDelayedExpansion
echo(    [!T_OK!] AconteseAMDLegacy.exe - !T_FOUND!
endlocal
) else (
setlocal EnableDelayedExpansion
echo(    [!T_ABSENT!] AconteseAMDLegacy.exe
endlocal
)
if exist "%ENV%" (
setlocal EnableDelayedExpansion
echo(    [!T_OK!] rx580_env.txt - !T_FOUND!
endlocal
) else (
setlocal EnableDelayedExpansion
echo(    [!T_ABSENT!] rx580_env.txt
endlocal
)
if exist "%VIS_ORIG%" (
setlocal EnableDelayedExpansion
echo(    [!T_OK!] visual_1c.txt - !T_FOUND!
endlocal
) else (
setlocal EnableDelayedExpansion
echo(    [!T_WARN!] visual_1c.txt [!T_ABSENT!] - !T_FALLBACK! visual_rx580_bonito.txt
endlocal
)
if exist "%TC_ORIG%" (
setlocal EnableDelayedExpansion
echo(    [!T_OK!] tc_o2a.txt - !T_FOUND!
endlocal
) else (
setlocal EnableDelayedExpansion
echo(    [!T_WARN!] tc_o2a.txt [!T_ABSENT!] - !T_FALLBACK! tc_rx580_bonito.txt
endlocal
)
tasklist /FI "IMAGENAME eq larp.exe" 2>nul | find /I "larp.exe" >nul
if not errorlevel 1 (
setlocal EnableDelayedExpansion
echo(    [!T_WARN!] larp.exe - !T_RUNNING!
endlocal
) else (
setlocal EnableDelayedExpansion
echo(    [!T_OK!] larp.exe - !T_CLOSED!
endlocal
)
set "ACHOU=0"
for %%P in (obs64.exe obs32.exe RTSS.exe RTSSHooksLoader64.exe Parsec.exe parsecd.exe Discord.exe) do call :checar_proc %%P
if "%ACHOU%"=="0" (
setlocal EnableDelayedExpansion
echo(    [!T_OK!] !T_NOOVERLAY!
endlocal
)
call :agua_status
echo.
setlocal EnableDelayedExpansion
echo(  !T_LIGHT!   [!LUZ_MODO!] !LUZ_DESC!
endlocal
echo    AMBIENT=%LUZ_AMB% ^| FLOOR=%LUZ_FLOOR% ^| MOST=%LUZ_MOST% ^| RCAS=%LUZ_RCAS% ^| PROBE=%LUZ_PROBE% ^| FOG=%LUZ_FOG%/%LUZ_FOGL%
call :aviso_luz
call :auditoria_pre_jogo
echo.
set "LOG_LVL=%T_INFO%"
set "LOG_MSG=%T_AUDITDONE%"
call :log_op
setlocal EnableDelayedExpansion
echo([!T_OK!] !T_AUDITDONE!
endlocal
set "RC=0"
goto fim

:aplicar_fixo
call :exigir_jogo_fechado
if errorlevel 1 (set "RC=2" & goto fim)
if not exist "%ENV%" goto semenv
call :fixo_core
goto fim

:fixo_core
if exist "%FLAG%" call :recuperar_env
call :obter_stamp
if not exist "%BKP_ROOT%" mkdir "%BKP_ROOT%" 2>nul
copy /y "%ENV%" "%BKP_ROOT%\rx580_env_%STAMP%.txt" >nul
if not exist "%ENV_ORIG%" copy /y "%ENV%" "%ENV_ORIG%" >nul
echo.
call :carregar_luz_cfg
call :gerar_overrides_v5 1
call :perfil_equilibrado
set "LOG_LVL=%T_OK%"
set "LOG_MSG=%T_FIXED% [LUZ_MODO=%LUZ_MODO%]"
call :log_op
echo.
setlocal EnableDelayedExpansion
echo([!T_OK!] !T_FIXED! ^(LUZ_MODO=!LUZ_MODO!^)
echo(     !T_BACKUP!   rx580_env_backup_otimizador.txt
echo(     !T_BKTIME!   backup\rx580_env_!STAMP!.txt
echo(     !T_ONCE!
echo(     !T_UNDO!
endlocal
set "RC=0"
goto :eof

:executar
if not exist "%LAUNCHER%" goto semlancador
if not exist "%ENV%" goto semenv

call :exigir_jogo_fechado
if errorlevel 1 goto jaaberto

if exist "%FLAG%" call :recuperar_env
call :obter_stamp
if not exist "%BKP_ROOT%" mkdir "%BKP_ROOT%" 2>nul
if not exist "%ENV_ORIG%" copy /y "%ENV%" "%ENV_ORIG%" >nul
copy /y "%ENV%" "%BKP_ROOT%\rx580_env_%STAMP%.txt" >nul

set "RUN=%BASE%sessoes\%STAMP%_v53_%OPCAO%"
set "ANTES=%RUN%\antes"
set "DEPOIS=%RUN%\depois"
set "ZIP=%BASE%sessoes\vulkan_v53_%OPCAO%_%STAMP%.zip"

mkdir "%RUN%" 2>nul
mkdir "%ANTES%" 2>nul
mkdir "%DEPOIS%" 2>nul

REM Snapshot ANTES feito ANTES de qualquer alteracao em rx580_env.txt / overrides!
echo.
setlocal EnableDelayedExpansion
echo([!T_INFO!] !T_BEFORE! !ANTES! ...
endlocal
call :copiar_logs "%ANTES%"

echo.
setlocal EnableDelayedExpansion
echo([1/5] !T_S1!
endlocal
call :checar
call :estabilidade
call :agua_status
call :aviso_luz

if "%OPCAO%"=="4" (
    echo.
setlocal EnableDelayedExpansion
echo(  [!T_WARN!] !T_WARN5!
echo(      !T_WARN5B!
endlocal
)
if "%OPCAO%"=="5" (
    echo.
setlocal EnableDelayedExpansion
echo(  [!T_WARN!] !T_WARN6! CARD_TIMES=1 + fault/breadcrumbs + warn
echo(      !T_MEASURED!  ^(!T_PREP! +71 ms^)
echo(      !T_P6A!
endlocal
)

echo.
setlocal EnableDelayedExpansion
echo([2/5] !T_S2!
endlocal
call :energia

echo.
setlocal EnableDelayedExpansion
echo([3/5] !T_S3!
endlocal
call :carregar_luz_cfg
if "%OPCAO%"=="2" (
    call :gerar_overrides_v5 2
) else if "%OPCAO%"=="3" (
    call :gerar_overrides_v5 3
) else (
    call :gerar_overrides_v5 1
)
copy /y "%ENV%" "%ENV_TMP%" >nul
if errorlevel 1 goto erro_backup
echo ativo > "%FLAG%"

if "%OPCAO%"=="1" call :perfil_equilibrado
if "%OPCAO%"=="2" call :perfil_2cascatas
if "%OPCAO%"=="3" call :perfil_turbo60
if "%OPCAO%"=="4" call :perfil_gpu
if "%OPCAO%"=="5" call :perfil_diag

if "%USE_AMD_ISA%"=="1" (
    mkdir "%DEPOIS%\shader_info" 2>nul
    call :set_kv "VKD3D_AMD_SHADER_INFO" "%DEPOIS%\shader_info"
    call :set_kv "VKD3D_AMD_SHADER_INFO_ISA" "6871d6e4b3ac9a10,926c46bab3b86bd6"
setlocal EnableDelayedExpansion
echo(  [ISA] VKD3D_AMD_SHADER_INFO -^> "!DEPOIS!\shader_info" ^(VGPR/SGPR/scratch^)
endlocal
)

if exist "%BASE%capturar_luz.txt" (
    mkdir "%DEPOIS%\capturas" 2>nul
    call :set_kv "LARP_CAPTURE" "%DEPOIS%\capturas"
    call :set_kv "LARP_CAPTURE_WORLD" "1"
    call :set_kv "LARP_CAPTURE_WORLD_EVERY" "30"
setlocal EnableDelayedExpansion
echo(  [!T_CAPTURE!] capturar_luz.txt - !T_FRAMES! "!DEPOIS!\capturas"
endlocal
)
set "LOG_LVL=%T_INFO%"
set "LOG_MSG=%T_LOGBEGIN% - %T_PROFILE%=%OPCAO% LUZ_MODO=%LUZ_MODO% [%STAMP%]"
call :log_op
call :auditoria_pre_jogo

echo.
echo ========================================================================
setlocal EnableDelayedExpansion
echo(  !T_REMIND!
echo(  - !T_REM1!
echo(  - !T_REM2!
echo(  - !T_REM3!
endlocal
echo ========================================================================
:iniciar_jogo
echo.
setlocal EnableDelayedExpansion
echo([4/5] !T_S4!
endlocal
start "" /D "%GAMEDIR%" "%LAUNCHER%"

set "T=0"
setlocal EnableDelayedExpansion
echo(!T_WAIT!
endlocal
:esperar_inicio
tasklist /FI "IMAGENAME eq larp.exe" 2>nul | find /I "larp.exe" >nul
if not errorlevel 1 goto motor_rodando
set /a T+=1
if %T% GEQ 120 goto nao_apareceu
timeout /t 2 /nobreak >nul 2>&1 || ping -n 3 127.0.0.1 >nul
goto esperar_inicio

:motor_rodando
if not "%OPCAO%"=="salvo" powershell -NoProfile -Command "Get-Process larp -ErrorAction SilentlyContinue | ForEach-Object { $_.PriorityClass = 'High' }"
if not "%OPCAO%"=="salvo" (
setlocal EnableDelayedExpansion
echo(!T_MOTOR!
endlocal
)
setlocal EnableDelayedExpansion
echo(!T_TEST!
endlocal
echo.

:esperar_fim
timeout /t 5 /nobreak >nul 2>&1 || ping -n 6 127.0.0.1 >nul
tasklist /FI "IMAGENAME eq larp.exe" 2>nul | find /I "larp.exe" >nul
if not errorlevel 1 goto esperar_fim

echo.
setlocal EnableDelayedExpansion
echo([5/5] !T_S5!
endlocal
call :copiar_logs "%DEPOIS%"
call :relatorio "%DEPOIS%"
call :restaurar_env_temp
call :zipar
set "LOG_LVL=%T_OK%"
set "LOG_MSG=%T_LOGEND% - %T_PROFILE%=%UI_PROFILE% ZIP=%ZIP%"
call :log_op
call :auditoria_pre_jogo

echo.
echo ========================================================================
setlocal EnableDelayedExpansion
echo( !T_DONE!
endlocal
type "%DEPOIS%\resumo_vulkan.txt" 2>nul
setlocal EnableDelayedExpansion
echo( !T_PACKAGE!  !ZIP!
endlocal
echo ========================================================================
set "RC=0"
goto fim

REM ========================================================================
REM  GERA visual_rx580_bonito.txt E tc_rx580_bonito.txt (SEM TOCAR ORIGINAIS)
REM  Modo 1: 1 cascata + contato sutil + luz_cfg (probe/fog otimizados)
REM  Modo 2: 2 cascatas (low_res 0.75) + probe 30 + fog 0.50/0.30
REM  Modo 3: 1 cascata leve (0.45 / 0.80) + contato OFF (Turbo)
REM ========================================================================
:gerar_overrides_v5
set "MODO_OV=%~1"
if "%MODO_OV%"=="2" (
    set "VIS_MAP=@{'cascadeshadows.maxCascades'='2';'screenshadownear.numsamplesmin'='6';'screenshadownear.numsamplesmax'='8';'screenshadowfar.numsamplesmin'='4';'screenshadowfar.numsamplesmax'='6';'worldheightshadow.numsamplesmax'='3';'imposter.trees.verticalsplit.maxdistance'='56';'misc.fog.precision'='0.50';'misc.fog.precision_low'='0.30'}"
    set "TC_MAP=@{'dir_shadow_num_cascades'='2';'dir_shadow_distance_multiplier'='0.55';'dir_shadow_use_low_resolution'='0.75';'light_shadow_highest_drawable_lod'='1';'water_rendering_low_quality'='1';'reflection_occlusion_enabled'='1';'reflection_probe_view_distance'='30';'reflection_lod_range_start'='4';'reflection_lod_range_end'='38';'lod_mult_hd'='0.45';'lod_mult_orphanhd'='0.45';'lod_mult_lod'='0.38';'lod_mult_environment_hd'='0.38';'lod_mult_environment_lod'='0.36';'lod_mult_prop'='0.38';'lod_mult_grass'='0.25';'lod_mult_vehicle'='0.45';'lod_mult_batch_lod'='0.32';'tree_imposter_dist_scale'='0.25';'hair_quality'='0'}"
) else if "%MODO_OV%"=="3" (
    set "VIS_MAP=@{'cascadeshadows.maxCascades'='1';'screenshadownear.numsamplesmin'='4';'screenshadownear.numsamplesmax'='6';'screenshadowfar.numsamplesmin'='2';'screenshadowfar.numsamplesmax'='4';'worldheightshadow.numsamplesmax'='2';'imposter.trees.verticalsplit.maxdistance'='50';'misc.fog.precision'='0.25';'misc.fog.precision_low'='0.15'}"
    set "TC_MAP=@{'dir_shadow_num_cascades'='1';'dir_shadow_distance_multiplier'='0.50';'dir_shadow_use_low_resolution'='0.70';'light_shadow_highest_drawable_lod'='1';'water_rendering_low_quality'='1';'reflection_occlusion_enabled'='1';'reflection_probe_view_distance'='14';'reflection_lod_range_start'='4';'reflection_lod_range_end'='36';'lod_mult_hd'='0.40';'lod_mult_orphanhd'='0.40';'lod_mult_lod'='0.35';'lod_mult_environment_hd'='0.35';'lod_mult_environment_lod'='0.32';'lod_mult_prop'='0.35';'lod_mult_grass'='0.20';'lod_mult_vehicle'='0.40';'lod_mult_batch_lod'='0.30';'tree_imposter_dist_scale'='0.20';'hair_quality'='0'}"
) else (
    set "VIS_MAP=@{'cascadeshadows.maxCascades'='1';'screenshadownear.numsamplesmin'='6';'screenshadownear.numsamplesmax'='8';'screenshadowfar.numsamplesmin'='4';'screenshadowfar.numsamplesmax'='6';'worldheightshadow.numsamplesmax'='3';'imposter.trees.verticalsplit.maxdistance'='56';'misc.fog.precision'='%LUZ_FOG%';'misc.fog.precision_low'='%LUZ_FOGL%'}"
    set "TC_MAP=@{'dir_shadow_num_cascades'='1';'dir_shadow_distance_multiplier'='0.55';'dir_shadow_use_low_resolution'='0.70';'light_shadow_highest_drawable_lod'='1';'water_rendering_low_quality'='1';'reflection_occlusion_enabled'='1';'reflection_probe_view_distance'='%LUZ_PROBE%';'reflection_lod_range_start'='4';'reflection_lod_range_end'='38';'lod_mult_hd'='0.45';'lod_mult_orphanhd'='0.45';'lod_mult_lod'='0.38';'lod_mult_environment_hd'='0.38';'lod_mult_environment_lod'='0.36';'lod_mult_prop'='0.38';'lod_mult_grass'='0.25';'lod_mult_vehicle'='0.45';'lod_mult_batch_lod'='0.32';'tree_imposter_dist_scale'='0.25';'hair_quality'='0'}"
)

set "EFF_FOG=%LUZ_FOG%-%LUZ_FOGL%"
set "EFF_PRB=%LUZ_PROBE%"
if "%MODO_OV%"=="2" set "EFF_FOG=0.50-0.30" & set "EFF_PRB=30"
if "%MODO_OV%"=="3" set "EFF_FOG=0.25-0.15" & set "EFF_PRB=14"
call :aplicar_mapa_override "%VIS_ORIG%" "%VIS_NEW%" "%VIS_MAP%" "visual"
setlocal EnableDelayedExpansion
echo(  !T_GENERATED! visual_rx580_bonito.txt [!T_MODE! !MODO_OV! / !T_FOG! !EFF_FOG!]
endlocal
call :aplicar_mapa_override "%TC_ORIG%" "%TC_NEW%" "%TC_MAP%" "tc"
setlocal EnableDelayedExpansion
echo(  !T_GENERATED! tc_rx580_bonito.txt [!T_MODE! !MODO_OV! / !T_PROBE! !EFF_PRB!]
endlocal
goto :eof

:aplicar_mapa_override
set "OV_SRC=%~1"
set "OV_DST=%~2"
set "OV_MAP=%~3"
set "OV_KIND=%~4"
if exist "%OV_SRC%" (
    set "OV_READ=%OV_SRC%"
) else if exist "%OV_DST%" (
    set "OV_READ=%OV_DST%"
) else (
    set "OV_READ="
)
powershell -NoProfile -Command "$src=$env:OV_READ; $dst=$env:OV_DST; $kind=$env:OV_KIND; $map=%OV_MAP%; $L1=[Text.Encoding]::GetEncoding(28591); $CRLF=[string][char]13+[string][char]10; $txt=''; if($src -and (Test-Path -LiteralPath $src)){ $txt=$L1.GetString([IO.File]::ReadAllBytes($src)) }; $lines=@(); if($txt.Length -gt 0){ $lines=@($txt -split '\r?\n'); if($lines.Count -ge 2 -and $lines[$lines.Count-1] -eq ''){ $lines=@($lines[0..($lines.Count-2)]) } }; $seen=@{}; for($i=0;$i -lt $lines.Count;$i++){ $ln=$lines[$i]; if($ln -match '^\s*[#;]'){ continue }; foreach($k in $map.Keys){ $v=$map[$k]; if($kind -eq 'visual'){ $pat='(?i)(^|\s)'+[regex]::Escape($k)+'(\s*[=:\s]\s*)[-0-9.]+' } else { $pat='(?i)(^|[^a-z0-9_])'+[regex]::Escape($k)+'(\s*[=:\s]\s*)[-0-9.]+' }; if($ln -match $pat){ $lines[$i]=($ln -replace ('(?i)('+[regex]::Escape($k)+'\s*[=:\s]\s*)[-0-9.]+'), ('${1}'+$v)); $seen[$k]=$true; break } } }; if(-not ($src -and ($src -ne $dst))){ foreach($k in $map.Keys){ if(-not $seen.ContainsKey($k)){ $lines+=($k+' '+$map[$k]) } } } else { foreach($k in $map.Keys){ if(-not $seen.ContainsKey($k)){ Write-Host ('  ['+$env:T_WARN+'] '+$env:T_NOTKEY+' '+$kind+' - '+$k) } } }; $out=''; foreach($ln in $lines){ $out+=($ln+$CRLF) }; [IO.File]::WriteAllText($dst,$out,$L1)"
goto :eof

REM ========================================================================
REM  PERFIS
REM ========================================================================
:perfil_equilibrado
setlocal EnableDelayedExpansion
echo(  !T_PROFILE!  v5.3 !T_BALANCED! [RCAS !LUZ_RCAS! / AMBIENT !LUZ_AMB! / PROBE !LUZ_PROBE! / !T_CASCADE! / CARD_TIMES=0]
endlocal
call :set_kv "LARP_WINE_NO_SPARSE" "1"
call :set_kv "LARP_ALLOW_NO_RT" "1"
call :set_kv "LARP_CARD_TIMES" "0"
call :set_kv "LARP_COPY_ON_GRAPHICS" "1"
call :set_kv "LARP_ONE_QUEUE" "1"
call :set_kv "LARP_BARRIER_ACCESS" "1"
call :set_kv "LARP_TRAFFIC_DENSITY" "0.18"
call :set_kv "LARP_CROWD_DENSITY" "0.18"
call :set_kv "LARP_LOD_SCALE" "0.24"
call :set_kv "LARP_KEPT_MIPS_MB" "384"
call :set_kv "LARP_MIP_BIAS" "auto-soft"
call :set_kv "LARP_FSR_RCAS" "%LUZ_RCAS%"
call :set_kv "LARP_SHARPEN_MODE" "rcas"
call :set_kv "LARP_AMBIENT" "%LUZ_AMB%"
call :set_kv "LARP_AMBIENT_ONCE" "1"
call :set_kv "LARP_AMBIENT_MOST" "%LUZ_MOST%"
call :set_kv "LARP_AMBIENT_FLOOR" "%LUZ_FLOOR%"
call :set_kv "LARP_AMBIENT_ROOM" "%LUZ_AMB%"
call :set_kv "LARP_AMBIENT_CHROMA_SCRUB" "1"
call :set_kv "LARP_OPAQUE_STATS" "1"
call :set_kv "LARP_PHASE_RATE" "24:0;25:0;26:0;44:0;40:0"
call :set_kv "LARP_PRELOAD_THREADS" "8"
call :set_kv "LARP_PIPELINE_BACKGROUND_THREADS" "1"
call :set_kv "LARP_PIPELINE_COLD_THREADS" "6"
call :set_kv "LARP_PIPELINE_DROP_LATE" "1"
call :set_kv "LARP_PIPELINE_WAIT_MS" "20"
call :set_kv "LARP_EVEN_PACING" "1"
if exist "%VIS_NEW%" call :set_kv "LARP_VISUAL_SETTINGS" "{launcher}\visual_rx580_bonito.txt"
if exist "%TC_NEW%" call :set_kv "LARP_TIMECYCLE_OVERRIDES" "{launcher}\tc_rx580_bonito.txt"
call :set_kv "VKD3D_CONFIG" "single_queue,avoid_image_buffer_aliasing,nodxr"
call :set_kv "VKD3D_DEBUG" "none"
call :set_kv "DXVK_LOG_LEVEL" "none"
call :set_kv "DISABLE_VULKAN_OBS_CAPTURE" "1"
call :set_kv "DISABLE_RTSS_LAYER" "1"
goto :eof

:perfil_2cascatas
setlocal EnableDelayedExpansion
echo(  !T_PROFILE!  v5.3 !T_P3! [low_res 0.75 / !T_PROBE! 30 / !T_FOG! 0.50-0.30 / RCAS !LUZ_RCAS!]
endlocal
call :perfil_equilibrado
call :set_kv "LARP_LOD_SCALE" "0.28"
goto :eof

:perfil_turbo60
setlocal EnableDelayedExpansion
echo(  !T_PROFILE!  v5.3 !T_P4! - !T_P4B!
endlocal
call :perfil_equilibrado
call :set_kv "LARP_TRAFFIC_DENSITY" "0.10"
call :set_kv "LARP_CROWD_DENSITY" "0.10"
call :set_kv "LARP_LOD_SCALE" "0.16"
call :set_kv "LARP_KEPT_MIPS_MB" "256"
call :set_kv "LARP_PIPELINE_BACKGROUND_THREADS" "0"
call :set_kv "LARP_PIPELINE_COLD_THREADS" "4"
call :set_kv "LARP_FSR_RCAS" "0.20"
call :set_kv "LARP_TITLE_WATCHDOG" "0"
call :set_kv "LARP_STALL_S" "8"
call :set_kv "LARP_AMBIENT_RAYMISS" "0"
call :set_kv "LARP_AMBIENT_ALPHA" "0.05"
call :set_kv "LARP_AMBIENT_WINDOW" "1"
call :set_kv "LARP_AMBIENT_SMOOTH" "0.20"
call :set_kv "LARP_AMBIENT_HOLD" "0.35"
goto :eof

:perfil_gpu
setlocal EnableDelayedExpansion
echo(  !T_PROFILE!  v5.3 !T_P5! [LARP_CARD_TIMES=1] - !T_STAMPCOST!
endlocal
call :perfil_equilibrado
call :set_kv "LARP_CARD_TIMES" "1"
goto :eof

:perfil_diag
setlocal EnableDelayedExpansion
echo(  !T_PROFILE!  v5.3 !T_P6! [fault + breadcrumbs + warn + CARD_TIMES=1 - ~4.6 FPS]
endlocal
call :perfil_equilibrado
call :set_kv "LARP_CARD_TIMES" "1"
call :set_kv "VKD3D_CONFIG" "single_queue,avoid_image_buffer_aliasing,fault,breadcrumbs,nodxr"
call :set_kv "VKD3D_DEBUG" "warn"
call :set_kv "DXVK_LOG_LEVEL" "warn"
goto :eof

:set_kv
set "KEY=%~1"
set "VAL=%~2"
powershell -NoProfile -Command "$p=$env:ENV; $k=$env:KEY; $v=$env:VAL; $L1=[Text.Encoding]::GetEncoding(28591); $CRLF=[string][char]13+[string][char]10; $txt=''; if(Test-Path -LiteralPath $p){ $txt=$L1.GetString([IO.File]::ReadAllBytes($p)) }; $lines=@(); if($txt.Length -gt 0){ $lines=@($txt -split '\r?\n'); if($lines.Count -ge 2 -and $lines[$lines.Count-1] -eq ''){ $lines=@($lines[0..($lines.Count-2)]) } };  $found=$false; for($i=0;$i -lt $lines.Count;$i++){ if($lines[$i] -match ('^'+[regex]::Escape($k)+'=')){ $lines[$i]=($k+'='+$v); $found=$true } }; if(-not $found){ $lines+=($k+'='+$v) }; $out=''; foreach($ln in $lines){ $out+=($ln+$CRLF) }; [IO.File]::WriteAllText($p,$out,$L1)"
goto :eof

REM ========================================================================
REM  AJUSTAR SETTINGS.INI v5.3 (UPSERT REAL EM [picture] E [untested])
REM ========================================================================
:ajustar_settings
call :exigir_jogo_fechado
if errorlevel 1 (call :voltar_menu & goto menu)
if not defined ST_RES call :st_padrao

:menu_config
call :ui_values
cls
echo ========================================================================
setlocal EnableDelayedExpansion
echo(  !T_CFG!  -  !T_CFGHELP!
endlocal
echo ========================================================================
setlocal EnableDelayedExpansion
echo(  [1] !T_STEP! A - !T_RES!   !ST_RES!
echo(  [2] !T_STEP! B - !T_UP!   !UI_UP!
echo(  [3] !T_STEP! C - !T_FG!  !UI_FG!
echo(      !T_GENERATOR!  !UI_GEN!
echo(  [4] !T_STEP! D - !T_QUALITY!   !UI_MODE!
echo(      !T_SHARP! !UI_SHARP!   /   !T_EXPOSURE! !ST_EXP!   /   !T_PRESET! !UI_PRESET!
endlocal
echo.
setlocal EnableDelayedExpansion
echo(  [V] !T_VIEW!
echo(  [R] !T_RESET!
echo(  [A] !T_APPLY!
endlocal
setlocal EnableDelayedExpansion
echo(  [0] !T_BACK!
endlocal
echo ========================================================================
set "C_OP="
set /p "C_OP=%T_CHOOSE% > "
if "%C_OP%"=="0" goto menu
if "%C_OP%"=="1" goto cfg_res
if "%C_OP%"=="2" goto cfg_up
if "%C_OP%"=="3" goto cfg_fg
if "%C_OP%"=="4" goto cfg_qual
if /i "%C_OP%"=="V" goto cfg_ver
if /i "%C_OP%"=="R" call :st_padrao
if /i "%C_OP%"=="A" goto cfg_aplicar
goto menu_config

:st_padrao
set "ST_RES=1280x720"
set "ST_UP=dittosr"
set "ST_MODE=performance"
set "ST_FG=off"
set "ST_FGEN=fsr"
set "ST_SHARP=auto"
set "ST_EXP=0.0"
set "ST_PRESET=Seguro"
goto :eof

:cfg_res
cls
setlocal EnableDelayedExpansion
echo(=== !T_STEP! A - !T_RES! ===
endlocal
echo   [1] 1080p (1920x1080)
echo   [2] 936p  (1664x936)
echo   [3] 720p  (1280x720)
setlocal EnableDelayedExpansion
echo(  [4] !T_OTHERRES! ^(!T_DIMS!^)
endlocal
set "X="
set /p "X=%T_CHOOSE% [1-4] (Enter = %T_KEEP%) > "
if "%X%"=="1" set "ST_RES=1920x1080"
if "%X%"=="2" set "ST_RES=1664x936"
if "%X%"=="3" set "ST_RES=1280x720"
if not "%X%"=="4" goto menu_config
set "X="
echo.
set /p "X=%T_RES% (%T_DIMS%, 1600x900) > "
if not defined X goto menu_config
set X| findstr /r /x "X=[1-9][0-9][0-9]*x[1-9][0-9][0-9]*" >nul
if errorlevel 1 (
setlocal EnableDelayedExpansion
echo([!T_ERR!] !T_BADRES!
endlocal
    call :pausa_curta
) else set "ST_RES=%X%"
goto menu_config

:cfg_up
cls
setlocal EnableDelayedExpansion
echo(=== !T_STEP! B - !T_UP! ===
endlocal
setlocal EnableDelayedExpansion
echo(  [1] !T_DEFAULT!  -  !T_UNCHANGED!
endlocal
setlocal EnableDelayedExpansion
echo(  [2] DLSS  -  !T_RTX!
endlocal
echo   [3] FSR 3.1
echo   [4] DittoSR
setlocal EnableDelayedExpansion
echo(  [5] !T_OFF!
endlocal
set "X="
set /p "X=%T_CHOOSE% [1-5] (Enter = %T_KEEP%) > "
if "%X%"=="1" set "ST_UP="
if "%X%"=="2" set "ST_UP=dlss"
if "%X%"=="3" set "ST_UP=fsr"
if "%X%"=="4" set "ST_UP=dittosr"
if "%X%"=="5" set "ST_UP=off"
goto menu_config

:cfg_fg
cls
setlocal EnableDelayedExpansion
echo(=== !T_STEP! C ^(1/2^) - !T_MULT! ===
endlocal
setlocal EnableDelayedExpansion
echo(  [1] !T_OFF!    [2] 2x    [3] 3x    [4] 4x
endlocal
set "X="
set /p "X=%T_CHOOSE% [1-4] (Enter = %T_KEEP%) > "
if "%X%"=="1" set "ST_FG=off"
if "%X%"=="2" set "ST_FG=2x"
if "%X%"=="3" set "ST_FG=3x"
if "%X%"=="4" set "ST_FG=4x"
echo.
setlocal EnableDelayedExpansion
echo(=== !T_STEP! C ^(2/2^) - !T_GENERATOR! ===
endlocal
setlocal EnableDelayedExpansion
echo(  [1] !T_DEFAULT! - !T_UNCHANGED!
echo(  [2] DLSS ^(!T_ONLYRTX!^)    [3] FSR 3.1    [4] MVFG    [5] Ditto
endlocal
set "X="
set /p "X=%T_CHOOSE% [1-5] (Enter = %T_KEEP%) > "
if "%X%"=="1" set "ST_FGEN="
if "%X%"=="2" set "ST_FGEN=dlss"
if "%X%"=="3" set "ST_FGEN=fsr"
if "%X%"=="4" set "ST_FGEN=mvfg"
if "%X%"=="5" set "ST_FGEN=ditto"
goto menu_config

:cfg_qual
cls
setlocal EnableDelayedExpansion
echo(=== !T_STEP! D ^(1/4^) - !T_QUALITY! ===
echo(  [1] !T_ULTRAQ!    [2] !T_QUALITY!    [3] !T_BALANCED!
echo(  [4] !T_PERF!    [5] !T_ULTRAP!
endlocal
set "X="
set /p "X=%T_CHOOSE% [1-5] (Enter = %T_KEEP%) > "
if "%X%"=="1" set "ST_MODE=ultra quality"
if "%X%"=="2" set "ST_MODE=quality"
if "%X%"=="3" set "ST_MODE=balanced"
if "%X%"=="4" set "ST_MODE=performance"
if "%X%"=="5" set "ST_MODE=ultra performance"
echo.
setlocal EnableDelayedExpansion
echo(=== !T_STEP! D ^(2/4^) - !T_SHARP! ===
echo(  [1] !T_AUTO! - !T_AUTOLIGHT!
echo(  [2] 0.2    [3] 0.5    [4] 1.0
endlocal
set "X="
set /p "X=%T_CHOOSE% [1-4] (Enter = %T_KEEP%) > "
if "%X%"=="1" set "ST_SHARP=auto"
if "%X%"=="2" set "ST_SHARP=0.2"
if "%X%"=="3" set "ST_SHARP=0.5"
if "%X%"=="4" set "ST_SHARP=1"
echo.
setlocal EnableDelayedExpansion
echo(=== !T_STEP! D ^(3/4^) - !T_EXPOSURE! ===
echo(  [1]  0.0  - !T_NEUTRAL!
echo(  [2] -0.25 - !T_EX2!
echo(  [3] -0.50 - !T_EX3!
echo(  [4]  0.25 - !T_EX4!
endlocal
set "X="
set /p "X=%T_CHOOSE% [1-4] (Enter = %T_KEEP%) > "
if "%X%"=="1" set "ST_EXP=0.0"
if "%X%"=="2" set "ST_EXP=-0.25"
if "%X%"=="3" set "ST_EXP=-0.50"
if "%X%"=="4" set "ST_EXP=0.25"
echo.
setlocal EnableDelayedExpansion
echo(=== !T_STEP! D ^(4/4^) - !T_PRESET! - settings.ini ===
echo(  [1] !T_SAFE! v5.3 - !T_RECOMMENDED!
echo(      volumetrics=low, ssro=1, water_lighting=low, ssr=off, GI=low
echo(  [2] !T_VISUAL! v5.2 - !T_HEAVY!
echo(      volumetrics=high, ssro=2, water_lighting=high, ssr=on, GI=medium
endlocal
set "X="
set /p "X=%T_CHOOSE% [1-2] (Enter = %T_KEEP%) > "
if "%X%"=="1" set "ST_PRESET=Seguro"
if "%X%"=="2" set "ST_PRESET=Visual"
goto menu_config

:cfg_ver
cls
for /d %%T in ("%DATA_DIR%\*") do if exist "%%T\settings.ini" (
    set "UI_INI=%%T\settings.ini"
setlocal EnableDelayedExpansion
echo(--- !UI_INI!
endlocal
    findstr /i /r /c:"^ *resolution *=" /c:"^ *upscaler" /c:"^ *frame_" /c:"^ *exposure *=" <"%%T\settings.ini"
)
call :voltar_menu
goto menu_config

:pausa_curta
timeout /t 2 /nobreak >nul 2>&1 || ping -n 3 127.0.0.1 >nul
goto :eof

:cfg_aplicar
call :exigir_jogo_fechado
if errorlevel 1 (call :voltar_menu & goto menu)
set "S_VOL=low"
set "S_SSRO=1"
set "S_WL=low"
set "S_WSSR=off"
set "S_GI=low"
set "S_SHARP=%ST_SHARP%"
if "%ST_SHARP%"=="auto" set "S_SHARP=%LUZ_INI_SHARP%"
if "%ST_PRESET%"=="Visual" (
    set "S_VOL=high"
    set "S_SSRO=2"
    set "S_WL=high"
    set "S_WSSR=on"
    set "S_GI=medium"
)

call :obter_stamp
echo.
setlocal EnableDelayedExpansion
echo(!T_SEARCH! !DATA_DIR!\...
endlocal
set "ACHOU_INI=0"
for /d %%T in ("%DATA_DIR%\*") do (
    if exist "%%T\settings.ini" (
        set "ACHOU_INI=1"
        if not exist "%%T\settings_backup_otimizador.ini" copy /y "%%T\settings.ini" "%%T\settings_backup_otimizador.ini" >nul
        copy /y "%%T\settings.ini" "%%T\settings_backup_%STAMP%.ini" >nul
        set "INI_TARGET=%%T\settings.ini"
        powershell -NoProfile -Command "$p=$env:INI_TARGET; $pic=@{'resolution'='%ST_RES%';'frame_rate'='30';'upscaler_mode'='%ST_MODE%';'upscaler_sharpening'='%S_SHARP%';'frame_generation'='%ST_FG%';'motion_blur'='off';'exposure'='%ST_EXP%';'texture_detail'='2 levels down'}; if($env:ST_UP){ $pic['upscaler']=$env:ST_UP }; if($env:ST_FGEN){ $pic['frame_generator']=$env:ST_FGEN }; $unt=@{'graphics_quality_preset'='0';'directional_shadow_quality'='low';'global_illumination_quality'='%S_GI%';'lighting_quality'='medium';'local_shadow_quality'='low';'shadow_soft_shadows'='low';'shadow_grass_shadows'='low';'shadow_alpha_shadow_quality'='low';'shadow_alpha_tinted_shadows'='off';'shadow_long_shadows'='off';'shadow_particle_shadows'='off';'directional_screen_space_shadow_quality'='0';'world_height_shadow_quality'='1';'ssro_sample_count'='%S_SSRO%';'reflection_quality'='low';'mirror_quality'='low';'rt_directional_shadows'='low';'rt_local_shadows'='low';'rt_lod_light_shadows'='off';'rt_dynamic_shadows'='off';'bvh_quality'='low';'water_quality'='medium';'water_lighting_quality'='%S_WL%';'water_reflection_ssr'='%S_WSSR%';'water_reflection_res_x'='512';'water_reflection_res_y'='256';'water_simulation_quality'='low';'water_surface_wave_sim_quality'='low';'water_tessellation_quality'='low';'volumetrics_quality'='%S_VOL%';'volumetrics_lighting_quality'='low';'volumetrics_raymarch_resolution_unclamped'='off';'timecycle_quality'='low';'lens_flares_screen_res_div_exponent'='2';'async_compute_enabled'='default';'transfer_queues_enabled'='default';'texture_quality'='low';'texture_streaming_quality'='low';'texture_upgrades_a_frame'='2';'people_texture_limit'='low';'people_props_texture_limit'='low';'vehicle_texture_limit'='low';'weapon_texture_limit'='low';'decoration_texture_shift'='0';'pom_quality'='low';'decal_quality'='low';'deepsurface_quality'='low';'subsurface_scatter_quality'='low';'alpha_transmission'='low';'tessellation'='low';'tree_quality'='low';'tree_tessellation_enabled'='off';'imposter_quality'='low';'particle_quality'='low';'fur_display_quality'='low';'hair_simulation_quality'='low';'hair_gpu_memory_budget'='low';'vehicle_hd_count'='0';'small_cull_threshold'='2';'map_msaa'='off';'grass_lod'='0.25';'object_detail_distance'='0.25'}; function Upsert-Section([ref]$arr, [string]$sec, [hashtable]$map){ $lines=@($arr.Value); $seen=@{}; for($i=0;$i -lt $lines.Count;$i++){ $t=$lines[$i].Trim(); if($t -eq '' -or $t.StartsWith(';') -or $t.StartsWith('#') -or $t.StartsWith('[')){ continue }; $eq=$t.IndexOf('='); if($eq -gt 0){ $k=$t.Substring(0,$eq).Trim().ToLower(); if($map.ContainsKey($k)){ $lines[$i]=($k+' = '+$map[$k]); $seen[$k]=$true } } }; $missing=@(); foreach($k in $map.Keys){ if(-not $seen.ContainsKey($k)){ $missing+=($k+' = '+$map[$k]) } }; if($missing.Count -gt 0){ $si=-1; for($i=0;$i -lt $lines.Count;$i++){ if($lines[$i].Trim().ToLower() -eq $sec.ToLower()){ $si=$i; break } }; if($si -ge 0){ $ins=$lines.Count; for($j=$si+1;$j -lt $lines.Count;$j++){ if($lines[$j].Trim().StartsWith('[')){ $ins=$j; break } }; $head=@(); if($ins -gt 0){ $head=$lines[0..($ins-1)] }; $tail=@(); if($ins -lt $lines.Count){ $tail=$lines[$ins..($lines.Count-1)] }; $lines=$head+$missing+$tail } else { $lines+=($sec); $lines+=$missing } }; $arr.Value=$lines }; $L1=[Text.Encoding]::GetEncoding(28591); $CRLF=[string][char]13+[string][char]10; $txt=''; if(Test-Path -LiteralPath $p){ $txt=$L1.GetString([IO.File]::ReadAllBytes($p)) }; $content=@(); if($txt.Length -gt 0){ $content=@($txt -split '\r?\n'); if($content.Count -ge 2 -and $content[$content.Count-1] -eq ''){ $content=@($content[0..($content.Count-2)]) } };  Upsert-Section ([ref]$content) '[picture]' $pic; Upsert-Section ([ref]$content) '[untested]' $unt; $out=''; foreach($ln in $content){ $out+=($ln+$CRLF) }; [IO.File]::WriteAllText($p,$out,$L1)"
set "LOG_LVL=%T_OK%"
set "LOG_MSG=settings.ini - %%T res=%ST_RES% upscaler=%ST_UP%/%ST_MODE% fg=%ST_FG%/%ST_FGEN% exp=%ST_EXP% sharp=%S_SHARP% vol=%S_VOL% ssro=%S_SSRO% wl=%S_WL% ssr=%S_WSSR% gi=%S_GI%"
call :log_op
        set "UI_DIR=%%T"
setlocal EnableDelayedExpansion
echo(  !T_UPDATED!  !UI_DIR!\settings.ini
echo(  !T_BACKUP!  !UI_DIR!\settings_backup_otimizador.ini
echo(  !T_BKTIME!  !UI_DIR!\settings_backup_!STAMP!.ini
echo(  - !ST_RES! / !UI_UP! / !UI_MODE! / FG !UI_FG! / !UI_GEN!
echo(  - !T_SHARP! !S_SHARP! / !T_EXPOSURE! !ST_EXP!
echo(  - !T_PRESET! !UI_PRESET!  GI=!S_GI!, vol=!S_VOL!, ssro=!S_SSRO!, water_lighting=!S_WL!, ssr=!S_WSSR!
echo(  - !T_SHADOWS!  directional=low, soft=low, world_height=1
echo(  - !T_GFX!
echo(  - !T_STABILITY!  async/transfer=default, texture_upgrades=5
endlocal
    )
)
if "%ACHOU_INI%"=="0" (
setlocal EnableDelayedExpansion
echo(  [!T_WARN!] !T_NOINI!
endlocal
)
echo.
if "%CLI_NOPAUSE%"=="0" call :voltar_menu
goto menu

REM ========================================================================
REM  FIM DE ACAO: pelo menu volta com [0]; por linha de comando sai como antes
REM ========================================================================
:fim
if defined MODO_CLI goto fim_cli
call :voltar_menu
goto menu
:fim_cli
if "%CLI_NOPAUSE%"=="0" call :ui_pause
call :ui_cp
exit /b %RC%

:voltar_menu
echo.
choice /c 0 /n /m "[0] %T_BACK% > "
goto :eof

REM ========================================================================
REM  UTILITARIOS
REM ========================================================================
:exigir_jogo_fechado
tasklist /FI "IMAGENAME eq larp.exe" 2>nul | find /I "larp.exe" >nul
if not errorlevel 1 (
setlocal EnableDelayedExpansion
echo([!T_ERR!] !T_STOPGAME!
endlocal
set "LOG_LVL=%T_WARN%"
set "LOG_MSG=%T_STOPGAME%"
call :log_op
    exit /b 1
)
exit /b 0

:obter_stamp
set "STAMP="
for /f "usebackq delims=" %%i in (`powershell -NoProfile -Command "Get-Date -Format yyyy-MM-dd_HH-mm-ss"`) do set "STAMP=%%i"
if not defined STAMP set "STAMP=manual"
goto :eof

:log_op
if not exist "%OPLOG_DIR%" mkdir "%OPLOG_DIR%" 2>nul
powershell -NoProfile -Command "$ts=Get-Date -Format 'yyyy-MM-dd HH:mm:ss'; $line=$ts+' ['+$env:LOG_LVL+'] '+$env:LOG_MSG; Add-Content -LiteralPath $env:OPLOG -Value $line -Encoding UTF8" 2>nul
goto :eof

:energia
net session >nul 2>&1
if errorlevel 1 goto energia_semadmin
powercfg /getactivescheme > "%RUN%\plano_energia_antes.txt"
powercfg /setactive %ALTO%
powercfg /setacvalueindex SCHEME_CURRENT 54533251-82be-4824-96c1-47b60b740d00 893dee8e-2bef-41e0-89c6-b55d0929964c 100
powercfg /setacvalueindex SCHEME_CURRENT 54533251-82be-4824-96c1-47b60b740d00 bc5038f7-23e0-4960-96da-33abaf5935ec 100
powercfg /setacvalueindex SCHEME_CURRENT ee12f906-d277-404b-b6da-e5fa1a576df5 501a4d13-42af-4429-9fd1-a8218c268e20 0
powercfg /setactive %ALTO%
setlocal EnableDelayedExpansion
echo(  !T_POWER!
endlocal
goto :eof
:energia_semadmin
setlocal EnableDelayedExpansion
echo(  [!T_WARN!] !T_ADMIN!
endlocal
goto :eof

:estabilidade
setlocal EnableDelayedExpansion
echo(  [!T_STABILITY!] !T_CHECKDLL!
endlocal
set "ESTAB=%RUN%\estabilidade.txt"
powershell -NoProfile -Command "$out=@(); foreach($n in 'd3d12.dll','d3d12core.dll'){ $p=Join-Path $env:ENGINE $n; if(Test-Path -LiteralPath $p){ $h=(Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLower(); $out+=($n+' SHA256='+$h) } else { $out+=($n+' '+$env:T_ABSENT) } }; $os=Get-CimInstance Win32_OperatingSystem; $out+=($env:T_COMMIT+' (MB)='+[math]::Round($os.TotalVirtualMemorySize/1024,0)); $out | Set-Content -LiteralPath $env:ESTAB -Encoding UTF8"
type "%ESTAB%"
powershell -NoProfile -Command "$l=@(Get-Content -LiteralPath $env:ESTAB | Where-Object { $_.StartsWith($env:T_COMMIT+' (MB)=') }); if($l.Count -gt 0){ $c=[int]($l[0].Split('=')[1]); if($c -lt 40000){ Write-Host ('  ['+$env:T_WARN+'] '+$env:T_COMMIT+' ('+$c+' MB). '+$env:T_LOWMEM) } }"
if not exist "%ENGINE%\d3d12.dll" (
setlocal EnableDelayedExpansion
echo(  [!T_WARN!] !T_MISSINGFILE! - !ENGINE!\d3d12.dll
endlocal
)
goto :eof

:checar
set "GPU=%T_UNKNOWN%"
for /f "usebackq delims=" %%G in (`powershell -NoProfile -Command "(Get-CimInstance Win32_VideoController | Select-Object -First 1).Name"`) do set "GPU=%%G"
setlocal EnableDelayedExpansion
echo(  GPU  !GPU!
endlocal
set "TDR=%T_DEFAULT% (2 s)"
for /f "tokens=3" %%V in ('reg query "HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers" /v TdrDelay 2^>nul') do set "TDR=%%V"
setlocal EnableDelayedExpansion
echo(  TdrDelay  !TDR!
endlocal
if not exist "%ENGINE%\larp.exe" (
setlocal EnableDelayedExpansion
echo(  [!T_WARN!] !T_MISSINGFILE! - !ENGINE!\larp.exe
endlocal
)
if not exist "%ENGINE%\d3d12core.dll" (
setlocal EnableDelayedExpansion
echo(  [!T_WARN!] !T_MISSINGFILE! - !ENGINE!\d3d12core.dll
endlocal
)
if not exist "%ENGINE%\dxgi.dll" (
setlocal EnableDelayedExpansion
echo(  [!T_WARN!] !T_MISSINGFILE! - !ENGINE!\dxgi.dll
endlocal
)
set "ACHOU=0"
for %%P in (obs64.exe obs32.exe RTSS.exe RTSSHooksLoader64.exe Parsec.exe parsecd.exe Discord.exe) do call :checar_proc %%P
if "%ACHOU%"=="0" (
setlocal EnableDelayedExpansion
echo(  !T_NOCONFLICT!
endlocal
)
goto :eof
:checar_proc
tasklist /FI "IMAGENAME eq %~1" 2>nul | find /I "%~1" >nul
if errorlevel 1 goto :eof
set "UI_APP=%~1"
setlocal EnableDelayedExpansion
echo(  [!T_WARN!] !UI_APP! - !T_RUNNING!. !T_CONFLICT!
endlocal
set "ACHOU=1"
goto :eof

:aviso_luz
for /d %%T in ("%DATA_DIR%\*") do if exist "%%T\settings.ini" call :checar_exposicao "%%T\settings.ini"
goto :eof

:auditoria_pre_jogo
echo.
echo  --- Auditoria efetiva pre-jogo ---
echo  DATA_DIR: %DATA_DIR%
powershell -NoProfile -Command "$envf=$env:ENV; $toml=$env:TOML_CFG; $dd=$env:DATA_DIR; $keys=@('LARP_ONE_QUEUE','LARP_COPY_ON_GRAPHICS','LARP_KEPT_MIPS_MB','LARP_LOD_SCALE','LARP_TRAFFIC_DENSITY','LARP_PIPELINE_BACKGROUND_THREADS','LARP_PIPELINE_COLD_THREADS','LARP_FSR_RCAS','LARP_AMBIENT_ROOM','LARP_OPAQUE_STATS','VKD3D_CONFIG'); if(Test-Path -LiteralPath $envf){ $lines=Get-Content -LiteralPath $envf; foreach($k in $keys){ $m=$lines | Where-Object { $_ -match ('^\s*'+[regex]::Escape($k)+'\s*=') } | Select-Object -Last 1; if($m){ Write-Host ('  [ENV] '+$m.Trim()) } } }; $ini=Get-ChildItem -LiteralPath $dd -Directory -ErrorAction SilentlyContinue | ForEach-Object { Join-Path $_.FullName 'settings.ini' } | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1; $tdIni=''; $upIni=''; $umIni=''; $fgIni=''; $fggIni=''; if($ini){ $il=Get-Content -LiteralPath $ini; foreach($l in $il){ if($l -match '^\s*texture_detail\s*=\s*(.+)$'){ $tdIni=$Matches[1].Trim() } elseif($l -match '^\s*upscaler\s*=\s*(.+)$'){ $upIni=$Matches[1].Trim() } elseif($l -match '^\s*upscaler_mode\s*=\s*(.+)$'){ $umIni=$Matches[1].Trim() } elseif($l -match '^\s*frame_generation\s*=\s*(.+)$'){ $fgIni=$Matches[1].Trim() } elseif($l -match '^\s*frame_generator\s*=\s*(.+)$'){ $fggIni=$Matches[1].Trim() } }; Write-Host ('  [INI] texture_detail='+$tdIni+' | upscaler='+$upIni+'/'+$umIni+' | fg='+$fgIni+'/'+$fggIni) }; if(Test-Path -LiteralPath $toml){ $tl=Get-Content -LiteralPath $toml; $tdToml=''; foreach($l in $tl){ if($l -match '^\s*texture_detail\s*=\s*(.+)$'){ $tdToml=$Matches[1].Trim().Trim([char]34) } }; if($tdToml -and $tdIni -and ($tdToml -ne $tdIni)){ Write-Host ('  [AVISO] Divergencia texture_detail: TOML='+$tdToml+' vs settings.ini='+$tdIni+' (o jogo usa settings.ini)') } }"
goto :eof

:checar_exposicao
set "EXP_FILE=%~1"
powershell -NoProfile -Command "$inv=[Globalization.CultureInfo]::InvariantCulture; $l=@(Get-Content -LiteralPath $env:EXP_FILE | Where-Object { $_ -match '^\s*exposure\s*=' }); if($l.Count -gt 0){ $raw=$l[0].Split('=')[1].Trim().TrimStart('+'); [double]$v=0; if([double]::TryParse($raw,[Globalization.NumberStyles]::Float,$inv,[ref]$v)){ if($v -gt 0){ Write-Host ('  ['+$env:T_WARN+'] settings.ini - exposure='+$raw+'. '+$env:T_BRIGHT) } } }"
goto :eof

:copiar_logs
set "DST=%~1"
for %%f in (play.log vkd3d.log larp_dxgi.log preload.log) do if exist "%LOGS%\%%f" copy /y "%LOGS%\%%f" "%DST%\" >nul
if exist "%ENV%" copy /y "%ENV%" "%DST%\" >nul
if exist "%VIS_NEW%" copy /y "%VIS_NEW%" "%DST%\" >nul
if exist "%TC_NEW%" copy /y "%TC_NEW%" "%DST%\" >nul
for /d %%T in ("%DATA_DIR%\*") do if exist "%%T\settings.ini" copy /y "%%T\settings.ini" "%DST%\settings_%%~nxT.ini" >nul
goto :eof

:relatorio
set "DST=%~1"
set "UI_PROFILE=%OPCAO%"
if /i "%OPCAO%"=="salvo" set "UI_PROFILE=[1] %T_SAVED%"
if "%OPCAO%"=="1" set "UI_PROFILE=[2] %T_BALANCED%"
if "%OPCAO%"=="2" set "UI_PROFILE=[3] %T_P3%"
if "%OPCAO%"=="3" set "UI_PROFILE=[4] %T_P4%"
if "%OPCAO%"=="4" set "UI_PROFILE=[5] %T_P5%"
if "%OPCAO%"=="5" set "UI_PROFILE=[6] %T_P6%"
powershell -NoProfile -Command "[Threading.Thread]::CurrentThread.CurrentCulture=[Globalization.CultureInfo]::InvariantCulture; $inv=[Globalization.CultureInfo]::InvariantCulture; $out=@(); $pl=Join-Path $env:LOGS 'play.log'; $vl=Join-Path $env:LOGS 'vkd3d.log'; $out+=$env:T_RAS+'  v5.3  '+$env:UI_PROFILE+' (LUZ_MODO='+$env:LUZ_MODO+')'; if(Test-Path -LiteralPath $pl){ $ms=@(); $pr=@(); $gp=@(); $dr=@(); $bz=@(); $vr=@(); $vbud=0; $br=@(); $dropW=0; $midMs=@(); $midPr=@(); $rcas=$env:T_RNAT; $amb=''; $ambF=''; $ambM=''; $mip=''; $casc=''; $probe=''; $fogp=''; $ct=@{}; $nct=0; $gq=0.0; $w68_rep=$false; $w68_dnt=$false; $w92_rep=$false; $w92_dnt=$false; $skipW=0; Get-Content -LiteralPath $pl | ForEach-Object { $l=$_ -replace '\x1b\[[0-9;]*m',''; if($l -match '([0-9.]+) fps, ([0-9.]+) ms/frame \(([0-9.]+) ms preparing:.*?; ([0-9.]+) ms on the GPU;.*?\), (\d+) draws/frame; dropped per frame: (\d+) without.*?card about (\d+)%% busy'){ $d=[int]$matches[5]; if($d -gt 100){ $m=[double]::Parse($matches[2],$inv); $p=[double]::Parse($matches[3],$inv); $g=[double]::Parse($matches[4],$inv); $ms+=$m; $pr+=$p; $gp+=$g; $dr+=$d; $bz+=[int]$matches[7]; if([int]$matches[6] -gt 0){ $dropW++ }; if($d -ge 3000 -and $d -le 3500){ $midMs+=$m; $midPr+=$p } } }; if($l -match 'card''s own in use (\d+) MB of a budget of (\d+) MB'){ $vr+=[int]$matches[1]; $vbud=[int]$matches[2] }; if($l -match 'barreiras por quadro: (\d+) chamadas Barrier'){ if([int]$matches[1] -gt 100){ $br+=[int]$matches[1] } }; if($l -match 'sharpening:.*filter=\x22([^\x22]+)\x22.*strength=([0-9.]+)'){ $rcas=($matches[1]+' HDR '+$env:T_RFORCE+'='+[math]::Round([double]::Parse($matches[2],$inv),2)) }; if($l -match 'LARP_AMBIENT\) set=([^\s]+)'){ $amb=$matches[1] }; if($l -match 'LARP_AMBIENT_FLOOR\)\s*([^\s]+)'){ $ambF=$matches[1] }; if($l -match 'LARP_AMBIENT_MOST\)\s*([^\s]+)'){ $ambM=$matches[1] }; if($l -match 'LARP_MIP_BIAS:.*offset now ([-0-9.]+)'){ $mip=$matches[1] }; if($l -match 'dir_shadow_num_cascades = (\d+)'){ $casc=$matches[1] }; if($l -match 'reflection_probe_view_distance = ([-0-9.]+)'){ $probe=$matches[1] }; if($l -match 'misc\.fog\.precision = ([-0-9.]+)'){ $fogp=$matches[1] }; if($l -match 'shader replacement skipped: it requires waves narrower'){ $skipW++ }; if($l -match 'shader replaced.*6871d6e4b3ac9a10'){ $w68_rep=$true }; if($l -match 'does not translate.*6871d6e4b3ac9a10'){ $w68_dnt=$true }; if($l -match 'shader replaced.*926c46bab3b86bd6'){ $w92_rep=$true }; if($l -match 'does not translate.*926c46bab3b86bd6'){ $w92_dnt=$true }; if($l -match 'the card''s time by what ran.*?graphics queue ([0-9.]+) ms.*?\): (.*?); the draws of all pipelines'){ $nct++; $gq+=[double]::Parse($matches[1],$inv); ($matches[2] -split '; ') | ForEach-Object { if($_ -match '^(.*) ([0-9.]+) \(([0-9.]+), ([0-9.]+)\)'){ $k=$matches[1]; $ct[$k]=([double]$ct[$k])+[double]::Parse($matches[2],$inv) } } } }; if($ms.Count -gt 0){ $s=$ms|Sort-Object; $p10=$s[[int]($s.Count*0.1)]; $med=$s[[int]($s.Count/2)]; $p90=$s[[int]($s.Count*0.9)]; $ok15=($ms | Where-Object { $_ -le 66.7 } | Measure-Object).Count; $sp=$pr|Sort-Object; $sg=$gp|Sort-Object; $sd=$dr|Sort-Object; $sb=$bz|Sort-Object; $out+=($env:T_RWINDOWS+' (>100 '+$env:T_RDRAWS+') = '+$ms.Count); $out+=($env:T_RFRAME+' ('+$env:T_RMEDIAN+') = '+$med+' ms (~'+[math]::Round(1000/$med,1)+' FPS) | p10: '+$p10+' ms | p90: '+$p90+' ms | '+$env:T_RMAX+' = '+$s[-1]+' ms'); $out+=($env:T_RWINDOWS+' >= 15 FPS (<=66.7 ms) = '+$ok15+'/'+$ms.Count+' | '+$env:T_RDROPS+' = '+$dropW); if($midMs.Count -gt 0){ $sm=$midMs|Sort-Object; $smp=$midPr|Sort-Object; $out+=($env:T_RBAND+' 3000-3500 '+$env:T_RDRAWS+' (n='+$midMs.Count+') = '+$sm[[int]($sm.Count/2)]+' ms | '+$env:T_PREP+' = '+$smp[[int]($smp.Count/2)]+' ms') }; $out+=($env:T_PREP+' ('+$env:T_RMEDIAN+') = '+$sp[[int]($sp.Count/2)]+' ms | '+$env:T_RWAIT+' = '+$sg[[int]($sg.Count/2)]+' ms | '+$env:T_RDRAWS+' = '+$sd[[int]($sd.Count/2)]+' (p90 '+$sd[[int]($sd.Count*0.9)]+') | '+$env:T_RBUSY+' = '+$sb[[int]($sb.Count/2)]+'%%') } else { $out+=$env:T_RNONE }; if($br.Count -gt 0){ $sbr=$br|Sort-Object; $out+=($env:T_RBAR+' ('+$env:T_RMEDIAN+', >100) = '+$sbr[[int]($sbr.Count/2)]) }; if($vr.Count -gt 0){ $sv=$vr|Sort-Object; $out+=($env:T_RPEAK+' = '+$sv[-1]+' MB | '+$env:T_RMEDIAN+' = '+$sv[[int]($sv.Count/2)]+' MB | '+$env:T_RBUDGET+' = '+$vbud+' MB') }; $out+=($env:T_RACTIVE+' - RCAS = '+$rcas+' | '+$env:T_RAMBIENT+' = '+$amb+' (FLOOR='+$ambF+' MOST='+$ambM+') | '+$env:T_PROBE+' = '+$probe+' | '+$env:T_FOG+' = '+$fogp+' | LARP_MIP_BIAS = '+$mip+' | '+$env:T_RCASC+' = '+$casc); $yn=@($env:T_NO,$env:T_YES); $out+=($env:T_RWATER+' 6871d6 - '+$env:T_RREPLACED+'='+$yn[[int]$w68_rep]+' '+$env:T_RDNT+'='+$yn[[int]$w68_dnt]+' | 926c46 - '+$env:T_RREPLACED+'='+$yn[[int]$w92_rep]+' '+$env:T_RDNT+'='+$yn[[int]$w92_dnt]+' | '+$env:T_RSKIP+'='+$skipW); $ref=(Select-String -LiteralPath $pl -SimpleMatch 'refusals' -ErrorAction SilentlyContinue | Measure-Object).Count; $oom=(Select-String -LiteralPath $pl -SimpleMatch 'commit headroom fell below' -ErrorAction SilentlyContinue | Measure-Object).Count; $rm=(Select-String -LiteralPath $pl -SimpleMatch 'device removed' -ErrorAction SilentlyContinue | Measure-Object).Count; $ig=(Select-String -LiteralPath $pl -SimpleMatch 'is not a value of' -ErrorAction SilentlyContinue | Measure-Object).Count; $out+=($env:T_WARN+' - '+$env:T_RREF+' = '+$ref+' | '+$env:T_RHEAD+' <4 GiB = '+$oom+' | '+$env:T_RREMOVED+' = '+$rm+' | '+$env:T_RIGNORED+' = '+$ig); if($nct -gt 0){ $out+=($env:T_RMON+' ('+$nct+'), '+$env:T_RAVG+' '+[math]::Round($gq/$nct,1)+' ms - '+$env:T_WARN+' CARD_TIMES=1 - '+$env:T_LOWER); $ct.GetEnumerator() | Sort-Object Value -Descending | Select-Object -First 10 | ForEach-Object { $out+=('  '+('{0,6:N2}' -f ($_.Value/$nct))+' ms  '+$_.Key) } } }; if(Test-Path -LiteralPath $vl){ $r0=(Select-String -LiteralPath $vl -SimpleMatch 'storage buffers -> vr 0.' -ErrorAction SilentlyContinue | Measure-Object).Count; $r13=(Select-String -LiteralPath $vl -SimpleMatch 'storage buffers -> vr -13.' -ErrorAction SilentlyContinue | Measure-Object).Count; $flt=(Select-String -LiteralPath $vl -SimpleMatch 'VK_ERROR_DEVICE_LOST' -ErrorAction SilentlyContinue | Measure-Object).Count; $clk=(Select-String -LiteralPath $vl -SimpleMatch 'GetClockCalibration' -ErrorAction SilentlyContinue | Measure-Object).Count; $out+=('vkd3d '+$env:T_RRETRY+' '+$env:T_OK+' (vr 0) = '+$r0+' | '+$env:T_RFAIL+' (vr -13) = '+$r13+' | DEVICE_LOST: '+$flt+' | GetClockCalibration (FIXME) = '+$clk) }; $out | Set-Content -LiteralPath (Join-Path $env:DST 'resumo_vulkan.txt') -Encoding UTF8"
goto :eof

:zipar
powershell -NoProfile -Command "Compress-Archive -LiteralPath '%ANTES%','%DEPOIS%' -DestinationPath '%ZIP%' -Force"
goto :eof

:recuperar_env
setlocal EnableDelayedExpansion
echo([!T_INFO!] !T_RECOVERY!
endlocal
call :restaurar_env_temp
goto :eof

:restaurar_env_temp
if not exist "%FLAG%" goto :eof
if exist "%ENV_TMP%" (
    call :copia_atomica "%ENV_TMP%" "%ENV%"
    if not errorlevel 1 (
        del /q "%FLAG%" 2>nul
        del /q "%ENV_TMP%" 2>nul
setlocal EnableDelayedExpansion
echo(  !T_RESTORED!
endlocal
    )
    goto :eof
)
if exist "%ENV_ORIG%" (
    call :copia_atomica "%ENV_ORIG%" "%ENV%"
    if not errorlevel 1 (
        del /q "%FLAG%" 2>nul
setlocal EnableDelayedExpansion
echo(  !T_RESTORED! ^(fallback backup^)
endlocal
    )
    goto :eof
)
del /q "%FLAG%" 2>nul
goto :eof

:nao_apareceu
setlocal EnableDelayedExpansion
echo([!T_WARN!] !T_TIMEOUT!
endlocal
call :copiar_logs "%DEPOIS%"
call :restaurar_env_temp
set "LOG_LVL=%T_WARN%"
set "LOG_MSG=%T_TIMEOUT%"
call :log_op
set "RC=1"
goto fim

:jaaberto
setlocal EnableDelayedExpansion
echo([!T_ERR!] !T_STOPGAME!
endlocal
set "RC=1"
goto fim

:erro_backup
setlocal EnableDelayedExpansion
echo([!T_ERR!] !T_TEMPFAIL!
endlocal
set "LOG_LVL=%T_ERR%"
set "LOG_MSG=%T_TEMPFAIL%"
call :log_op
set "RC=1"
goto fim

:restaurar
call :exigir_jogo_fechado
if errorlevel 1 (
    set "RC=2"
    goto fim
)
call :restaurar_env_temp
if exist "%ENV_ORIG%" (
    call :copia_atomica "%ENV_ORIG%" "%ENV%"
    if errorlevel 1 (
setlocal EnableDelayedExpansion
echo([!T_ERR!] !T_RESTFAIL!
endlocal
set "LOG_LVL=%T_ERR%"
set "LOG_MSG=%T_RESTFAIL%"
call :log_op
    ) else (
setlocal EnableDelayedExpansion
echo(!T_RESTENV!
endlocal
set "LOG_LVL=%T_OK%"
set "LOG_MSG=%T_RESTENV%"
call :log_op
    )
) else (
setlocal EnableDelayedExpansion
echo([!T_INFO!] !T_NOENVBK!
endlocal
)
for /d %%T in ("%DATA_DIR%\*") do (
    if exist "%%T\settings_backup_otimizador.ini" (
        call :copia_atomica "%%T\settings_backup_otimizador.ini" "%%T\settings.ini"
        set "UI_DIR=%%T"
setlocal EnableDelayedExpansion
echo(!T_RESTINI! - !UI_DIR!
endlocal
set "LOG_LVL=%T_OK%"
set "LOG_MSG=%T_RESTINI% - %%T"
call :log_op
    )
)
if not exist "%BKP_AGUA_MAIN%\%W_A%" goto rest_sem_agua
echo.
setlocal EnableDelayedExpansion
echo([!T_WARN!] !T_WATERNOTICE!
endlocal
set "RST_W="
set /p "RST_W=%T_ASKWATER% [%UI_Y%] %T_YES% / [%UI_N%] %T_NO% (Enter = %UI_N%) > "
if /i "%RST_W%"=="S" (
    call :agua_restaurar
) else if /i "%RST_W%"=="%UI_Y%" (
    call :agua_restaurar
)
:rest_sem_agua
net session >nul 2>&1
if not errorlevel 1 (
    powercfg /setactive %EQUIL%
setlocal EnableDelayedExpansion
echo(!T_POWEROK!
endlocal
) else (
setlocal EnableDelayedExpansion
echo([!T_WARN!] !T_ADMINREST!
endlocal
)
set "RC=0"
goto fim

:semlancador
setlocal EnableDelayedExpansion
echo([!T_ERR!] !T_MISSINGFILE! - !LAUNCHER!
endlocal
setlocal EnableDelayedExpansion
echo(!T_PLACEMENT!
endlocal
set "LOG_LVL=%T_ERR%"
set "LOG_MSG=%T_MISSINGFILE% - %LAUNCHER%"
call :log_op
set "RC=1"
goto fim

:semenv
setlocal EnableDelayedExpansion
echo([!T_ERR!] !T_MISSINGFILE! - !ENV!
endlocal
set "LOG_LVL=%T_ERR%"
set "LOG_MSG=%T_MISSINGFILE% - %ENV%"
call :log_op
set "RC=1"
goto fim

:copia_atomica
copy /y "%~1" "%~2.tmp" >nul
if errorlevel 1 exit /b 1
move /y "%~2.tmp" "%~2" >nul
if errorlevel 1 exit /b 1
exit /b 0

:logo
REM Logo de abertura: visivel por EXATAMENTE 5 segundos (sem quebrar com redirecionamento).
cls
echo.
echo                                    #      #
echo                                    ##    ##
echo                                   ####  ####
echo          #####                   ############                   #####
echo         ###############         ##############         ###############
echo        ################################################################
echo         ##############################################################
echo           ##########################################################
echo                 ##### ################################## #####
echo                  ##    ###### ################## ######    ##
echo                          #       ############       #
echo                                     ######
echo.
echo                                BY: @_EUFROST
echo.
echo                          Acontese AMD Legacy - RX 580
echo.
timeout /t 5 /nobreak >nul 2>&1 || ping -n 6 127.0.0.1 >nul
goto :eof
:ui_values
set "UI_UP=%T_DEFAULT%"
if "%ST_UP%"=="dittosr" set "UI_UP=DittoSR"
if "%ST_UP%"=="dlss" set "UI_UP=DLSS"
if "%ST_UP%"=="fsr" set "UI_UP=FSR 3.1"
if "%ST_UP%"=="off" set "UI_UP=%T_OFF%"
set "UI_FG=%ST_FG%"
if "%ST_FG%"=="off" set "UI_FG=%T_OFF%"
set "UI_GEN=%T_DEFAULT%"
if "%ST_FGEN%"=="dlss" set "UI_GEN=DLSS"
if "%ST_FGEN%"=="fsr" set "UI_GEN=FSR 3.1"
if "%ST_FGEN%"=="mvfg" set "UI_GEN=MVFG"
if "%ST_FGEN%"=="ditto" set "UI_GEN=Ditto"
set "UI_SHARP=%ST_SHARP%"
if "%ST_SHARP%"=="auto" set "UI_SHARP=%T_AUTO%"
set "UI_PRESET=%T_SAFE%"
if "%ST_PRESET%"=="Visual" set "UI_PRESET=%T_VISUAL%"
set "UI_MODE=%T_BALANCED%"
if "%ST_MODE%"=="ultra quality" set "UI_MODE=%T_ULTRAQ%"
if "%ST_MODE%"=="quality" set "UI_MODE=%T_QUALITY%"
if "%ST_MODE%"=="performance" set "UI_MODE=%T_PERF%"
if "%ST_MODE%"=="ultra performance" set "UI_MODE=%T_ULTRAP%"
goto :eof

:ui_pause
echo(%T_KEY%
pause >nul
goto :eof

:ui_cp
if defined UI_OLD_CP chcp %UI_OLD_CP% <nul >nul 2>&1
goto :eof

:carregar_idioma
set "IDIOMA=pt"
set "UI_LANG_FILE="
if exist "%CFG%" for /f "tokens=2 delims==" %%A in ('findstr /i /r /x /c:"IDIOMA=[a-z][a-z]" ^<"%CFG%" 2^>nul') do (
    for %%L in (pt en es fr it tr ru) do if /i "%%A"=="%%L" (
        set "IDIOMA=%%L"
        set "UI_LANG_FILE=1"
    )
)
:ui_activate
call :lang_%IDIOMA%
title Acontese AMD Legacy - %T_TITLE% v5.3 - RX 580 - @_EUFROST
goto :eof

:escolher_idioma
cls
echo ========================================================================
if defined UI_LANG_FILE echo   %T_LANGUAGE%
if defined UI_LANG_FILE echo ========================================================================
echo   [1] Português (Brasil)
echo   [2] English
echo   [3] Español
echo   [4] Français
echo   [5] Italiano
echo   [6] Türkçe
echo   [7] Русский
echo ========================================================================
set "IDI_OPT="
if defined UI_LANG_FILE (
    set /p "IDI_OPT=%T_CHOOSE% [1-7] (Enter = 1) > "
) else (
    set /p "IDI_OPT=[1-7] (Enter = 1) > "
)
set "IDIOMA=pt"
if "%IDI_OPT%"=="2" set "IDIOMA=en"
if "%IDI_OPT%"=="3" set "IDIOMA=es"
if "%IDI_OPT%"=="4" set "IDIOMA=fr"
if "%IDI_OPT%"=="5" set "IDIOMA=it"
if "%IDI_OPT%"=="6" set "IDIOMA=tr"
if "%IDI_OPT%"=="7" set "IDIOMA=ru"
call :ui_activate
set "UI_LANG_FILE=1"
2>nul >"%CFG%" echo IDIOMA=%IDIOMA%
findstr /x /c:"IDIOMA=%IDIOMA%" 2>nul <"%CFG%" >nul
if errorlevel 1 (
    echo [%T_WARN%] %T_LANGFAIL%
    call :ui_pause
)
goto :eof

:trocar_idioma
call :escolher_idioma
goto menu

:lang_pt
set "UI_Y=S"
set "UI_N=N"
set "T_TITLE=Otimizador Vulkan"
set "T_SUB=Água com Wave64 integrado e controle de luz em interiores"
set "T_FOLDER=Pasta"
set "T_LIGHT=Luz em interiores"
set "T_START=INICIAR"
set "T_CONFIG=CONFIGURAR"
set "T_M1=Verificar ou restaurar"
set "T_M2=Jogar com um perfil"
set "T_M3=Gravar o perfil Equilibrado para iniciar pelo .exe"
set "T_M4=Luz em interiores e controle de excesso de brilho [3 níveis]"
set "T_LANGUAGE=Idioma"
set "T_M6=Configurações e testes antes de jogar"
set "T_EXIT=Sair"
set "T_CHOOSE=Escolha"
set "T_KEEP=manter valor"
set "T_BACK=Voltar ao menu principal"
set "T_KEY=Pressione uma tecla para continuar."
set "T_UNEXPECTED=O otimizador parou. Fotografe as mensagens acima."
set "T_LANGFAIL=Não foi possível salvar o idioma. A escolha vale só nesta sessão."
set "T_ERR=ERRO"
set "T_WARN=AVISO"
set "T_INFO=INFO"
set "T_OK=OK"
set "T_ABSENT=AUSENTE"
set "T_MAINT=VERIFICAÇÃO E RESTAURAÇÃO"
set "T_AUDIT=Verificar arquivos, SHA-256 e processos sem alterar o jogo"
set "T_RESTORE=Restaurar configurações e cópias, com opção de restaurar shaders"
set "T_PROFILES=PERFIS DE JOGO"
set "T_SAVED=Perfil salvo"
set "T_P1=Inicia o .exe sem aplicar um novo perfil"
set "T_BALANCED=Equilibrado"
set "T_RECOMMENDED=Recomendado"
set "T_P2A=Sombras de contato leves"
set "T_P2B=1 cascata a 0.55, low_res 0.70, névoa 0.25/0.15, sondas 12 [4]"
set "T_P2C=Filas padrão e 5 atualizações de textura por quadro"
set "T_P2D=Luz pelo menu [4], valores padrão"
set "T_P3=Qualidade com 2 cascatas"
set "T_P3A=Use se [2] mantiver menos de 60 ms"
set "T_P3B=2 cascatas, low_res 0.75, sondas 30, névoa 0.50/0.30"
set "T_P4=Turbo estrito de 60 ms"
set "T_P4A=Se [2] passar de 67 ms na cidade densa"
set "T_P4B=Sem contato, 1 cascata 0.45/0.80, sondas 8, névoa 0.20/0.12"
set "T_P4C=Tráfego e pedestres"
set "T_P5=Medição da GPU por etapa"
set "T_P5A=Mede cada etapa em ms. Sem GetClockCalibration, a RX 580 perde FPS."
set "T_P6=Diagnóstico detalhado"
set "T_P6A=Use só em testes curtos de falhas ou travamentos."
set "T_CFG=CONFIGURAÇÕES E TESTES"
set "T_CFGHELP=Nada é gravado antes de [A]."
set "T_STEP=Etapa"
set "T_RES=Resolução"
set "T_UP=Reconstrução de imagem"
set "T_FG=Geração de quadros"
set "T_GENERATOR=Gerador"
set "T_QUALITY=Qualidade"
set "T_SHARP=Nitidez"
set "T_EXPOSURE=Exposição"
set "T_PRESET=Predefinição"
set "T_VIEW=Ver os valores atuais de settings.ini sem alterar"
set "T_RESET=Retomar a seleção recomendada"
set "T_APPLY=Aplicar em settings.ini e criar cópia de segurança"
set "T_DEFAULT=Padrão"
set "T_OFF=Desligado"
set "T_AUTO=Automático"
set "T_SAFE=Seguro"
set "T_VISUAL=Visual"
set "T_OTHERRES=Outra resolução aceita pelo inicializador"
set "T_DIMS=LARGURAxALTURA"
set "T_BADRES=Formato inválido. Use, por exemplo, 1600x900."
set "T_UNCHANGED=Mantém o valor atual de settings.ini"
set "T_RTX=Exige NVIDIA RTX. Incompatível com a RX 580."
set "T_ONLYRTX=só RTX"
set "T_MULT=Multiplicador de quadros"
set "T_ULTRAQ=Ultraqualidade"
set "T_PERF=Desempenho"
set "T_ULTRAP=Ultradesempenho"
set "T_AUTOLIGHT=Segue o nível de luz do menu [4]"
set "T_NEUTRAL=Valor neutro recomendado"
set "T_EX2=Reduz o brilho excessivo em interiores"
set "T_EX3=Redução extra se o interior ainda estiver claro demais"
set "T_EX4=Clareia cenas noturnas escuras demais"
set "T_HEAVY=Exige mais da GPU"
set "T_SEARCH=Procurando settings.ini em"
set "T_UPDATED=Atualizado"
set "T_BACKUP=Cópia original"
set "T_BKTIME=Cópia com data e hora"
set "T_SHADOWS=Sombras otimizadas"
set "T_GFX=Água, espelhos e partículas em nível médio. Água em 512x256."
set "T_STABILITY=Estabilidade"
set "T_NOINI=Nenhum settings.ini encontrado."
set "T_LIGHTINGTITLE=LUZ EM INTERIORES E CONTROLE DE BRILHO"
set "T_CURRENT=Atual"
set "T_LIGHT1=Padrão seguro"
set "T_LIGHT2=Redução leve do brilho em interiores"
set "T_LIGHT3=Mais luz e nitidez"
set "T_LOWER=Reduz os FPS"
set "T_TESTED=No PC de teste"
set "T_LIGHTER=A queda é maior nas cenas leves."
set "T_LIGHTSAVED=Iluminação salva"
set "T_SAVEFAIL=Falha ao gravar a configuração"
set "T_WRITABLE=Confira se você pode gravar nesta pasta."
set "T_NOBACK=Cópia original principal não encontrada"
set "T_SNAPSHOTS=Cópias disponíveis em"
set "T_MISSINGBK=Arquivo ausente na cópia"
set "T_WATERSTART=Restaurando os shaders de água originais de"
set "T_WATERDONE=Shaders de água originais restaurados."
set "T_WATERSTATUS=Estado dos shaders de água"
set "T_PRESENT=PRESENTE"
set "T_READHASH=Falha ao ler SHA-256 pelo PowerShell"
set "T_PATCHED=CORRIGIDO"
set "T_OTHERHASH=OUTRO HASH"
set "T_MISSINGFILE=Arquivo ausente"
set "T_MISMATCH=SHA-256 divergente"
set "T_EXPECTED=Esperado"
set "T_OBTAINED=Obtido"
set "T_VERIFIED=SHA-256 verificado"
set "T_BKCREATED=Cópia criada em"
set "T_AUDITHEAD=VERIFICAÇÃO ANTES DE JOGAR"
set "T_READONLY=Somente leitura"
set "T_LAUNCHER=Inicializador"
set "T_FOUND=Encontrado"
set "T_FALLBACK=Alternativa"
set "T_RUNNING=em execução"
set "T_CLOSED=fechado"
set "T_NOOVERLAY=Nenhuma sobreposição conhecida ativa."
set "T_AUDITDONE=Verificação concluída. Nenhum arquivo do jogo foi alterado."
set "T_BEFORE=Salvando o estado anterior em"
set "T_FIXED=Perfil Equilibrado v5.3 gravado em rx580_env.txt"
set "T_ONCE=Use [6] uma vez para atualizar settings.ini para a v5.3."
set "T_UNDO=Para restaurar, use [1] e depois [2]."
set "T_S1=Verificando hardware, TDR, água e processos conflitantes..."
set "T_S2=Ajustando o plano de energia..."
set "T_S3=Gerando ajustes da v5.3 e aplicando o perfil..."
set "T_S4=Abrindo o inicializador. Clique em Jogar e mantenha esta janela aberta."
set "T_S5=Jogo fechado. Coletando métricas e restaurando rx580_env.txt..."
set "T_WARN5=O perfil [5] ativa LARP_CARD_TIMES=1."
set "T_WARN5B=Sem GetClockCalibration no vkd3d-proton da RX 580, os FPS podem cair."
set "T_WARN6=O perfil [6] ativa"
set "T_MEASURED=No teste, o desempenho caiu de 14,1 para cerca de 4,6 FPS."
set "T_PREP=Preparação"
set "T_CAPTURE=Captura"
set "T_FRAMES=Destino dos quadros"
set "T_REMIND=LEMBRETES"
set "T_REM1=Depois de [6], não selecione um perfil pronto no inicializador."
set "T_REM2=Não altere texture_detail nem aumente stream_budget acima de 3000 MB."
set "T_REM3=Trocar DittoSR e FSR durante o jogo pode aumentar a VRAM e causar falhas."
set "T_WAIT=Aguardando o motor larp.exe..."
set "T_MOTOR=Motor em execução com prioridade alta."
set "T_TEST=Teste a água, um interior e uma área urbana densa. Depois feche o jogo."
set "T_DONE=Sessão concluída. Resumo"
set "T_PACKAGE=Pacote gerado"
set "T_GENERATED=Gerado"
set "T_MODE=Modo"
set "T_FOG=Névoa"
set "T_PROBE=Sondas"
set "T_NOTKEY=Chave ausente na base"
set "T_PROFILE=Perfil"
set "T_CASCADE=1 cascata"
set "T_STAMPCOST=As medições de tempo reduzem o desempenho."
set "T_POWER=Alto desempenho. CPU a 100%%, economia de energia PCIe desativada."
set "T_ADMIN=Execute como administrador para aplicar o plano Alto desempenho."
set "T_CHECKDLL=Verificando DLLs e limite de memória do Windows sem mudar os gráficos..."
set "T_COMMIT=Limite de memória comprometida do Windows"
set "T_LOWMEM=Limite baixo. Feche navegadores e programas pesados para evitar falta de memória."
set "T_UNKNOWN=Desconhecida"
set "T_NOCONFLICT=Nenhum conflito detectado com Vulkan ou sobreposições."
set "T_CONFLICT=Feche o programa para evitar interferência no Vulkan e queda de FPS."
set "T_BRIGHT=Risco de brilho excessivo em interiores. Em [6], use 0.0, -0.25 ou -0.50."
set "T_RECOVERY=Restaurando rx580_env.txt de uma sessão interrompida..."
set "T_RESTORED=rx580_env.txt voltou ao estado anterior à sessão."
set "T_TIMEOUT=larp.exe não iniciou em 4 minutos. Restaurando rx580_env.txt..."
set "T_STOPGAME=larp.exe está em execução. Feche o jogo antes de continuar."
set "T_TEMPFAIL=Falha ao criar cópia temporária de rx580_env.txt."
set "T_RESTFAIL=Falha ao restaurar rx580_env.txt. Feche larp.exe e tente de novo."
set "T_RESTENV=rx580_env.txt restaurado da cópia original."
set "T_NOENVBK=Ainda não há uma cópia original de rx580_env.txt."
set "T_RESTINI=settings.ini restaurado"
set "T_WATERNOTICE=O .exe novo já inclui a correção. Restaure apenas se quiser os shaders antigos."
set "T_ASKWATER=Restaurar também os shaders de água originais?"
set "T_YES=Sim"
set "T_NO=Não"
set "T_POWEROK=Plano de energia Equilibrado restaurado."
set "T_ADMINREST=Execute como administrador para restaurar o plano Equilibrado."
set "T_PLACEMENT=Coloque este .bat em AconteseAMDLegacy, ao lado de rx580_env.txt."
set "T_RAS=Perfil usado"
set "T_RNAT=Desligado ou nativo"
set "T_RFORCE=Intensidade"
set "T_RWINDOWS=Amostras em jogo"
set "T_RDRAWS=chamadas de desenho"
set "T_RMEDIAN=Mediana"
set "T_RFRAME=Tempo por quadro"
set "T_RMAX=Máximo"
set "T_RDROPS=Amostras com descartes de pipeline"
set "T_RBAND=Faixa comparável"
set "T_RWAIT=Espera da GPU"
set "T_RBUSY=Uso da GPU"
set "T_RNONE=Sem amostras de jogo em play.log."
set "T_RBAR=Barreiras por quadro"
set "T_RPEAK=Pico de VRAM"
set "T_RBUDGET=Orçamento"
set "T_RACTIVE=Ajustes ativos"
set "T_RAMBIENT=Luz ambiente"
set "T_RCASC=Cascatas"
set "T_RWATER=Água"
set "T_RREPLACED=Substituído"
set "T_RDNT=Falha de tradução"
set "T_RSKIP=Omissões de Wave32"
set "T_RREF=Recusas de carregamento"
set "T_RREMOVED=Dispositivo removido"
set "T_RIGNORED=Ajustes ignorados"
set "T_RMON=Relatórios da GPU"
set "T_RAVG=Média"
set "T_RRETRY=Novas tentativas"
set "T_RFAIL=Falhas"
set "T_LOGBEGIN=Início da sessão"
set "T_LOGEND=Fim da sessão"
set "T_RHEAD=Margem de memória comprometida"
goto :eof

:lang_en
set "UI_Y=Y"
set "UI_N=N"
set "T_TITLE=Vulkan Optimizer"
set "T_SUB=Built-in Wave64 water fix and indoor lighting controls"
set "T_FOLDER=Folder"
set "T_LIGHT=Indoor lighting"
set "T_START=START"
set "T_CONFIG=SETUP"
set "T_M1=Check or restore"
set "T_M2=Play with a profile"
set "T_M3=Save the Balanced profile for direct .exe launches"
set "T_M4=Indoor lighting and highlight control [3 levels]"
set "T_LANGUAGE=Language"
set "T_M6=Settings and tests before playing"
set "T_EXIT=Exit"
set "T_CHOOSE=Choose"
set "T_KEEP=keep current value"
set "T_BACK=Back to main menu"
set "T_KEY=Press any key to continue."
set "T_UNEXPECTED=The optimizer stopped unexpectedly. Take a photo of the messages above."
set "T_LANGFAIL=Could not save the language. It will apply to this session only."
set "T_ERR=ERROR"
set "T_WARN=WARNING"
set "T_INFO=INFO"
set "T_OK=OK"
set "T_ABSENT=MISSING"
set "T_MAINT=CHECK AND RESTORE"
set "T_AUDIT=Check files, SHA-256 and processes without changing the game"
set "T_RESTORE=Restore settings and backups, optionally restore shaders"
set "T_PROFILES=GAME PROFILES"
set "T_SAVED=Saved profile"
set "T_P1=Launch the .exe without applying a new profile"
set "T_BALANCED=Balanced"
set "T_RECOMMENDED=Recommended"
set "T_P2A=Subtle contact shadows"
set "T_P2B=1 cascade at 0.55, low_res 0.70, fog 0.25/0.15, probes 12 [4]"
set "T_P2C=Default queues and 5 texture upgrades per frame"
set "T_P2D=Lighting in menu [4], defaults"
set "T_P3=Quality with 2 cascades"
set "T_P3A=Use if [2] stays below 60 ms per frame"
set "T_P3B=2 cascades, low_res 0.75, probes 30, fog 0.50/0.30"
set "T_P4=Strict 60 ms Turbo"
set "T_P4A=Use if [2] exceeds 67 ms in dense urban areas"
set "T_P4B=No contact shadows, 1 cascade 0.45/0.80, probes 8, fog 0.20/0.12"
set "T_P4C=Traffic and pedestrians"
set "T_P5=GPU timing per pass"
set "T_P5A=Times each pass in ms. Without GetClockCalibration the RX 580 loses FPS."
set "T_P6=Detailed diagnostics"
set "T_P6A=Use only for brief tests of errors or crashes."
set "T_CFG=SETTINGS AND TESTS"
set "T_CFGHELP=Nothing is saved until you press [A]."
set "T_STEP=Step"
set "T_RES=Resolution"
set "T_UP=Upscaling"
set "T_FG=Frame generation"
set "T_GENERATOR=Generator"
set "T_QUALITY=Quality"
set "T_SHARP=Sharpness"
set "T_EXPOSURE=Exposure"
set "T_PRESET=Preset"
set "T_VIEW=View current settings.ini values without editing"
set "T_RESET=Reset selection to recommended values"
set "T_APPLY=Back up settings.ini and apply changes"
set "T_DEFAULT=Default"
set "T_OFF=Off"
set "T_AUTO=Automatic"
set "T_SAFE=Safe"
set "T_VISUAL=Visuals"
set "T_OTHERRES=Another resolution supported by the launcher"
set "T_DIMS=WIDTHxHEIGHT"
set "T_BADRES=Invalid format. Try 1600x900."
set "T_UNCHANGED=Keeps the current value in settings.ini"
set "T_RTX=Requires NVIDIA RTX. Unavailable on the RX 580."
set "T_ONLYRTX=RTX only"
set "T_MULT=Frame multiplier"
set "T_ULTRAQ=Ultra quality"
set "T_PERF=Performance"
set "T_ULTRAP=Ultra performance"
set "T_AUTOLIGHT=Follows the lighting level in menu [4]"
set "T_NEUTRAL=Recommended neutral value"
set "T_EX2=Reduces blown highlights indoors"
set "T_EX3=Further reduction if interiors are still too bright"
set "T_EX4=Brightens overly dark night scenes"
set "T_HEAVY=Higher GPU load"
set "T_SEARCH=Looking for settings.ini in"
set "T_UPDATED=Updated"
set "T_BACKUP=Original backup"
set "T_BKTIME=Timestamped backup"
set "T_SHADOWS=Optimized shadows"
set "T_GFX=Medium water, mirrors and particles. Water at 512x256."
set "T_STABILITY=Stability"
set "T_NOINI=No settings.ini files found."
set "T_LIGHTINGTITLE=INDOOR LIGHTING AND HIGHLIGHT CONTROL"
set "T_CURRENT=Current"
set "T_LIGHT1=Safe defaults"
set "T_LIGHT2=Mild indoor highlight reduction"
set "T_LIGHT3=More light and sharpness"
set "T_LOWER=Reduces FPS"
set "T_TESTED=On the test PC"
set "T_LIGHTER=The drop is greater in less demanding scenes."
set "T_LIGHTSAVED=Lighting saved"
set "T_SAVEFAIL=Could not save the configuration"
set "T_WRITABLE=Check that you can write to this folder."
set "T_NOBACK=Main original backup not found"
set "T_SNAPSHOTS=Backups available in"
set "T_MISSINGBK=Missing file in backup"
set "T_WATERSTART=Restoring original water shaders from"
set "T_WATERDONE=Original water shaders restored."
set "T_WATERSTATUS=Water shader status"
set "T_PRESENT=PRESENT"
set "T_READHASH=Could not read SHA-256 with PowerShell"
set "T_PATCHED=PATCHED"
set "T_OTHERHASH=OTHER HASH"
set "T_MISSINGFILE=File missing"
set "T_MISMATCH=SHA-256 mismatch"
set "T_EXPECTED=Expected"
set "T_OBTAINED=Actual"
set "T_VERIFIED=SHA-256 verified"
set "T_BKCREATED=Backup created on"
set "T_AUDITHEAD=PRE-LAUNCH CHECK"
set "T_READONLY=Read-only"
set "T_LAUNCHER=Launcher"
set "T_FOUND=Found"
set "T_FALLBACK=Fallback"
set "T_RUNNING=running"
set "T_CLOSED=closed"
set "T_NOOVERLAY=No known overlays running."
set "T_AUDITDONE=Check complete. No game files were changed."
set "T_BEFORE=Saving the previous state in"
set "T_FIXED=Balanced v5.3 profile saved to rx580_env.txt"
set "T_ONCE=Use [6] once to update settings.ini for v5.3."
set "T_UNDO=To restore, choose [1] then [2]."
set "T_S1=Checking hardware, TDR, water shaders and conflicting apps..."
set "T_S2=Adjusting the power plan..."
set "T_S3=Generating v5.3 overrides and applying the profile..."
set "T_S4=Starting the launcher. Click Play and keep this window open."
set "T_S5=Game closed. Collecting metrics and restoring rx580_env.txt..."
set "T_WARN5=Profile [5] enables LARP_CARD_TIMES=1."
set "T_WARN5B=Without GetClockCalibration in vkd3d-proton on the RX 580, FPS may drop."
set "T_WARN6=Profile [6] enables"
set "T_MEASURED=In testing, performance fell from 14.1 to about 4.6 FPS."
set "T_PREP=Preparation"
set "T_CAPTURE=Capture"
set "T_FRAMES=Frame destination"
set "T_REMIND=REMINDERS"
set "T_REM1=After [6], do not select a preset profile in the launcher."
set "T_REM2=Do not change texture_detail or raise stream_budget above 3000 MB."
set "T_REM3=Switching DittoSR and FSR during play can raise VRAM use and cause crashes."
set "T_WAIT=Waiting for the larp.exe engine..."
set "T_MOTOR=Engine running at high priority."
set "T_TEST=Test water, an indoor area and a busy city scene. Then close the game."
set "T_DONE=Session complete. Summary"
set "T_PACKAGE=Package created"
set "T_GENERATED=Generated"
set "T_MODE=Mode"
set "T_FOG=Fog"
set "T_PROBE=Probes"
set "T_NOTKEY=Key missing from source"
set "T_PROFILE=Profile"
set "T_CASCADE=1 cascade"
set "T_STAMPCOST=Timestamps add overhead."
set "T_POWER=High performance. CPU at 100%%, PCIe power saving off."
set "T_ADMIN=Run as administrator to apply the High performance power plan."
set "T_CHECKDLL=Checking DLLs and Windows commit limit without changing graphics..."
set "T_COMMIT=Windows commit limit"
set "T_LOWMEM=Low limit. Close browsers and heavy apps to avoid running out of memory."
set "T_UNKNOWN=Unknown"
set "T_NOCONFLICT=No Vulkan or overlay conflicts detected."
set "T_CONFLICT=Close this app to prevent Vulkan conflicts and FPS drops."
set "T_BRIGHT=Indoor highlights may clip. In [6], use 0.0, -0.25 or -0.50."
set "T_RECOVERY=Restoring rx580_env.txt from an interrupted session..."
set "T_RESTORED=rx580_env.txt was restored to its pre-session state."
set "T_TIMEOUT=larp.exe did not start within 4 minutes. Restoring rx580_env.txt..."
set "T_STOPGAME=larp.exe is running. Close the game before continuing."
set "T_TEMPFAIL=Could not create a temporary backup of rx580_env.txt."
set "T_RESTFAIL=Could not restore rx580_env.txt. Close larp.exe and try again."
set "T_RESTENV=rx580_env.txt restored from its original backup."
set "T_NOENVBK=There is no original backup of rx580_env.txt yet."
set "T_RESTINI=settings.ini restored"
set "T_WATERNOTICE=The new .exe includes the fix. Restore only if you want the old shaders."
set "T_ASKWATER=Restore the original water shaders too?"
set "T_YES=Yes"
set "T_NO=No"
set "T_POWEROK=Balanced power plan restored."
set "T_ADMINREST=Run as administrator to restore the Balanced power plan."
set "T_PLACEMENT=Place this .bat in AconteseAMDLegacy next to rx580_env.txt."
set "T_RAS=Profile used"
set "T_RNAT=Off or native"
set "T_RFORCE=Strength"
set "T_RWINDOWS=Gameplay samples"
set "T_RDRAWS=draw calls"
set "T_RMEDIAN=Median"
set "T_RFRAME=Frame time"
set "T_RMAX=Maximum"
set "T_RDROPS=Samples with pipeline drops"
set "T_RBAND=Comparable range"
set "T_RWAIT=GPU wait"
set "T_RBUSY=GPU usage"
set "T_RNONE=No gameplay samples in play.log."
set "T_RBAR=Barriers per frame"
set "T_RPEAK=Peak VRAM"
set "T_RBUDGET=Budget"
set "T_RACTIVE=Active settings"
set "T_RAMBIENT=Ambient light"
set "T_RCASC=Cascades"
set "T_RWATER=Water"
set "T_RREPLACED=Replaced"
set "T_RDNT=Translation failed"
set "T_RSKIP=Wave32 skips"
set "T_RREF=Streaming refusals"
set "T_RREMOVED=Device removed"
set "T_RIGNORED=Ignored settings"
set "T_RMON=GPU reports"
set "T_RAVG=Average"
set "T_RRETRY=Retries"
set "T_RFAIL=Failures"
set "T_LOGBEGIN=Session started"
set "T_LOGEND=Session ended"
set "T_RHEAD=Commit headroom"
goto :eof

:lang_es
set "UI_Y=S"
set "UI_N=N"
set "T_TITLE=Optimizador Vulkan"
set "T_SUB=Corrección Wave64 del agua y control de luz en interiores"
set "T_FOLDER=Carpeta"
set "T_LIGHT=Luz en interiores"
set "T_START=INICIAR"
set "T_CONFIG=CONFIGURAR"
set "T_M1=Comprobar o restaurar"
set "T_M2=Jugar con un perfil"
set "T_M3=Guardar el perfil Equilibrado para iniciar desde el .exe"
set "T_M4=Luz en interiores y control del exceso de brillo [3 niveles]"
set "T_LANGUAGE=Idioma"
set "T_M6=Ajustes y pruebas antes de jugar"
set "T_EXIT=Salir"
set "T_CHOOSE=Elegir"
set "T_KEEP=conservar el valor"
set "T_BACK=Volver al menú principal"
set "T_KEY=Pulsa una tecla para continuar."
set "T_UNEXPECTED=El optimizador se detuvo. Haz una foto de los mensajes anteriores."
set "T_LANGFAIL=No se pudo guardar el idioma. Solo se usará en esta sesión."
set "T_ERR=ERROR"
set "T_WARN=AVISO"
set "T_INFO=INFO"
set "T_OK=OK"
set "T_ABSENT=FALTA"
set "T_MAINT=COMPROBACIÓN Y RESTAURACIÓN"
set "T_AUDIT=Comprobar archivos, SHA-256 y procesos sin modificar el juego"
set "T_RESTORE=Restaurar ajustes y copias, con opción de restaurar sombreadores"
set "T_PROFILES=PERFILES DE JUEGO"
set "T_SAVED=Perfil guardado"
set "T_P1=Inicia el .exe sin aplicar un perfil nuevo"
set "T_BALANCED=Equilibrado"
set "T_RECOMMENDED=Recomendado"
set "T_P2A=Sombras de contacto suaves"
set "T_P2B=1 cascada a 0.55, low_res 0.70, niebla 0.25/0.15, sondas 12 [4]"
set "T_P2C=Colas por defecto, 5 mejoras de textura por fotograma"
set "T_P2D=Luz en el menú [4], valores predeterminados"
set "T_P3=Calidad con 2 cascadas"
set "T_P3A=Úsalo si [2] baja de 60 ms por fotograma"
set "T_P3B=2 cascadas, low_res 0.75, sondas 30, niebla 0.50/0.30"
set "T_P4=Turbo estricto de 60 ms"
set "T_P4A=Si [2] supera 67 ms en zonas urbanas densas"
set "T_P4B=Sin sombras de contacto, 1 cascada 0.45/0.80, sondas 8, niebla 0.20/0.12"
set "T_P4C=Tráfico y peatones"
set "T_P5=Medición de GPU por pasada"
set "T_P5A=Mide en ms. Sin GetClockCalibration bajan los FPS en la RX 580."
set "T_P6=Diagnóstico detallado"
set "T_P6A=Úsalo solo para pruebas breves de errores o bloqueos."
set "T_CFG=AJUSTES Y PRUEBAS"
set "T_CFGHELP=Nada se guarda hasta pulsar [A]."
set "T_STEP=Paso"
set "T_RES=Resolución"
set "T_UP=Reescalado"
set "T_FG=Generación de fotogramas"
set "T_GENERATOR=Generador"
set "T_QUALITY=Calidad"
set "T_SHARP=Nitidez"
set "T_EXPOSURE=Exposición"
set "T_PRESET=Preajuste"
set "T_VIEW=Ver los valores de settings.ini sin modificarlos"
set "T_RESET=Restablecer la selección recomendada"
set "T_APPLY=Crear una copia de settings.ini y aplicar los cambios"
set "T_DEFAULT=Predeterminado"
set "T_OFF=Desactivado"
set "T_AUTO=Automático"
set "T_SAFE=Seguro"
set "T_VISUAL=Gráficos"
set "T_OTHERRES=Otra resolución admitida por el lanzador"
set "T_DIMS=ANCHOxALTO"
set "T_BADRES=Formato no válido. Prueba con 1600x900."
set "T_UNCHANGED=Conserva el valor actual de settings.ini"
set "T_RTX=Requiere NVIDIA RTX. Incompatible con la RX 580."
set "T_ONLYRTX=solo RTX"
set "T_MULT=Multiplicador de fotogramas"
set "T_ULTRAQ=Calidad ultra"
set "T_PERF=Rendimiento"
set "T_ULTRAP=Rendimiento ultra"
set "T_AUTOLIGHT=Usa el nivel de luz del menú [4]"
set "T_NEUTRAL=Valor neutro recomendado"
set "T_EX2=Reduce la sobreexposición en interiores"
set "T_EX3=Reducción extra si los interiores siguen demasiado claros"
set "T_EX4=Aclara escenas nocturnas demasiado oscuras"
set "T_HEAVY=Mayor carga de GPU"
set "T_SEARCH=Buscando settings.ini en"
set "T_UPDATED=Actualizado"
set "T_BACKUP=Copia original"
set "T_BKTIME=Copia con fecha y hora"
set "T_SHADOWS=Sombras optimizadas"
set "T_GFX=Agua, espejos y partículas en nivel medio. Agua a 512x256."
set "T_STABILITY=Estabilidad"
set "T_NOINI=No se encontró ningún settings.ini."
set "T_LIGHTINGTITLE=LUZ INTERIOR Y CONTROL DEL BRILLO"
set "T_CURRENT=Actual"
set "T_LIGHT1=Ajuste seguro"
set "T_LIGHT2=Reducción leve del brillo en interiores"
set "T_LIGHT3=Más luz y nitidez"
set "T_LOWER=Reduce los FPS"
set "T_TESTED=En el PC de prueba"
set "T_LIGHTER=La caída es mayor en las escenas menos exigentes."
set "T_LIGHTSAVED=Iluminación guardada"
set "T_SAVEFAIL=No se pudo guardar la configuración"
set "T_WRITABLE=Comprueba que puedes escribir en esta carpeta."
set "T_NOBACK=No se encontró la copia original principal"
set "T_SNAPSHOTS=Copias disponibles en"
set "T_MISSINGBK=Falta un archivo en la copia"
set "T_WATERSTART=Restaurando los sombreadores de agua originales desde"
set "T_WATERDONE=Se restauraron los sombreadores de agua originales."
set "T_WATERSTATUS=Estado de los sombreadores de agua"
set "T_PRESENT=PRESENTE"
set "T_READHASH=No se pudo leer el SHA-256 con PowerShell"
set "T_PATCHED=CORREGIDO"
set "T_OTHERHASH=OTRO HASH"
set "T_MISSINGFILE=Falta el archivo"
set "T_MISMATCH=SHA-256 distinto"
set "T_EXPECTED=Esperado"
set "T_OBTAINED=Obtenido"
set "T_VERIFIED=SHA-256 verificado"
set "T_BKCREATED=Copia creada el"
set "T_AUDITHEAD=COMPROBACIÓN ANTES DE JUGAR"
set "T_READONLY=Solo lectura"
set "T_LAUNCHER=Lanzador"
set "T_FOUND=Encontrado"
set "T_FALLBACK=Alternativa"
set "T_RUNNING=en ejecución"
set "T_CLOSED=cerrado"
set "T_NOOVERLAY=Ninguna superposición conocida en ejecución."
set "T_AUDITDONE=Comprobación terminada. No se modificaron archivos del juego."
set "T_BEFORE=Guardando el estado anterior en"
set "T_FIXED=Perfil Equilibrado v5.3 guardado en rx580_env.txt"
set "T_ONCE=Usa [6] una vez para actualizar settings.ini a v5.3."
set "T_UNDO=Para restaurar, elige [1] y luego [2]."
set "T_S1=Comprobando hardware, TDR, agua y procesos en conflicto..."
set "T_S2=Ajustando el plan de energía..."
set "T_S3=Generando ajustes de v5.3 y aplicando el perfil..."
set "T_S4=Abriendo el lanzador. Pulsa Jugar y mantén abierta esta ventana."
set "T_S5=Juego cerrado. Recopilando métricas y restaurando rx580_env.txt..."
set "T_WARN5=El perfil [5] activa LARP_CARD_TIMES=1."
set "T_WARN5B=Sin GetClockCalibration en vkd3d-proton para la RX 580 pueden bajar los FPS."
set "T_WARN6=El perfil [6] activa"
set "T_MEASURED=En la prueba, el rendimiento bajó de 14,1 a unos 4,6 FPS."
set "T_PREP=Preparación"
set "T_CAPTURE=Captura"
set "T_FRAMES=Destino de los fotogramas"
set "T_REMIND=RECORDATORIOS"
set "T_REM1=Después de [6], no elijas un perfil predefinido en el lanzador."
set "T_REM2=No cambies texture_detail ni subas stream_budget por encima de 3000 MB."
set "T_REM3=Cambiar entre DittoSR y FSR al jugar puede aumentar el uso de VRAM y causar fallos."
set "T_WAIT=Esperando al motor larp.exe..."
set "T_MOTOR=Motor en ejecución con prioridad alta."
set "T_TEST=Prueba el agua, un interior y una zona urbana densa. Después cierra el juego."
set "T_DONE=Sesión finalizada. Resumen"
set "T_PACKAGE=Paquete generado"
set "T_GENERATED=Generado"
set "T_MODE=Modo"
set "T_FOG=Niebla"
set "T_PROBE=Sondas"
set "T_NOTKEY=Falta la clave en el archivo base"
set "T_PROFILE=Perfil"
set "T_CASCADE=1 cascada"
set "T_STAMPCOST=Medir los tiempos reduce el rendimiento."
set "T_POWER=Alto rendimiento. CPU al 100%%, ahorro de energía PCIe desactivado."
set "T_ADMIN=Ejecuta como administrador para aplicar el plan de alto rendimiento."
set "T_CHECKDLL=Comprobando DLL y memoria comprometida de Windows sin cambiar los gráficos..."
set "T_COMMIT=Límite de memoria comprometida de Windows"
set "T_LOWMEM=Límite bajo. Cierra navegadores y aplicaciones pesadas para no agotar la memoria."
set "T_UNKNOWN=Desconocida"
set "T_NOCONFLICT=No se detectaron conflictos con Vulkan ni superposiciones."
set "T_CONFLICT=Cierra la aplicación para evitar conflictos con Vulkan y pérdida de FPS."
set "T_BRIGHT=Posible sobreexposición interior. En [6] usa 0.0, -0.25 o -0.50."
set "T_RECOVERY=Restaurando rx580_env.txt de una sesión interrumpida..."
set "T_RESTORED=rx580_env.txt volvió al estado anterior a la sesión."
set "T_TIMEOUT=larp.exe no arrancó en 4 minutos. Restaurando rx580_env.txt..."
set "T_STOPGAME=larp.exe está en ejecución. Cierra el juego antes de continuar."
set "T_TEMPFAIL=No se pudo crear una copia temporal de rx580_env.txt."
set "T_RESTFAIL=No se pudo restaurar rx580_env.txt. Cierra larp.exe y vuelve a intentarlo."
set "T_RESTENV=rx580_env.txt restaurado desde la copia original."
set "T_NOENVBK=Todavía no hay una copia original de rx580_env.txt."
set "T_RESTINI=settings.ini restaurado"
set "T_WATERNOTICE=El nuevo .exe ya incluye la corrección. Restaura solo si quieres los sombreadores antiguos."
set "T_ASKWATER=¿Restaurar también los sombreadores de agua originales?"
set "T_YES=Sí"
set "T_NO=No"
set "T_POWEROK=Plan de energía Equilibrado restaurado."
set "T_ADMINREST=Ejecuta como administrador para restaurar el plan Equilibrado."
set "T_PLACEMENT=Coloca este .bat en AconteseAMDLegacy junto a rx580_env.txt."
set "T_RAS=Perfil utilizado"
set "T_RNAT=Desactivado o nativo"
set "T_RFORCE=Intensidad"
set "T_RWINDOWS=Muestras en juego"
set "T_RDRAWS=llamadas de dibujo"
set "T_RMEDIAN=Mediana"
set "T_RFRAME=Tiempo por fotograma"
set "T_RMAX=Máximo"
set "T_RDROPS=Muestras con descartes de canalización"
set "T_RBAND=Intervalo comparable"
set "T_RWAIT=Espera de GPU"
set "T_RBUSY=Uso de GPU"
set "T_RNONE=No hay muestras de juego en play.log."
set "T_RBAR=Barreras por fotograma"
set "T_RPEAK=Pico de VRAM"
set "T_RBUDGET=Presupuesto"
set "T_RACTIVE=Ajustes activos"
set "T_RAMBIENT=Luz ambiental"
set "T_RCASC=Cascadas"
set "T_RWATER=Agua"
set "T_RREPLACED=Sustituido"
set "T_RDNT=Fallo de traducción"
set "T_RSKIP=Omisiones de Wave32"
set "T_RREF=Rechazos de carga"
set "T_RREMOVED=Dispositivo retirado"
set "T_RIGNORED=Ajustes omitidos"
set "T_RMON=Informes de GPU"
set "T_RAVG=Media"
set "T_RRETRY=Reintentos"
set "T_RFAIL=Fallos"
set "T_LOGBEGIN=Inicio de sesión"
set "T_LOGEND=Fin de sesión"
set "T_RHEAD=Margen de memoria comprometida"
goto :eof

:lang_fr
set "UI_Y=O"
set "UI_N=N"
set "T_TITLE=Optimiseur Vulkan"
set "T_SUB=Correctif Wave64 pour l’eau et réglage de la lumière intérieure"
set "T_FOLDER=Dossier"
set "T_LIGHT=Éclairage intérieur"
set "T_START=DÉMARRER"
set "T_CONFIG=RÉGLAGES"
set "T_M1=Vérifier ou restaurer"
set "T_M2=Jouer avec un profil"
set "T_M3=Enregistrer le profil Équilibré pour le lancement par le .exe"
set "T_M4=Éclairage intérieur et réduction de la surexposition [3 niveaux]"
set "T_LANGUAGE=Langue"
set "T_M6=Réglages et tests avant de jouer"
set "T_EXIT=Quitter"
set "T_CHOOSE=Choisir"
set "T_KEEP=garder la valeur"
set "T_BACK=Retour au menu principal"
set "T_KEY=Appuyez sur une touche pour continuer."
set "T_UNEXPECTED=L’optimiseur s’est arrêté. Photographiez les messages ci-dessus."
set "T_LANGFAIL=Impossible d’enregistrer la langue. Elle ne servira que pour cette session."
set "T_ERR=ERREUR"
set "T_WARN=ATTENTION"
set "T_INFO=INFO"
set "T_OK=OK"
set "T_ABSENT=ABSENT"
set "T_MAINT=VÉRIFICATION ET RESTAURATION"
set "T_AUDIT=Vérifier les fichiers, les SHA-256 et les processus sans modifier le jeu"
set "T_RESTORE=Restaurer les réglages et les sauvegardes, shaders en option"
set "T_PROFILES=PROFILS DE JEU"
set "T_SAVED=Profil enregistré"
set "T_P1=Lance le .exe sans appliquer de nouveau profil"
set "T_BALANCED=Équilibré"
set "T_RECOMMENDED=Recommandé"
set "T_P2A=Ombres de contact légères"
set "T_P2B=1 cascade à 0.55, low_res 0.70, brouillard 0.25/0.15, sondes 12 [4]"
set "T_P2C=Files par défaut, 5 améliorations de texture par image"
set "T_P2D=Éclairage au menu [4], valeurs par défaut"
set "T_P3=Qualité avec 2 cascades"
set "T_P3A=Si [2] reste sous les 60 ms par image"
set "T_P3B=2 cascades, low_res 0.75, sondes 30, brouillard 0.50/0.30"
set "T_P4=Turbo strict à 60 ms"
set "T_P4A=Si [2] dépasse 67 ms en zone urbaine dense"
set "T_P4B=Sans ombres de contact, 1 cascade 0.45/0.80, sondes 8, brume 0.20/0.12"
set "T_P4C=Circulation et piétons"
set "T_P5=Mesure du temps GPU par passe"
set "T_P5A=Mesure en ms. Sans GetClockCalibration, la RX 580 perd des FPS."
set "T_P6=Diagnostic approfondi"
set "T_P6A=Uniquement pour de courts tests de plantage."
set "T_CFG=RÉGLAGES ET TESTS"
set "T_CFGHELP=Rien ne sera enregistré avant d’appuyer sur [A]."
set "T_STEP=Étape"
set "T_RES=Résolution"
set "T_UP=Mise à l’échelle"
set "T_FG=Génération d’images"
set "T_GENERATOR=Générateur"
set "T_QUALITY=Qualité"
set "T_SHARP=Netteté"
set "T_EXPOSURE=Exposition"
set "T_PRESET=Préréglage"
set "T_VIEW=Consulter les valeurs de settings.ini sans les modifier"
set "T_RESET=Rétablir les valeurs recommandées"
set "T_APPLY=Sauvegarder settings.ini et appliquer les modifications"
set "T_DEFAULT=Par défaut"
set "T_OFF=Désactivé"
set "T_AUTO=Automatique"
set "T_SAFE=Sûr"
set "T_VISUAL=Rendu"
set "T_OTHERRES=Autre résolution acceptée par le lanceur"
set "T_DIMS=LARGEURxHAUTEUR"
set "T_BADRES=Format incorrect. Essayez 1600x900."
set "T_UNCHANGED=Conserve la valeur de settings.ini"
set "T_RTX=Nécessite une NVIDIA RTX. Incompatible avec la RX 580."
set "T_ONLYRTX=RTX uniquement"
set "T_MULT=Multiplicateur d’images"
set "T_ULTRAQ=Ultra qualité"
set "T_PERF=Performances"
set "T_ULTRAP=Ultra performances"
set "T_AUTOLIGHT=Suit le niveau d’éclairage du menu [4]"
set "T_NEUTRAL=Valeur neutre recommandée"
set "T_EX2=Réduit la surexposition à l’intérieur"
set "T_EX3=Réduction supplémentaire si l’intérieur reste trop clair"
set "T_EX4=Éclaircit les scènes nocturnes trop sombres"
set "T_HEAVY=Charge GPU accrue"
set "T_SEARCH=Recherche de settings.ini dans"
set "T_UPDATED=Mis à jour"
set "T_BACKUP=Copie d’origine"
set "T_BKTIME=Copie horodatée"
set "T_SHADOWS=Ombres optimisées"
set "T_GFX=Eau, miroirs et particules au niveau moyen. Eau en 512x256."
set "T_STABILITY=Stabilité"
set "T_NOINI=Aucun fichier settings.ini trouvé."
set "T_LIGHTINGTITLE=ÉCLAIRAGE INTÉRIEUR ET HAUTES LUMIÈRES"
set "T_CURRENT=Actuel"
set "T_LIGHT1=Réglage prudent"
set "T_LIGHT2=Légère réduction de la surexposition intérieure"
set "T_LIGHT3=Plus de lumière et de netteté"
set "T_LOWER=Réduit les FPS"
set "T_TESTED=Sur le PC de test"
set "T_LIGHTER=La baisse est plus forte dans les scènes légères."
set "T_LIGHTSAVED=Éclairage enregistré"
set "T_SAVEFAIL=Impossible d’enregistrer les réglages"
set "T_WRITABLE=Vérifiez vos droits d’écriture dans ce dossier."
set "T_NOBACK=Copie d’origine principale introuvable"
set "T_SNAPSHOTS=Copies disponibles dans"
set "T_MISSINGBK=Fichier manquant dans la copie"
set "T_WATERSTART=Restauration des shaders d’eau d’origine depuis"
set "T_WATERDONE=Shaders d’eau d’origine restaurés."
set "T_WATERSTATUS=État des shaders d’eau"
set "T_PRESENT=PRÉSENT"
set "T_READHASH=Échec de la lecture du SHA-256 via PowerShell"
set "T_PATCHED=CORRIGÉ"
set "T_OTHERHASH=AUTRE EMPREINTE"
set "T_MISSINGFILE=Fichier manquant"
set "T_MISMATCH=SHA-256 différent"
set "T_EXPECTED=Attendu"
set "T_OBTAINED=Obtenu"
set "T_VERIFIED=SHA-256 vérifié"
set "T_BKCREATED=Copie créée le"
set "T_AUDITHEAD=VÉRIFICATION AVANT LE JEU"
set "T_READONLY=Lecture seule"
set "T_LAUNCHER=Lanceur"
set "T_FOUND=Trouvé"
set "T_FALLBACK=Solution de repli"
set "T_RUNNING=en cours"
set "T_CLOSED=fermé"
set "T_NOOVERLAY=Aucune surcouche connue active."
set "T_AUDITDONE=Vérification terminée. Aucun fichier du jeu modifié."
set "T_BEFORE=Enregistrement de l’état initial dans"
set "T_FIXED=Profil Équilibré v5.3 enregistré dans rx580_env.txt"
set "T_ONCE=Utilisez [6] une fois pour adapter settings.ini à la v5.3."
set "T_UNDO=Pour restaurer, choisissez [1] puis [2]."
set "T_S1=Vérification du matériel, du TDR, de l’eau et des conflits..."
set "T_S2=Réglage du mode d’alimentation..."
set "T_S3=Création des réglages v5.3 et application du profil..."
set "T_S4=Ouverture du lanceur. Cliquez sur Jouer et laissez cette fenêtre ouverte."
set "T_S5=Jeu fermé. Collecte des mesures et restauration de rx580_env.txt..."
set "T_WARN5=Le profil [5] active LARP_CARD_TIMES=1."
set "T_WARN5B=Sans GetClockCalibration dans vkd3d-proton sur RX 580, les FPS peuvent chuter."
set "T_WARN6=Le profil [6] active"
set "T_MEASURED=Pendant le test, la fréquence est passée de 14,1 à environ 4,6 FPS."
set "T_PREP=Préparation"
set "T_CAPTURE=Capture"
set "T_FRAMES=Dossier des images"
set "T_REMIND=RAPPELS"
set "T_REM1=Après [6], ne choisissez pas de profil prédéfini dans le lanceur."
set "T_REM2=Ne modifiez pas texture_detail et limitez stream_budget à 3000 MB."
set "T_REM3=Passer de DittoSR à FSR en jeu peut saturer la VRAM et faire planter le jeu."
set "T_WAIT=En attente du moteur larp.exe..."
set "T_MOTOR=Moteur lancé en priorité haute."
set "T_TEST=Testez l’eau, un intérieur et une ville dense, puis fermez le jeu."
set "T_DONE=Session terminée. Bilan"
set "T_PACKAGE=Archive créée"
set "T_GENERATED=Généré"
set "T_MODE=Mode"
set "T_FOG=Brouillard"
set "T_PROBE=Sondes"
set "T_NOTKEY=Clé absente de la base"
set "T_PROFILE=Profil"
set "T_CASCADE=1 cascade"
set "T_STAMPCOST=L’horodatage réduit les performances."
set "T_POWER=Performances élevées. CPU à 100%%, économie PCIe désactivée."
set "T_ADMIN=Lancez en administrateur pour activer le mode Performances élevées."
set "T_CHECKDLL=Vérification des DLL et de la mémoire engagée sans changer le rendu..."
set "T_COMMIT=Limite de mémoire engagée de Windows"
set "T_LOWMEM=Limite basse. Fermez les navigateurs et les applications gourmandes en mémoire."
set "T_UNKNOWN=Inconnue"
set "T_NOCONFLICT=Aucun conflit détecté avec Vulkan ou les surcouches."
set "T_CONFLICT=Fermez l’application pour éviter les conflits Vulkan et les baisses de FPS."
set "T_BRIGHT=Risque de surexposition en intérieur. Dans [6], utilisez 0.0, -0.25 ou -0.50."
set "T_RECOVERY=Restauration de rx580_env.txt après une interruption..."
set "T_RESTORED=rx580_env.txt a retrouvé son état initial."
set "T_TIMEOUT=larp.exe ne s’est pas lancé en 4 minutes. Restauration de rx580_env.txt..."
set "T_STOPGAME=larp.exe est en cours. Fermez le jeu avant de continuer."
set "T_TEMPFAIL=Impossible de créer une copie temporaire de rx580_env.txt."
set "T_RESTFAIL=Échec de restauration de rx580_env.txt. Fermez larp.exe et réessayez."
set "T_RESTENV=rx580_env.txt restauré à partir de la copie d’origine."
set "T_NOENVBK=Pas encore de copie d’origine de rx580_env.txt."
set "T_RESTINI=settings.ini restauré"
set "T_WATERNOTICE=Le nouveau .exe contient le correctif. Restaurez seulement pour reprendre les anciens shaders."
set "T_ASKWATER=Restaurer aussi les shaders d’eau d’origine ?"
set "T_YES=Oui"
set "T_NO=Non"
set "T_POWEROK=Mode d’alimentation Équilibré restauré."
set "T_ADMINREST=Lancez en administrateur pour rétablir le mode Équilibré."
set "T_PLACEMENT=Placez ce .bat dans AconteseAMDLegacy, à côté de rx580_env.txt."
set "T_RAS=Profil utilisé"
set "T_RNAT=Désactivé ou natif"
set "T_RFORCE=Intensité"
set "T_RWINDOWS=Échantillons en jeu"
set "T_RDRAWS=appels de dessin"
set "T_RMEDIAN=Médiane"
set "T_RFRAME=Temps par image"
set "T_RMAX=Maximum"
set "T_RDROPS=Échantillons avec pertes de pipeline"
set "T_RBAND=Plage comparable"
set "T_RWAIT=Attente GPU"
set "T_RBUSY=Utilisation GPU"
set "T_RNONE=Aucun échantillon de jeu dans play.log."
set "T_RBAR=Barrières par image"
set "T_RPEAK=Pic de VRAM"
set "T_RBUDGET=Budget"
set "T_RACTIVE=Réglages actifs"
set "T_RAMBIENT=Lumière ambiante"
set "T_RCASC=Cascades"
set "T_RWATER=Eau"
set "T_RREPLACED=Remplacé"
set "T_RDNT=Échec de traduction"
set "T_RSKIP=Passes Wave32 ignorées"
set "T_RREF=Chargements refusés"
set "T_RREMOVED=Périphérique retiré"
set "T_RIGNORED=Réglages ignorés"
set "T_RMON=Rapports GPU"
set "T_RAVG=Moyenne"
set "T_RRETRY=Nouvelles tentatives"
set "T_RFAIL=Échecs"
set "T_LOGBEGIN=Début de session"
set "T_LOGEND=Fin de session"
set "T_RHEAD=Marge de mémoire engagée"
goto :eof

:lang_it
set "UI_Y=S"
set "UI_N=N"
set "T_TITLE=Ottimizzatore Vulkan"
set "T_SUB=Correzione Wave64 per l’acqua e controllo della luce interna"
set "T_FOLDER=Cartella"
set "T_LIGHT=Illuminazione interna"
set "T_START=AVVIO"
set "T_CONFIG=IMPOSTAZIONI"
set "T_M1=Verifica o ripristina"
set "T_M2=Gioca con un profilo"
set "T_M3=Salva il profilo Bilanciato per l’avvio dal file .exe"
set "T_M4=Luce interna e controllo della sovraesposizione [3 livelli]"
set "T_LANGUAGE=Lingua"
set "T_M6=Impostazioni e prove prima di giocare"
set "T_EXIT=Esci"
set "T_CHOOSE=Scegli"
set "T_KEEP=mantieni il valore"
set "T_BACK=Torna al menu principale"
set "T_KEY=Premi un tasto per continuare."
set "T_UNEXPECTED=L’ottimizzatore si è arrestato. Fotografa i messaggi qui sopra."
set "T_LANGFAIL=Lingua non salvata. La scelta vale solo per questa sessione."
set "T_ERR=ERRORE"
set "T_WARN=AVVISO"
set "T_INFO=INFO"
set "T_OK=OK"
set "T_ABSENT=ASSENTE"
set "T_MAINT=VERIFICA E RIPRISTINO"
set "T_AUDIT=Verifica file, SHA-256 e processi senza modificare il gioco"
set "T_RESTORE=Ripristina impostazioni e copie, con ripristino facoltativo degli shader"
set "T_PROFILES=PROFILI DI GIOCO"
set "T_SAVED=Profilo salvato"
set "T_P1=Avvia il file .exe senza applicare un nuovo profilo"
set "T_BALANCED=Bilanciato"
set "T_RECOMMENDED=Consigliato"
set "T_P2A=Ombre di contatto leggere"
set "T_P2B=1 cascata a 0.55, low_res 0.70, nebbia 0.25/0.15, sonde 12 [4]"
set "T_P2C=Code standard, 5 aggiornamenti texture per fotogramma"
set "T_P2D=Luce nel menu [4], valori predefiniti"
set "T_P3=Qualità con 2 cascate"
set "T_P3A=Se [2] resta sotto i 60 ms"
set "T_P3B=2 cascate, low_res 0.75, sonde 30, nebbia 0.50/0.30"
set "T_P4=Turbo rigoroso a 60 ms"
set "T_P4A=Se [2] supera 67 ms in aree urbane dense"
set "T_P4B=Senza ombre di contatto, 1 cascata 0.45/0.80, sonde 8, nebbia 0.20/0.12"
set "T_P4C=Traffico e pedoni"
set "T_P5=Tempi GPU per passaggio"
set "T_P5A=Misura in ms. Senza GetClockCalibration la RX 580 perde FPS."
set "T_P6=Diagnostica approfondita"
set "T_P6A=Usa solo per brevi prove in caso di errori o blocchi."
set "T_CFG=IMPOSTAZIONI E PROVE"
set "T_CFGHELP=Nessuna modifica fino alla pressione di [A]."
set "T_STEP=Fase"
set "T_RES=Risoluzione"
set "T_UP=Ridimensionamento"
set "T_FG=Generazione fotogrammi"
set "T_GENERATOR=Generatore"
set "T_QUALITY=Qualità"
set "T_SHARP=Nitidezza"
set "T_EXPOSURE=Esposizione"
set "T_PRESET=Preimpostazione"
set "T_VIEW=Mostra i valori di settings.ini senza modificarli"
set "T_RESET=Ripristina i valori consigliati"
set "T_APPLY=Crea una copia di settings.ini e applica le modifiche"
set "T_DEFAULT=Predefinito"
set "T_OFF=Disattivato"
set "T_AUTO=Automatico"
set "T_SAFE=Sicuro"
set "T_VISUAL=Grafica"
set "T_OTHERRES=Altra risoluzione supportata dal programma di avvio"
set "T_DIMS=LARGHEZZAxALTEZZA"
set "T_BADRES=Formato non valido. Prova 1600x900."
set "T_UNCHANGED=Mantiene il valore attuale in settings.ini"
set "T_RTX=Richiede una NVIDIA RTX. Incompatibile con RX 580."
set "T_ONLYRTX=solo RTX"
set "T_MULT=Moltiplicatore fotogrammi"
set "T_ULTRAQ=Qualità ultra"
set "T_PERF=Prestazioni"
set "T_ULTRAP=Prestazioni ultra"
set "T_AUTOLIGHT=Segue il livello di luce del menu [4]"
set "T_NEUTRAL=Valore neutro consigliato"
set "T_EX2=Riduce la sovraesposizione negli interni"
set "T_EX3=Riduce ancora la luce se gli interni sono troppo chiari"
set "T_EX4=Schiarisce le scene notturne troppo scure"
set "T_HEAVY=Carico GPU maggiore"
set "T_SEARCH=Ricerca di settings.ini in"
set "T_UPDATED=Aggiornato"
set "T_BACKUP=Copia originale"
set "T_BKTIME=Copia con data e ora"
set "T_SHADOWS=Ombre ottimizzate"
set "T_GFX=Acqua, specchi e particelle a livello medio. Acqua a 512x256."
set "T_STABILITY=Stabilità"
set "T_NOINI=Nessun file settings.ini trovato."
set "T_LIGHTINGTITLE=LUCE INTERNA E CONTROLLO DELLE ALTE LUCI"
set "T_CURRENT=Attuale"
set "T_LIGHT1=Valori sicuri"
set "T_LIGHT2=Lieve riduzione della sovraesposizione interna"
set "T_LIGHT3=Più luce e nitidezza"
set "T_LOWER=Riduce gli FPS"
set "T_TESTED=Sul PC di prova"
set "T_LIGHTER=Il calo è maggiore nelle scene meno impegnative."
set "T_LIGHTSAVED=Illuminazione salvata"
set "T_SAVEFAIL=Impossibile salvare le impostazioni"
set "T_WRITABLE=Verifica i permessi di scrittura nella cartella."
set "T_NOBACK=Copia originale principale non trovata"
set "T_SNAPSHOTS=Copie disponibili in"
set "T_MISSINGBK=File mancante nella copia"
set "T_WATERSTART=Ripristino degli shader originali dell’acqua da"
set "T_WATERDONE=Shader originali dell’acqua ripristinati."
set "T_WATERSTATUS=Stato degli shader dell’acqua"
set "T_PRESENT=PRESENTE"
set "T_READHASH=Lettura SHA-256 con PowerShell non riuscita"
set "T_PATCHED=CORRETTO"
set "T_OTHERHASH=HASH DIVERSO"
set "T_MISSINGFILE=File mancante"
set "T_MISMATCH=SHA-256 diverso"
set "T_EXPECTED=Previsto"
set "T_OBTAINED=Ottenuto"
set "T_VERIFIED=SHA-256 verificato"
set "T_BKCREATED=Copia creata il"
set "T_AUDITHEAD=VERIFICA PRIMA DELL’AVVIO"
set "T_READONLY=Sola lettura"
set "T_LAUNCHER=Programma di avvio"
set "T_FOUND=Trovato"
set "T_FALLBACK=Alternativa"
set "T_RUNNING=in esecuzione"
set "T_CLOSED=chiuso"
set "T_NOOVERLAY=Nessuna sovrimpressione nota attiva."
set "T_AUDITDONE=Verifica completata. Nessun file di gioco modificato."
set "T_BEFORE=Salvataggio dello stato precedente in"
set "T_FIXED=Profilo Bilanciato v5.3 salvato in rx580_env.txt"
set "T_ONCE=Usa [6] una volta per aggiornare settings.ini alla v5.3."
set "T_UNDO=Per ripristinare, scegli [1] e poi [2]."
set "T_S1=Verifica di hardware, TDR, acqua e processi in conflitto..."
set "T_S2=Regolazione del piano energetico..."
set "T_S3=Preparazione delle modifiche v5.3 e applicazione del profilo..."
set "T_S4=Avvio in corso. Premi Gioca e lascia aperta questa finestra."
set "T_S5=Gioco chiuso. Raccolta dati e ripristino di rx580_env.txt..."
set "T_WARN5=Il profilo [5] abilita LARP_CARD_TIMES=1."
set "T_WARN5B=Senza GetClockCalibration in vkd3d-proton su RX 580 gli FPS possono calare."
set "T_WARN6=Il profilo [6] abilita"
set "T_MEASURED=Nella prova le prestazioni sono scese da 14,1 a circa 4,6 FPS."
set "T_PREP=Preparazione"
set "T_CAPTURE=Acquisizione"
set "T_FRAMES=Destinazione dei fotogrammi"
set "T_REMIND=PROMEMORIA"
set "T_REM1=Dopo [6] non scegliere un profilo predefinito nel programma di avvio."
set "T_REM2=Non modificare texture_detail e non superare 3000 MB in stream_budget."
set "T_REM3=Cambiare tra DittoSR e FSR in gioco può aumentare l’uso di VRAM e causare blocchi."
set "T_WAIT=In attesa del motore larp.exe..."
set "T_MOTOR=Motore in esecuzione con priorità alta."
set "T_TEST=Prova l’acqua, un interno e una zona urbana densa. Poi chiudi il gioco."
set "T_DONE=Sessione conclusa. Riepilogo"
set "T_PACKAGE=Archivio creato"
set "T_GENERATED=Generato"
set "T_MODE=Modalità"
set "T_FOG=Nebbia"
set "T_PROBE=Sonde"
set "T_NOTKEY=Chiave assente nel file di base"
set "T_PROFILE=Profilo"
set "T_CASCADE=1 cascata"
set "T_STAMPCOST=Le misure dei tempi riducono le prestazioni."
set "T_POWER=Prestazioni elevate. CPU al 100%%, risparmio PCIe disattivato."
set "T_ADMIN=Avvia come amministratore per attivare Prestazioni elevate."
set "T_CHECKDLL=Controllo delle DLL e della memoria impegnata senza cambiare la grafica..."
set "T_COMMIT=Limite di memoria impegnata di Windows"
set "T_LOWMEM=Limite basso. Chiudi browser e applicazioni pesanti per evitare di esaurire la memoria."
set "T_UNKNOWN=Sconosciuta"
set "T_NOCONFLICT=Nessun conflitto rilevato con Vulkan o sovrimpressioni."
set "T_CONFLICT=Chiudi il programma per evitare conflitti con Vulkan e cali di FPS."
set "T_BRIGHT=Rischio di sovraesposizione negli interni. In [6] usa 0.0, -0.25 o -0.50."
set "T_RECOVERY=Ripristino di rx580_env.txt dopo una sessione interrotta..."
set "T_RESTORED=rx580_env.txt è tornato allo stato precedente alla sessione."
set "T_TIMEOUT=larp.exe non si è avviato entro 4 minuti. Ripristino di rx580_env.txt..."
set "T_STOPGAME=larp.exe è in esecuzione. Chiudi il gioco prima di continuare."
set "T_TEMPFAIL=Impossibile creare una copia temporanea di rx580_env.txt."
set "T_RESTFAIL=Ripristino di rx580_env.txt non riuscito. Chiudi larp.exe e riprova."
set "T_RESTENV=rx580_env.txt ripristinato dalla copia originale."
set "T_NOENVBK=Nessuna copia originale di rx580_env.txt disponibile."
set "T_RESTINI=settings.ini ripristinato"
set "T_WATERNOTICE=Il nuovo .exe contiene la correzione. Ripristina solo se vuoi i vecchi shader."
set "T_ASKWATER=Ripristinare anche gli shader originali dell’acqua?"
set "T_YES=Sì"
set "T_NO=No"
set "T_POWEROK=Piano energetico Bilanciato ripristinato."
set "T_ADMINREST=Avvia come amministratore per ripristinare il piano Bilanciato."
set "T_PLACEMENT=Metti questo .bat in AconteseAMDLegacy accanto a rx580_env.txt."
set "T_RAS=Profilo usato"
set "T_RNAT=Disattivato o nativo"
set "T_RFORCE=Intensità"
set "T_RWINDOWS=Campioni di gioco"
set "T_RDRAWS=chiamate di disegno"
set "T_RMEDIAN=Mediana"
set "T_RFRAME=Tempo per fotogramma"
set "T_RMAX=Massimo"
set "T_RDROPS=Campioni con scarti della pipeline"
set "T_RBAND=Intervallo comparabile"
set "T_RWAIT=Attesa GPU"
set "T_RBUSY=Utilizzo GPU"
set "T_RNONE=Nessun campione di gioco in play.log."
set "T_RBAR=Barriere per fotogramma"
set "T_RPEAK=Picco VRAM"
set "T_RBUDGET=Limite"
set "T_RACTIVE=Impostazioni attive"
set "T_RAMBIENT=Luce ambientale"
set "T_RCASC=Cascate"
set "T_RWATER=Acqua"
set "T_RREPLACED=Sostituito"
set "T_RDNT=Traduzione non riuscita"
set "T_RSKIP=Passaggi Wave32 omessi"
set "T_RREF=Caricamenti rifiutati"
set "T_RREMOVED=Dispositivo rimosso"
set "T_RIGNORED=Impostazioni ignorate"
set "T_RMON=Rapporti GPU"
set "T_RAVG=Media"
set "T_RRETRY=Nuovi tentativi"
set "T_RFAIL=Errori"
set "T_LOGBEGIN=Inizio sessione"
set "T_LOGEND=Fine sessione"
set "T_RHEAD=Margine di memoria impegnata"
goto :eof

:lang_tr
set "UI_Y=E"
set "UI_N=H"
set "T_TITLE=Vulkan İyileştiricisi"
set "T_SUB=Yerleşik Wave64 su düzeltmesi ve iç mekân aydınlatması"
set "T_FOLDER=Klasör"
set "T_LIGHT=İç mekân aydınlatması"
set "T_START=BAŞLAT"
set "T_CONFIG=AYARLAR"
set "T_M1=Denetle veya geri yükle"
set "T_M2=Profille oyna"
set "T_M3=Doğrudan .exe ile başlatmak için Dengeli profilini kaydet"
set "T_M4=İç mekân aydınlatması ve parlama denetimi [3 seviye]"
set "T_LANGUAGE=Dil"
set "T_M6=Oyun öncesi ayarlar ve testler"
set "T_EXIT=Çıkış"
set "T_CHOOSE=Seçim"
set "T_KEEP=değeri koru"
set "T_BACK=Ana menüye dön"
set "T_KEY=Devam etmek için bir tuşa basın."
set "T_UNEXPECTED=Program beklenmedik şekilde durdu. Yukarıdaki iletilerin fotoğrafını çekin."
set "T_LANGFAIL=Dil kaydedilemedi. Seçim yalnızca bu oturumda geçerli."
set "T_ERR=HATA"
set "T_WARN=UYARI"
set "T_INFO=BİLGİ"
set "T_OK=TAMAM"
set "T_ABSENT=EKSİK"
set "T_MAINT=DENETLEME VE GERİ YÜKLEME"
set "T_AUDIT=Oyunu değiştirmeden dosyaları, SHA-256 ve işlemleri denetle"
set "T_RESTORE=Ayarları ve yedekleri geri yükle. Gölgelendiriciler isteğe bağlıdır."
set "T_PROFILES=OYUN PROFİLLERİ"
set "T_SAVED=Kayıtlı profil"
set "T_P1=Yeni profil uygulamadan .exe dosyasını başlat"
set "T_BALANCED=Dengeli"
set "T_RECOMMENDED=Önerilen"
set "T_P2A=Hafif temas gölgeleri"
set "T_P2B=1 kademe 0.55, low_res 0.70, sis 0.25/0.15, sondalar 12 [4]"
set "T_P2C=Varsayılan kuyruklar ve kare başına 5 doku güncellemesi"
set "T_P2D=Aydınlatma için [4], varsayılan değerler"
set "T_P3=2 kademeli kalite"
set "T_P3A=[2] kare başına 60 ms altında kalırsa"
set "T_P3B=2 kademe, low_res 0.75, sondalar 30, sis 0.50/0.30"
set "T_P4=Sıkı 60 ms Turbo"
set "T_P4A=[2] yoğun kentte 67 ms üstüne çıkarsa"
set "T_P4B=Temas gölgeleri kapalı, 1 kademe 0.45/0.80, sondalar 8, sis 0.20/0.12"
set "T_P4C=Trafik ve yayalar"
set "T_P5=Geçiş başına GPU süresi"
set "T_P5A=Süreyi ms olarak ölçer. GetClockCalibration olmadan RX 580’de FPS düşer."
set "T_P6=Ayrıntılı tanılama"
set "T_P6A=Yalnızca kısa hata veya çökme testlerinde kullanın."
set "T_CFG=AYARLAR VE TESTLER"
set "T_CFGHELP=[A] tuşuna basana kadar hiçbir şey kaydedilmez."
set "T_STEP=Adım"
set "T_RES=Çözünürlük"
set "T_UP=Ölçekleme"
set "T_FG=Kare üretimi"
set "T_GENERATOR=Üretici"
set "T_QUALITY=Kalite"
set "T_SHARP=Keskinlik"
set "T_EXPOSURE=Pozlama"
set "T_PRESET=Ön ayar"
set "T_VIEW=settings.ini değerlerini değiştirmeden görüntüle"
set "T_RESET=Önerilen değerlere dön"
set "T_APPLY=settings.ini dosyasını yedekle ve değişiklikleri uygula"
set "T_DEFAULT=Varsayılan"
set "T_OFF=Kapalı"
set "T_AUTO=Otomatik"
set "T_SAFE=Güvenli"
set "T_VISUAL=Görsellik"
set "T_OTHERRES=Başlatıcının desteklediği başka bir çözünürlük"
set "T_DIMS=GENİŞLİKxYÜKSEKLİK"
set "T_BADRES=Geçersiz biçim. Örnek olarak 1600x900 girin."
set "T_UNCHANGED=settings.ini içindeki mevcut değeri korur"
set "T_RTX=NVIDIA RTX gerekir. RX 580 ile çalışmaz."
set "T_ONLYRTX=yalnızca RTX"
set "T_MULT=Kare çarpanı"
set "T_ULTRAQ=Ultra kalite"
set "T_PERF=Performans"
set "T_ULTRAP=Ultra performans"
set "T_AUTOLIGHT=[4] menüsündeki ışık düzeyini kullanır"
set "T_NEUTRAL=Önerilen nötr değer"
set "T_EX2=İç mekânlarda aşırı parlaklığı azaltır"
set "T_EX3=İç mekânlar hâlâ çok aydınlıksa daha da azaltır"
set "T_EX4=Çok karanlık gece sahnelerini aydınlatır"
set "T_HEAVY=Daha yüksek GPU yükü"
set "T_SEARCH=settings.ini aranan konum"
set "T_UPDATED=Güncellendi"
set "T_BACKUP=İlk yedek"
set "T_BKTIME=Zaman damgalı yedek"
set "T_SHADOWS=İyileştirilmiş gölgeler"
set "T_GFX=Su, aynalar ve parçacıklar orta düzeyde. Su 512x256."
set "T_STABILITY=Kararlılık"
set "T_NOINI=settings.ini bulunamadı."
set "T_LIGHTINGTITLE=İÇ MEKÂN AYDINLATMASI VE PARLAMA DENETİMİ"
set "T_CURRENT=Geçerli"
set "T_LIGHT1=Güvenli varsayılan"
set "T_LIGHT2=İç mekânlarda hafif parlama azaltma"
set "T_LIGHT3=Daha fazla ışık ve keskinlik"
set "T_LOWER=FPS düşer"
set "T_TESTED=Test bilgisayarında"
set "T_LIGHTER=Düşüş, hafif sahnelerde daha belirgindir."
set "T_LIGHTSAVED=Aydınlatma kaydedildi"
set "T_SAVEFAIL=Ayarlar kaydedilemedi"
set "T_WRITABLE=Bu klasöre yazma izniniz olduğunu doğrulayın."
set "T_NOBACK=Ana yedek bulunamadı"
set "T_SNAPSHOTS=Yedeklerin bulunduğu konum"
set "T_MISSINGBK=Yedekte eksik dosya"
set "T_WATERSTART=Özgün su gölgelendiricilerinin alınacağı konum"
set "T_WATERDONE=Özgün su gölgelendiricileri geri yüklendi."
set "T_WATERSTATUS=Su gölgelendiricilerinin durumu"
set "T_PRESENT=VAR"
set "T_READHASH=PowerShell ile SHA-256 okunamadı"
set "T_PATCHED=YAMALI"
set "T_OTHERHASH=FARKLI ÖZET"
set "T_MISSINGFILE=Dosya eksik"
set "T_MISMATCH=SHA-256 uyuşmuyor"
set "T_EXPECTED=Beklenen"
set "T_OBTAINED=Alınan"
set "T_VERIFIED=SHA-256 doğrulandı"
set "T_BKCREATED=Yedekleme zamanı"
set "T_AUDITHEAD=OYUN ÖNCESİ DENETİM"
set "T_READONLY=Salt okunur"
set "T_LAUNCHER=Başlatıcı"
set "T_FOUND=Bulundu"
set "T_FALLBACK=Alternatif"
set "T_RUNNING=çalışıyor"
set "T_CLOSED=kapalı"
set "T_NOOVERLAY=Bilinen bir ekran katmanı çalışmıyor."
set "T_AUDITDONE=Denetim tamamlandı. Oyun dosyaları değişmedi."
set "T_BEFORE=Önceki durumun kaydedildiği konum"
set "T_FIXED=Dengeli v5.3 profili rx580_env.txt dosyasına kaydedildi"
set "T_ONCE=settings.ini dosyasını v5.3 için güncellemek üzere [6] seçeneğini bir kez kullanın."
set "T_UNDO=Geri yüklemek için önce [1], sonra [2] seçin."
set "T_S1=Donanım, TDR, su ve çakışan işlemler denetleniyor..."
set "T_S2=Güç planı ayarlanıyor..."
set "T_S3=v5.3 ayarları oluşturuluyor ve profil uygulanıyor..."
set "T_S4=Başlatıcı açılıyor. Oyna düğmesine basın ve bu pencereyi açık tutun."
set "T_S5=Oyun kapandı. Ölçümler toplanıyor ve rx580_env.txt geri yükleniyor..."
set "T_WARN5=[5] profili LARP_CARD_TIMES=1 ayarını etkinleştirir."
set "T_WARN5B=RX 580’de vkd3d-proton GetClockCalibration sunmadığında FPS düşebilir."
set "T_WARN6=[6] profilinde etkin"
set "T_MEASURED=Testte hız 14,1 FPS’den yaklaşık 4,6 FPS’ye düştü."
set "T_PREP=Hazırlık"
set "T_CAPTURE=Yakalama"
set "T_FRAMES=Karelerin kaydedildiği konum"
set "T_REMIND=HATIRLATMALAR"
set "T_REM1=[6] sonrasında başlatıcıdan hazır bir profil seçmeyin."
set "T_REM2=texture_detail ayarını değiştirmeyin. stream_budget en fazla 3000 MB olmalı."
set "T_REM3=Oyun içinde DittoSR ve FSR arasında geçiş yapmak VRAM kullanımını artırıp çökmeye yol açabilir."
set "T_WAIT=larp.exe motoru bekleniyor..."
set "T_MOTOR=Motor yüksek öncelikle çalışıyor."
set "T_TEST=Suyu, bir iç mekânı ve kalabalık bir şehir sahnesini deneyip oyunu kapatın."
set "T_DONE=Oturum tamamlandı. Özet"
set "T_PACKAGE=Paket oluşturuldu"
set "T_GENERATED=Oluşturuldu"
set "T_MODE=Kip"
set "T_FOG=Sis"
set "T_PROBE=Sondalar"
set "T_NOTKEY=Kaynakta bulunamayan anahtar"
set "T_PROFILE=Profil"
set "T_CASCADE=1 kademe"
set "T_STAMPCOST=Zaman ölçümü performansı düşürür."
set "T_POWER=Yüksek performans. CPU %%100, PCIe güç tasarrufu kapalı."
set "T_ADMIN=Yüksek performans planı için yönetici olarak çalıştırın."
set "T_CHECKDLL=Grafik ayarları değişmeden DLL dosyaları ve bellek sınırı denetleniyor..."
set "T_COMMIT=Windows taahhüt edilen bellek sınırı"
set "T_LOWMEM=Sınır düşük. Bellek yetersizliğini önlemek için tarayıcıları ve ağır uygulamaları kapatın."
set "T_UNKNOWN=Bilinmiyor"
set "T_NOCONFLICT=Vulkan veya ekran katmanı çakışması bulunmadı."
set "T_CONFLICT=Vulkan çakışmalarını ve FPS düşüşünü önlemek için uygulamayı kapatın."
set "T_BRIGHT=İç mekânlar aşırı parlak olabilir. [6] menüsünde 0.0, -0.25 veya -0.50 kullanın."
set "T_RECOVERY=Yarıda kalan oturumdan rx580_env.txt geri yükleniyor..."
set "T_RESTORED=rx580_env.txt oturum öncesi durumuna döndü."
set "T_TIMEOUT=larp.exe 4 dakika içinde başlamadı. rx580_env.txt geri yükleniyor..."
set "T_STOPGAME=larp.exe çalışıyor. Devam etmeden önce oyunu kapatın."
set "T_TEMPFAIL=rx580_env.txt için geçici yedek oluşturulamadı."
set "T_RESTFAIL=rx580_env.txt geri yüklenemedi. larp.exe dosyasını kapatıp tekrar deneyin."
set "T_RESTENV=rx580_env.txt ilk yedekten geri yüklendi."
set "T_NOENVBK=rx580_env.txt için henüz ilk yedek yok."
set "T_RESTINI=settings.ini geri yüklendi"
set "T_WATERNOTICE=Yeni .exe düzeltmeyi içerir. Yalnızca eski gölgelendiricileri istiyorsanız geri yükleyin."
set "T_ASKWATER=Özgün su gölgelendiricileri de geri yüklensin mi?"
set "T_YES=Evet"
set "T_NO=Hayır"
set "T_POWEROK=Dengeli güç planı geri yüklendi."
set "T_ADMINREST=Dengeli güç planını geri yüklemek için yönetici olarak çalıştırın."
set "T_PLACEMENT=Bu .bat dosyasını AconteseAMDLegacy içinde rx580_env.txt yanına koyun."
set "T_RAS=Kullanılan profil"
set "T_RNAT=Kapalı veya yerel"
set "T_RFORCE=Yoğunluk"
set "T_RWINDOWS=Oyun örnekleri"
set "T_RDRAWS=çizim çağrısı"
set "T_RMEDIAN=Ortanca"
set "T_RFRAME=Kare süresi"
set "T_RMAX=En yüksek"
set "T_RDROPS=Çizim atlanan örnekler"
set "T_RBAND=Karşılaştırma aralığı"
set "T_RWAIT=GPU bekleme süresi"
set "T_RBUSY=GPU kullanımı"
set "T_RNONE=play.log içinde oyun örneği yok."
set "T_RBAR=Kare başına bariyer"
set "T_RPEAK=En yüksek VRAM kullanımı"
set "T_RBUDGET=Bütçe"
set "T_RACTIVE=Etkin ayarlar"
set "T_RAMBIENT=Ortam ışığı"
set "T_RCASC=Kademeler"
set "T_RWATER=Su"
set "T_RREPLACED=Değiştirildi"
set "T_RDNT=Çeviri başarısız"
set "T_RSKIP=Atlanan Wave32"
set "T_RREF=Reddedilen yüklemeler"
set "T_RREMOVED=Cihaz kaldırıldı"
set "T_RIGNORED=Yok sayılan ayarlar"
set "T_RMON=GPU raporları"
set "T_RAVG=Ortalama"
set "T_RRETRY=Yeniden denemeler"
set "T_RFAIL=Hatalar"
set "T_LOGBEGIN=Oturum başladı"
set "T_LOGEND=Oturum bitti"
set "T_RHEAD=Kalan bellek taahhüt kapasitesi"
goto :eof

:lang_ru
set "UI_Y=1"
set "UI_N=0"
set "T_TITLE=Оптимизатор Vulkan"
set "T_SUB=Встроенная коррекция воды Wave64 и настройка света в помещениях"
set "T_FOLDER=Папка"
set "T_LIGHT=Освещение в помещениях"
set "T_START=ЗАПУСК"
set "T_CONFIG=НАСТРОЙКИ"
set "T_M1=Проверка и восстановление"
set "T_M2=Запуск с профилем"
set "T_M3=Сохранить профиль «Баланс» для запуска через .exe"
set "T_M4=Освещение и снижение пересвета в помещениях [3 уровня]"
set "T_LANGUAGE=Язык"
set "T_M6=Настройка и тесты перед игрой"
set "T_EXIT=Выход"
set "T_CHOOSE=Выберите"
set "T_KEEP=сохранить значение"
set "T_BACK=В главное меню"
set "T_KEY=Нажмите любую клавишу для продолжения."
set "T_UNEXPECTED=Программа неожиданно завершилась. Сфотографируйте сообщения выше."
set "T_LANGFAIL=Не удалось сохранить язык. Выбор действует только в этом сеансе."
set "T_ERR=ОШИБКА"
set "T_WARN=ВНИМАНИЕ"
set "T_INFO=ИНФО"
set "T_OK=ОК"
set "T_ABSENT=ОТСУТСТВУЕТ"
set "T_MAINT=ПРОВЕРКА И ВОССТАНОВЛЕНИЕ"
set "T_AUDIT=Проверить файлы, SHA-256 и процессы без изменений в игре"
set "T_RESTORE=Восстановить настройки и копии, при желании вернуть шейдеры"
set "T_PROFILES=ИГРОВЫЕ ПРОФИЛИ"
set "T_SAVED=Сохранённый профиль"
set "T_P1=Запуск .exe без применения нового профиля"
set "T_BALANCED=Баланс"
set "T_RECOMMENDED=Рекомендуется"
set "T_P2A=Мягкие контактные тени"
set "T_P2B=1 каскад 0.55, low_res 0.70, туман 0.25/0.15, зонды 12 [4]"
set "T_P2C=Стандартные очереди и 5 обновлений текстур за кадр"
set "T_P2D=Свет в меню [4], по умолчанию"
set "T_P3=Качество с 2 каскадами"
set "T_P3A=Если время кадра в [2] меньше 60 мс"
set "T_P3B=2 каскада, low_res 0.75, зонды 30, туман 0.50/0.30"
set "T_P4=Турбо с целью 60 мс"
set "T_P4A=Если в плотной застройке [2] превышает 67 мс"
set "T_P4B=Без контактных теней, 1 каскад 0.45/0.80, зонды 8, туман 0.20/0.12"
set "T_P4C=Транспорт и пешеходы"
set "T_P5=Замеры GPU по проходам"
set "T_P5A=Замеры в мс. Без GetClockCalibration на RX 580 снижается FPS."
set "T_P6=Подробная диагностика"
set "T_P6A=Только для краткой диагностики ошибок и сбоев."
set "T_CFG=НАСТРОЙКИ И ТЕСТЫ"
set "T_CFGHELP=До нажатия [A] изменения не записываются."
set "T_STEP=Шаг"
set "T_RES=Разрешение"
set "T_UP=Масштабирование"
set "T_FG=Генерация кадров"
set "T_GENERATOR=Генератор"
set "T_QUALITY=Качество"
set "T_SHARP=Резкость"
set "T_EXPOSURE=Экспозиция"
set "T_PRESET=Предустановка"
set "T_VIEW=Просмотреть значения settings.ini без изменений"
set "T_RESET=Вернуть рекомендуемые значения"
set "T_APPLY=Создать копию settings.ini и применить изменения"
set "T_DEFAULT=По умолчанию"
set "T_OFF=Выкл."
set "T_AUTO=Авто"
set "T_SAFE=Безопасный"
set "T_VISUAL=Графика"
set "T_OTHERRES=Другое разрешение, поддерживаемое лаунчером"
set "T_DIMS=ШИРИНАxВЫСОТА"
set "T_BADRES=Неверный формат. Введите, например, 1600x900."
set "T_UNCHANGED=Сохраняет текущее значение settings.ini"
set "T_RTX=Требуется NVIDIA RTX. На RX 580 не работает."
set "T_ONLYRTX=только RTX"
set "T_MULT=Множитель кадров"
set "T_ULTRAQ=Ультракачество"
set "T_PERF=Производительность"
set "T_ULTRAP=Ультрапроизводительность"
set "T_AUTOLIGHT=По уровню освещения в меню [4]"
set "T_NEUTRAL=Рекомендуемое нейтральное значение"
set "T_EX2=Уменьшает пересвет в помещениях"
set "T_EX3=Ещё сильнее снижает яркость, если в помещении слишком светло"
set "T_EX4=Осветляет слишком тёмные ночные сцены"
set "T_HEAVY=Выше нагрузка на GPU"
set "T_SEARCH=Поиск settings.ini в"
set "T_UPDATED=Обновлено"
set "T_BACKUP=Исходная копия"
set "T_BKTIME=Копия с датой и временем"
set "T_SHADOWS=Оптимизированные тени"
set "T_GFX=Вода, зеркала и частицы на среднем уровне. Вода 512x256."
set "T_STABILITY=Стабильность"
set "T_NOINI=Файл settings.ini не найден."
set "T_LIGHTINGTITLE=ОСВЕЩЕНИЕ В ПОМЕЩЕНИЯХ И УМЕНЬШЕНИЕ ПЕРЕСВЕТА"
set "T_CURRENT=Сейчас"
set "T_LIGHT1=Безопасный режим"
set "T_LIGHT2=Лёгкое снижение пересвета в помещениях"
set "T_LIGHT3=Больше света и резкости"
set "T_LOWER=Снижает FPS"
set "T_TESTED=На тестовом ПК"
set "T_LIGHTER=Падение заметнее в менее требовательных сценах."
set "T_LIGHTSAVED=Освещение сохранено"
set "T_SAVEFAIL=Не удалось записать настройки"
set "T_WRITABLE=Проверьте права на запись в эту папку."
set "T_NOBACK=Основная исходная копия не найдена"
set "T_SNAPSHOTS=Доступные копии в"
set "T_MISSINGBK=В копии нет файла"
set "T_WATERSTART=Восстановление исходных шейдеров воды из"
set "T_WATERDONE=Исходные шейдеры воды восстановлены."
set "T_WATERSTATUS=Состояние шейдеров воды"
set "T_PRESENT=ЕСТЬ"
set "T_READHASH=Не удалось прочитать SHA-256 через PowerShell"
set "T_PATCHED=ИСПРАВЛЕН"
set "T_OTHERHASH=ДРУГОЙ ХЕШ"
set "T_MISSINGFILE=Файл отсутствует"
set "T_MISMATCH=SHA-256 не совпадает"
set "T_EXPECTED=Ожидается"
set "T_OBTAINED=Получено"
set "T_VERIFIED=SHA-256 проверен"
set "T_BKCREATED=Копия создана"
set "T_AUDITHEAD=ПРОВЕРКА ПЕРЕД ЗАПУСКОМ"
set "T_READONLY=Только чтение"
set "T_LAUNCHER=Лаунчер"
set "T_FOUND=Найдено"
set "T_FALLBACK=Запасной вариант"
set "T_RUNNING=запущен"
set "T_CLOSED=закрыт"
set "T_NOOVERLAY=Известные оверлеи не запущены."
set "T_AUDITDONE=Проверка завершена. Файлы игры не изменены."
set "T_BEFORE=Сохранение исходного состояния в"
set "T_FIXED=Профиль «Баланс» v5.3 записан в rx580_env.txt"
set "T_ONCE=Один раз выберите [6] для обновления settings.ini до v5.3."
set "T_UNDO=Для восстановления выберите [1], затем [2]."
set "T_S1=Проверка оборудования, TDR, шейдеров воды и конфликтующих программ..."
set "T_S2=Настройка плана электропитания..."
set "T_S3=Подготовка параметров v5.3 и применение профиля..."
set "T_S4=Открытие лаунчера. Нажмите «Играть» и оставьте это окно открытым."
set "T_S5=Игра закрыта. Сбор показателей и восстановление rx580_env.txt..."
set "T_WARN5=Профиль [5] включает LARP_CARD_TIMES=1."
set "T_WARN5B=Без GetClockCalibration в vkd3d-proton на RX 580 возможна потеря FPS."
set "T_WARN6=Профиль [6] включает"
set "T_MEASURED=В тесте частота кадров упала с 14,1 до примерно 4,6 FPS."
set "T_PREP=Подготовка"
set "T_CAPTURE=Захват"
set "T_FRAMES=Папка для кадров"
set "T_REMIND=ПАМЯТКА"
set "T_REM1=После [6] не выбирайте готовый профиль в лаунчере."
set "T_REM2=Не меняйте texture_detail и не повышайте stream_budget выше 3000 МБ."
set "T_REM3=Смена DittoSR и FSR во время игры может повысить расход видеопамяти и вызвать сбой."
set "T_WAIT=Ожидание запуска движка larp.exe..."
set "T_MOTOR=Движок работает с высоким приоритетом."
set "T_TEST=Проверьте воду, помещение и плотную городскую застройку. Затем закройте игру."
set "T_DONE=Сеанс завершён. Сводка"
set "T_PACKAGE=Архив создан"
set "T_GENERATED=Создано"
set "T_MODE=Режим"
set "T_FOG=Туман"
set "T_PROBE=Зонды"
set "T_NOTKEY=В исходном файле нет ключа"
set "T_PROFILE=Профиль"
set "T_CASCADE=1 каскад"
set "T_STAMPCOST=Метки времени снижают производительность."
set "T_POWER=Высокая производительность. ЦП 100%%, экономия энергии PCIe отключена."
set "T_ADMIN=Для плана «Высокая производительность» нужен запуск от администратора."
set "T_CHECKDLL=Проверка DLL и лимита памяти Windows без изменения графики..."
set "T_COMMIT=Лимит выделенной памяти Windows"
set "T_LOWMEM=Низкий лимит. Закройте браузеры и тяжёлые программы во избежание нехватки памяти."
set "T_UNKNOWN=Неизвестно"
set "T_NOCONFLICT=Конфликтов с Vulkan или оверлеями не обнаружено."
set "T_CONFLICT=Закройте программу, чтобы избежать конфликтов с Vulkan и потери FPS."
set "T_BRIGHT=Возможен пересвет в помещениях. В [6] задайте 0.0, -0.25 или -0.50."
set "T_RECOVERY=Восстановление rx580_env.txt после прерванного сеанса..."
set "T_RESTORED=Восстановлено состояние rx580_env.txt до сеанса."
set "T_TIMEOUT=larp.exe не запустился за 4 минуты. Восстановление rx580_env.txt..."
set "T_STOPGAME=larp.exe уже запущен. Закройте игру перед продолжением."
set "T_TEMPFAIL=Не удалось создать временную копию rx580_env.txt."
set "T_RESTFAIL=Не удалось восстановить rx580_env.txt. Закройте larp.exe и повторите попытку."
set "T_RESTENV=Файл rx580_env.txt восстановлен из исходной копии."
set "T_NOENVBK=Исходной копии rx580_env.txt пока нет."
set "T_RESTINI=Файл settings.ini восстановлен"
set "T_WATERNOTICE=В новом .exe есть исправление. Восстанавливайте только для возврата старых шейдеров."
set "T_ASKWATER=Восстановить и исходные шейдеры воды?"
set "T_YES=Да"
set "T_NO=Нет"
set "T_POWEROK=Восстановлен план питания «Сбалансированный»."
set "T_ADMINREST=Для возврата сбалансированного плана нужны права администратора."
set "T_PLACEMENT=Поместите .bat в папку AconteseAMDLegacy рядом с rx580_env.txt."
set "T_RAS=Профиль сеанса"
set "T_RNAT=Отключено или исходное"
set "T_RFORCE=Интенсивность"
set "T_RWINDOWS=Игровые замеры"
set "T_RDRAWS=вызовов отрисовки"
set "T_RMEDIAN=Медиана"
set "T_RFRAME=Время кадра"
set "T_RMAX=Максимум"
set "T_RDROPS=Замеры с пропусками из-за конвейеров"
set "T_RBAND=Сопоставимый диапазон"
set "T_RWAIT=Ожидание GPU"
set "T_RBUSY=Загрузка GPU"
set "T_RNONE=В play.log нет игровых замеров."
set "T_RBAR=Барьеры за кадр"
set "T_RPEAK=Пик видеопамяти"
set "T_RBUDGET=Бюджет"
set "T_RACTIVE=Активные параметры"
set "T_RAMBIENT=Фоновое освещение"
set "T_RCASC=Каскады"
set "T_RWATER=Вода"
set "T_RREPLACED=Заменён"
set "T_RDNT=Ошибка трансляции"
set "T_RSKIP=Пропуски Wave32"
set "T_RREF=Отказы загрузки"
set "T_RREMOVED=Устройство отключено"
set "T_RIGNORED=Пропущенные настройки"
set "T_RMON=Отчёты GPU"
set "T_RAVG=Среднее"
set "T_RRETRY=Повторные попытки"
set "T_RFAIL=Ошибки"
set "T_LOGBEGIN=Начало сеанса"
set "T_LOGEND=Конец сеанса"
set "T_RHEAD=Запас выделяемой памяти"
goto :eof
