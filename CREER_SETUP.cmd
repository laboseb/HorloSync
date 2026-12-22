@echo off
setlocal EnableExtensions
title HorloSync - creation du setup
cd /d "%~dp0"
echo.
echo  HorloSync - creation du setup avec Inno Setup 7.1
echo  -------------------------------------------------
echo.

if exist "livraison\HorloSync.exe" goto :exe_ok
echo  L'executable n'existe pas encore : compilation d'abord.
call "%~dp0COMPILER.cmd" /enchaine
if errorlevel 1 exit /b 1
:exe_ok

set "ISCC="
if exist "%ProgramFiles%\Inno Setup 7\ISCC.exe" set "ISCC=%ProgramFiles%\Inno Setup 7\ISCC.exe"
if not defined ISCC if exist "%ProgramW6432%\Inno Setup 7\ISCC.exe" set "ISCC=%ProgramW6432%\Inno Setup 7\ISCC.exe"
if not defined ISCC if exist "%ProgramFiles(x86)%\Inno Setup 7\ISCC.exe" set "ISCC=%ProgramFiles(x86)%\Inno Setup 7\ISCC.exe"
if not defined ISCC if exist "%LOCALAPPDATA%\Programs\Inno Setup 7\ISCC.exe" set "ISCC=%LOCALAPPDATA%\Programs\Inno Setup 7\ISCC.exe"
if not defined ISCC for /f "delims=" %%I in ('where ISCC.exe 2^>nul') do if not defined ISCC set "ISCC=%%I"
if defined ISCC goto :iscc_ok
echo  Inno Setup 7 n'a pas ete trouve a son emplacement habituel.
echo  Collez ci-dessous le chemin complet de ISCC.exe, sans guillemets.
set /p "ISCC=  Chemin : "
:iscc_ok
if not exist "%ISCC%" (
  echo  [ERREUR] ISCC.exe est introuvable.
  echo.
  pause
  exit /b 1
)

"%ISCC%" "%~dp0installeur\HorloSync.iss"
if errorlevel 1 (
  echo.
  echo  [ERREUR] Le setup n'a pas ete cree. Le message utile est juste au-dessus.
  echo.
  pause
  exit /b 1
)
echo.
echo  [OK] livraison\HorloSync-Setup.exe est pret.
echo.
start "" "%~dp0livraison"
pause
exit /b 0
