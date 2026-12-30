@echo off
rem Launch the TJCleaner GUI. This file must stay in the same folder as
rem tjcleaner-gui.exe. (tjcleaner.exe next to it is the COMMAND-LINE tool;
rem double-clicking that one only flashes a console window and exits.)
start "" "%~dp0tjcleaner-gui.exe"
