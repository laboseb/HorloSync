@echo off
setlocal EnableExtensions
title HorloSync - compilation
cd /d "%~dp0"
echo.
echo  HorloSync - compilation de l'executable 64 bits
echo  ------------------------------------------------
echo.

where rustup >nul 2>&1
if not errorlevel 1 goto :rust_ok
if exist "%USERPROFILE%\.cargo\bin\rustup.exe" goto :rust_chemin
echo  [ERREUR] Rust est introuvable. Installez-le depuis https://rustup.rs
goto :echec
:rust_chemin
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
:rust_ok

echo  [1/3] Preparation de Rust 1.77.2 (telechargement au premier lancement)...
rustup toolchain install 1.77.2 --profile minimal --target x86_64-pc-windows-msvc
if errorlevel 1 (
  echo  [ERREUR] Rust 1.77.2 n'a pas pu etre installe. Verifiez l'acces a static.rust-lang.org
  goto :echec
)

echo.
echo  [2/3] Compilation (une a deux minutes la premiere fois)...
cargo +1.77.2 build --release --locked --target x86_64-pc-windows-msvc --target-dir "%~dp0target"
if errorlevel 1 (
  echo.
  echo  [ERREUR] La compilation a echoue. Le message utile est juste au-dessus.
  echo  Si "link.exe" est introuvable : dans Visual Studio Installer, cochez
  echo  "Developpement Desktop en C++".
  goto :echec
)

echo.
echo  [3/3] Copie dans le dossier livraison...
if not exist "livraison" mkdir "livraison"
copy /y "target\x86_64-pc-windows-msvc\release\HorloSync.exe" "livraison\HorloSync.exe" >nul
if errorlevel 1 (
  echo  [ERREUR] Copie impossible : livraison\HorloSync.exe est peut-etre en cours d'utilisation.
  goto :echec
)
echo.
echo  [OK] livraison\HorloSync.exe est pret.
echo  Etape suivante : CREER_SETUP.cmd
echo.
if /i not "%~1"=="/enchaine" pause
exit /b 0

:echec
echo.
pause
exit /b 1
