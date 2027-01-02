@echo off
rem build.cmd <out-file>: needs nothing but Windows.
"%WINDIR%\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /target:winexe /platform:x64 /out:"%~1" /r:System.Windows.Forms.dll /r:System.Drawing.dll /r:System.Core.dll "%~dp0Launcher.cs"
