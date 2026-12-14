@echo off
chcp 936 >nul 2>nul
rem ===========================================================================
rem  Arke 构建脚本
rem
rem  用法（在仓库根目录的命令行里执行）:
rem     build.bat                交互式菜单（双击就是这个）
rem     build.bat debug          调试构建                    target\debug\arke.exe
rem     build.bat release        发布构建（fat LTO，最慢）    target\release\arke.exe
rem     build.bat fast           release-fast（无 LTO）       target\release-fast\arke.exe
rem     build.bat run            编译并运行 Arke
rem     build.bat package [stable|rc|nightly] [x64|arm64|all]
rem                              打包 exe 与安装包到 dist\（cargo xtask build；默认 x64）
rem     build.bat clean          删除 target\
rem     build.bat help           显示这段说明
rem
rem  脚本会按 rust-toolchain.toml 装好 Rust 1.100.0；本机另需 MSVC 的 C++ 生成工具
rem  （Visual Studio 生成工具，勾选「使用 C++ 的桌面开发」）。
rem ===========================================================================
setlocal EnableExtensions
rem 控制台切到 936（GBK），中文提示才不会乱码（本文件存为 ANSI/GBK，不要另存为 UTF-8）
cd /d "%~dp0"
title Arke build

set "CODE=0"
set "MODE="
set "ARGS="
set "DESC="
set "OUTFILE="
set "CHANNEL="
set "PAUSE_AT_END="
set "START_TIME="
set "END_TIME="

if defined ARKE_NO_PAUSE goto pause_detected
rem 双击运行时（cmd /c "...\build.bat"）结束时停住，好让人看清日志
echo "%cmdcmdline%" | find /i "%~nx0" >nul
if not errorlevel 1 set "PAUSE_AT_END=1"

:pause_detected
if "%~1"=="" goto menu
if /i "%~1"=="debug" goto mode_debug
if /i "%~1"=="release" goto mode_release
if /i "%~1"=="fast" goto mode_fast
if /i "%~1"=="run" goto mode_run
if /i "%~1"=="package" goto mode_package
if /i "%~1"=="clean" goto clean
if /i "%~1"=="help" goto usage
if /i "%~1"=="-h" goto usage
if /i "%~1"=="--help" goto usage
if /i "%~1"=="/?" goto usage

echo 未知参数: %~1
call :banner
call :usage_body
set "CODE=2"
goto done

rem ---------------------------------------------------------------- 菜单
:menu
call :banner
echo   请选择要做什么:
echo.
echo     1  调试构建          target\debug\arke.exe          最快出结果，日常开发用
echo     2  发布构建          target\release\arke.exe        fat LTO，最慢，发布用
echo     3  快速发布构建      target\release-fast\arke.exe   无 LTO，装到本机试用
echo     4  打包 x64          dist\                          需要 cargo-about 和 Inno Setup 6.7.4+
echo     5  编译并运行        cargo run --bin arke
echo     6  清理 target\
echo     0  退出
echo.
set "PICK="
set /p "PICK=输入序号后回车（默认 1）: "
if not defined PICK set "PICK=1"
if "%PICK%"=="1" goto mode_debug
if "%PICK%"=="2" goto mode_release
if "%PICK%"=="3" goto mode_fast
if "%PICK%"=="4" goto mode_package
if "%PICK%"=="5" goto mode_run
if "%PICK%"=="6" goto clean
if "%PICK%"=="0" goto quit
echo 序号 %PICK% 无效。
goto menu

:quit
set "CODE=0"
goto done

rem ---------------------------------------------------------------- 模式
:mode_debug
set "MODE=debug"
set "ARGS=build"
set "DESC=调试构建"
set "OUTFILE=target\debug\arke.exe"
goto preflight

:mode_release
set "MODE=release"
set "ARGS=build --release"
set "DESC=发布构建（fat LTO，最慢）"
set "OUTFILE=target\release\arke.exe"
goto preflight

:mode_fast
set "MODE=fast"
set "ARGS=build --profile release-fast"
set "DESC=release-fast 构建（无 LTO）"
set "OUTFILE=target\release-fast\arke.exe"
goto preflight

:mode_run
set "MODE=run"
set "ARGS=run --bin arke"
set "DESC=编译并运行"
set "OUTFILE="
goto preflight

:mode_package
set "MODE=package"
set "CHANNEL=%~2"
if not defined CHANNEL set "CHANNEL=stable"
set "ARCH=%~3"
if not defined ARCH set "ARCH=x64"
set "ARGS=xtask build %CHANNEL% --arch %ARCH%"
set "DESC=打包 %ARCH%（输出到 dist\）"
set "OUTFILE="
goto preflight

