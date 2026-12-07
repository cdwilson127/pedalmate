@echo off
rem run.bat <name> <script.py> [args...]: one Blender process, log + .done marker.
set NAME=%1
set SCRIPT=%2
shift
shift
set ARGS=
:loop
if "%1"=="" goto run
set ARGS=%ARGS% %1
shift
goto loop
:run
if exist C:\pedalmate-art\rider\logs\%NAME%.done del C:\pedalmate-art\rider\logs\%NAME%.done
"C:\Program Files\Blender Foundation\Blender 5.2\blender.exe" -b --factory-startup --python-exit-code 1 -P C:\pedalmate-art\rider\tools\%SCRIPT% -- %ARGS% > C:\pedalmate-art\rider\logs\%NAME%.log 2>&1
echo %ERRORLEVEL% > C:\pedalmate-art\rider\logs\%NAME%.done
