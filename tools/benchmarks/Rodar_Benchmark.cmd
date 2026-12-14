@echo off
setlocal
cd /d "%~dp0"
set /p "OMSI_BENCH_ROOT=Pasta do OMSI 2: "
py -3 "%~dp0openomsi_benchmark_final12.py" --root "%OMSI_BENCH_ROOT%"
pause