rem ---------------------------------------------------------------- 预检
:preflight
call :banner
echo   目录: %CD%
echo   模式: %MODE% -- %DESC%
echo   命令: cargo %ARGS%
echo.
if not exist "Cargo.toml" goto err_no_project
where cargo >nul 2>nul
if errorlevel 1 goto err_no_cargo
call :check_toolchain
if errorlevel 1 goto failed
call :check_msvc
if /i "%MODE%"=="package" (
    call :check_package
    if errorlevel 1 goto failed
)
echo.
call :now START_TIME
echo   开始构建，第一次要下载并编译全部依赖，会比较久 …
echo.
rem cargo run 会直接启动 Arke：工具要先放好，功能才看得见。
if /i "%MODE%"=="run" call :build_tools
cargo %ARGS%
set "CODE=%ERRORLEVEL%"
if not "%CODE%"=="0" goto preflight_done
if /i "%MODE%"=="run" goto preflight_done
if /i "%MODE%"=="package" goto preflight_done
rem rust-search、任务管理器、图片查看器放到 arke.exe 旁边（target 目录里）。
call :build_tools
:preflight_done
call :now END_TIME
goto finish

rem ---------------------------------------------------------------- 收尾
:finish
echo.
if not "%CODE%"=="0" goto failed
echo ===========================================================================
echo   完成   %START_TIME% -- %END_TIME%   退出码 %CODE%
echo ===========================================================================
echo.
if not defined OUTFILE goto finish_dist
if not exist "%OUTFILE%" goto finish_dist
for %%F in ("%OUTFILE%") do echo   可执行文件: %%~fF
for %%F in ("%OUTFILE%") do echo   文件大小:   %%~zF 字节
echo   直接运行:   "%OUTFILE%"
goto done

:finish_dist
if not exist "dist" goto done
echo   dist\ 里的产物:
dir /b "dist"
goto done

:failed
echo ===========================================================================
echo   构建失败   退出码 %CODE%   %START_TIME% -- %END_TIME%
echo ===========================================================================
echo.
echo   常见原因:
echo     1. 缺 MSVC 的 C++ 生成工具：Visual Studio 生成工具里勾选「使用 C++ 的桌面开发」
echo     2. 第一次构建要联网从 crates.io 下载依赖
echo     3. 工具链不对：在仓库根目录运行 rustup toolchain install
echo.
goto done

:done
if not defined PAUSE_AT_END goto leave
echo.
echo 按任意键关闭窗口 …
pause >nul
:leave
endlocal & exit /b %CODE%

rem ---------------------------------------------------------------- 清理
:clean
call :banner
if exist "target" goto clean_ask
echo   没有 target 目录，不用清理。
set "CODE=0"
goto done

:clean_ask
echo   清理会删除 target\ 里的全部编译产物，下次构建要重新编译所有依赖。
set "OK="
set /p "OK=确认删除 target\ ? [y/N]: "
if /i not "%OK%"=="y" goto clean_cancel
echo   正在删除 target\ …
if exist "target" rmdir /s /q "target"
echo   已删除。
set "CODE=0"
goto done

:clean_cancel
echo   已取消。
set "CODE=0"
goto done

rem ---------------------------------------------------------------- 说明
:usage
call :banner
call :usage_body
set "CODE=0"
goto done

:usage_body
echo   用法: build.bat [选项]
echo.
echo     debug            调试构建（默认）              target\debug\arke.exe
echo     release          发布构建（fat LTO）            target\release\arke.exe
echo     fast             release-fast 构建              target\release-fast\arke.exe
echo     run              编译并运行 Arke
echo     package [stable^|rc^|nightly] [x64^|arm64^|all]
echo                      打包 exe 和安装包到 dist\（默认 x64）
echo     clean            删除 target\
echo     help             显示这段说明
echo.
echo   不带参数运行（双击）会显示菜单。
goto :eof

rem ---------------------------------------------------------------- 子过程
:banner
echo.
echo ===========================================================================
echo    Arke 构建脚本        Windows x64 / Rust 1.100 / GPUI
echo ===========================================================================
goto :eof

:now
set "%~1=%TIME:~0,8%"
goto :eof

rem WinRust 工具（third_party/winrust，MIT OR Apache-2.0）：
rem rs.exe（rust-search）、rtaskmgr-win32.exe（查看进程）、photoview.exe（图片查看器）
rem 都是普通程序文件，放在 arke.exe 旁边；不注册、不安装到 Windows。
:build_tools
echo.
echo   构建 WinRust 工具（rust-search、任务管理器、图片查看器）…
if /i "%MODE%"=="fast" (
    cargo xtask winrust --profile release --dest target\release-fast
) else if /i "%MODE%"=="release" (
    cargo xtask winrust --profile release
) else (
    cargo xtask winrust
)
if errorlevel 1 (
    echo [警告] WinRust 工具没有构建成功；运行、文件查询和查看进程会保持隐藏。
    echo        需要在 Visual Studio 生成工具里勾选「使用 C++ 的桌面开发」。
)
exit /b 0

:check_toolchain
echo [1/2] 检查 Rust 工具链（rust-toolchain.toml 指定 1.100.0）…
where rustup >nul 2>nul
if errorlevel 1 goto tc_no_rustup
rustup toolchain install
if errorlevel 1 goto tc_failed
exit /b 0

:tc_no_rustup
echo       没有 rustup，直接用 PATH 里的 cargo。
exit /b 0

:tc_failed
echo [错误] Rust 工具链安装失败。检查网络后重试: rustup toolchain install
exit /b 1

:check_msvc
echo [2/2] 检查 MSVC 的 C++ 生成工具 …
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
if not exist "%VSWHERE%" goto msvc_unknown
set "VS_PATH="
for /f "usebackq delims=" %%D in (`"%VSWHERE%" -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath`) do set "VS_PATH=%%D"
if not defined VS_PATH goto msvc_missing
echo       找到: %VS_PATH%
goto :eof

:msvc_missing
echo [警告] 没找到 MSVC 的 C++ 生成工具，链接阶段会失败。
echo        安装 Visual Studio 生成工具，勾选「使用 C++ 的桌面开发」即可。
goto :eof

:msvc_unknown
echo       无法判断 MSVC 是否可用（没有 vswhere），继续尝试构建。
goto :eof

rem 打包（cargo xtask build）用的工具：cargo-about 重新生成许可证，
rem Inno Setup 6.7.4+ 生成安装包（installer/arke.iss 会拒绝更旧的版本，#406）。
:check_package
echo [打包] 检查 cargo-about 和 Inno Setup 6.7.4+ …
where cargo-about >nul 2>nul
if errorlevel 1 goto pkg_no_about
set "ISCC_EXE="
if defined ISCC set "ISCC_EXE=%ISCC:"=%"
if defined ISCC_EXE if not exist "%ISCC_EXE%" set "ISCC_EXE="
if not defined ISCC_EXE if exist "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe" set "ISCC_EXE=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
if not defined ISCC_EXE if exist "%ProgramFiles%\Inno Setup 6\ISCC.exe" set "ISCC_EXE=%ProgramFiles%\Inno Setup 6\ISCC.exe"
if not defined ISCC_EXE if exist "%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe" set "ISCC_EXE=%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe"
if not defined ISCC_EXE goto pkg_no_iscc
echo       找到 ISCC: %ISCC_EXE%
set "ISCC_VER="
for %%I in ("%ISCC_EXE%") do set "ISCC_DIR=%%~dpI"
if exist "%ISCC_DIR%unins000.exe" powershell -NoProfile -Command "(Get-Item -LiteralPath '%ISCC_DIR%unins000.exe').VersionInfo.ProductVersion" > "%TEMP%\arke_iscc_ver.txt" 2>nul
if exist "%TEMP%\arke_iscc_ver.txt" set /p ISCC_VER=<"%TEMP%\arke_iscc_ver.txt"
del "%TEMP%\arke_iscc_ver.txt" >nul 2>nul
rem 版本资源里补了空格，只取第一个词
for /f "tokens=1 delims= " %%V in ("%ISCC_VER%") do set "ISCC_VER=%%V"
if not defined ISCC_VER goto pkg_iscc_unknown
powershell -NoProfile -Command "if ([version]'%ISCC_VER%' -lt [version]'6.7.4') { exit 1 }"
if errorlevel 1 goto pkg_iscc_old
echo       Inno Setup: %ISCC_VER%
exit /b 0

:pkg_iscc_unknown
echo       Inno Setup: 版本未知，继续（版本不够时 ISCC 会自己报错）。
exit /b 0

:pkg_iscc_old
echo [错误] 找到的 Inno Setup 是 %ISCC_VER%，安装包脚本要求 6.7.4 或更高。
echo        升级 Inno Setup 后重试。
set "CODE=1"
exit /b 1

:pkg_no_iscc
echo [错误] 没找到 Inno Setup 的 ISCC.exe，只能生成 exe，生成不了安装包。
echo        安装 Inno Setup 6.7.4 或更高，或设置 ISCC 环境变量指向 ISCC.exe。
set "CODE=1"
exit /b 1

:pkg_no_about
echo [错误] 没找到 cargo-about，打包前要用它重新生成 THIRD_PARTY_LICENSES.md。
echo        安装: cargo install cargo-about --locked --features cli
set "CODE=1"
exit /b 1

rem ---------------------------------------------------------------- 错误
:err_no_project
echo [错误] 这个目录里没有 Cargo.toml: %CD%
echo        请把 build.bat 放在 Arke 仓库根目录再运行。
set "CODE=1"
goto failed

:err_no_cargo
echo [错误] 没找到 cargo。
echo        先装 Rust: https://rustup.rs ，然后在新的命令行窗口里再运行本脚本。
set "CODE=1"
goto failed
