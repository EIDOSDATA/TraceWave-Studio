<#
.SYNOPSIS
    @brief Windows x64에서 Rust 코어, GPUI와 OCCT CAD 작업자를 빌드하고 시험한다.
.PARAMETER BuildRoot
    @param BuildRoot Cargo 및 CMake의 산출물 폴더를 둘 위치다.
.PARAMETER OcctCmakeDirectory
    @param OcctCmakeDirectory OCCT 7.9.3의 OpenCASCADEConfig.cmake가 있는 디렉터리다.
.PARAMETER OcctRuntimeDirectories
    @param OcctRuntimeDirectories 실제 CAD 시험에 필요한 OCCT와 공급 배포본 DLL 디렉터리다.
.PARAMETER CMakeToolchainFile
    @param CMakeToolchainFile 개발 셸 밖의 C++ 도구 체인에서 사용할 선택적 CMake 설정 파일이다.
.PARAMETER OpenEmsExecutable
    @param OpenEmsExecutable 네이티브 해석 시험에 사용할 openEMS 0.37.0 x64 실행 파일이다.
.PARAMETER RustToolchain
    @param RustToolchain rustup의 고정 Windows MSVC 도구 체인 이름이다.
.PARAMETER Verify
    @param Verify Rust, GPUI, OCCT 조립과 지정한 openEMS가 있으면 네이티브 2포트 실행을 시험한다.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $BuildRoot,
    [Parameter(Mandatory)]
    [string] $OcctCmakeDirectory,
    [string[]] $OcctRuntimeDirectories = @(),
    [string] $CMakeToolchainFile,
    [string] $OpenEmsExecutable,
    [string] $RustToolchain = '1.100.0-x86_64-pc-windows-msvc',
    [ValidateSet('Debug', 'Release')]
    [string] $Configuration = 'Debug',
    [string] $CoreTarget,
    [string] $GpuiTarget,
    [string] $CadBuildDirectory,
    [switch] $Offline,
    [switch] $Verify
)

$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT -or
    [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne [Runtime.InteropServices.Architecture]::X64)
{
    throw 'Windows x64용 빌드 경로입니다.'
}

function Invoke-Tool([string] $Executable, [string[]] $Arguments)
{
    & $Executable @Arguments
    if ($LASTEXITCODE -ne 0)
    {
        throw "$Executable 종료 코드 $LASTEXITCODE"
    }
}

$cargo = (Get-Command cargo -CommandType Application).Source
$toolchain = "+$RustToolchain"
$cmake = (Get-Command cmake -CommandType Application).Source
$root = [IO.Path]::GetFullPath($BuildRoot)
$occt = (Resolve-Path -LiteralPath $OcctCmakeDirectory).Path
$core = if ($CoreTarget) { [IO.Path]::GetFullPath($CoreTarget) } else { Join-Path $root 'core' }
$gpui = if ($GpuiTarget) { [IO.Path]::GetFullPath($GpuiTarget) } else { Join-Path $root 'gpui' }
$cad = if ($CadBuildDirectory) { [IO.Path]::GetFullPath($CadBuildDirectory) } else { Join-Path $root 'cad' }
$coreManifest = Join-Path $PSScriptRoot 'Cargo.toml'
$gpuiManifest = Join-Path $PSScriptRoot 'gpui/Cargo.toml'
$cargoFlags = @('--locked')
$cmakeOffline = 'OFF'
if ($Offline)
{
    $cargoFlags += '--offline'
    $cmakeOffline = 'ON'
}
if ($Configuration -eq 'Release')
{
    $cargoFlags += '--release'
}

$cmakeArguments = @('-S', (Join-Path $PSScriptRoot 'cad'), '-B', $cad, '-G', 'Ninja',
    '-DCMAKE_BUILD_TYPE=Release', '-DCMAKE_TRY_COMPILE_CONFIGURATION=Release',
    "-DOpenCASCADE_DIR=$occt", "-DFETCHCONTENT_FULLY_DISCONNECTED=$cmakeOffline")
if ($CMakeToolchainFile)
{
    $cmakeArguments += "-DCMAKE_TOOLCHAIN_FILE=$((Resolve-Path -LiteralPath $CMakeToolchainFile).Path)"
}
Invoke-Tool $cmake $cmakeArguments
Invoke-Tool $cmake @('--build', $cad)
Invoke-Tool $cargo (@($toolchain, 'build', '--manifest-path', $coreManifest, '--target-dir', $core) + $cargoFlags)
Invoke-Tool $cargo (@($toolchain, 'build', '--manifest-path', $gpuiManifest, '--target-dir', $gpui) + $cargoFlags)

$rustProfile = $Configuration.ToLowerInvariant()
$worker = Join-Path $cad 'tracewave-cad-worker.exe'
if ($Verify)
{
    $originalPath = $env:PATH
    $originalWorker = $env:TRACEWAVE_CAD_WORKER
    $originalOpenEms = $env:TRACEWAVE_OPENEMS
    try
    {
        $directories = @($OcctRuntimeDirectories | ForEach-Object { (Resolve-Path -LiteralPath $_).Path })
        $env:PATH = ($directories + @($originalPath)) -join [IO.Path]::PathSeparator
        $env:TRACEWAVE_CAD_WORKER = $worker
        Invoke-Tool $cargo (@($toolchain, 'test', '--manifest-path', $coreManifest, '--target-dir', $core) + $cargoFlags)
        Invoke-Tool $cargo (@($toolchain, 'test', '--manifest-path', $gpuiManifest, '--target-dir', $gpui) + $cargoFlags)
        Invoke-Tool $cargo (@($toolchain, 'test', '--manifest-path', $coreManifest, '--target-dir', $core) + $cargoFlags +
            @('--test', 'roundtrip', 'native_occt_nested_assembly', '--', '--ignored', '--nocapture'))
        if ($OpenEmsExecutable)
        {
            $env:TRACEWAVE_OPENEMS = (Resolve-Path -LiteralPath $OpenEmsExecutable).Path
            Invoke-Tool $cargo (@($toolchain, 'test', '--manifest-path', $coreManifest, '--target-dir', $core) + $cargoFlags +
                @('--test', 'solver_process', '--', '--ignored', '--nocapture'))
        }
    }
    finally
    {
        $env:PATH = $originalPath
        $env:TRACEWAVE_CAD_WORKER = $originalWorker
        $env:TRACEWAVE_OPENEMS = $originalOpenEms
    }
}

Get-FileHash -Algorithm SHA256 -LiteralPath @(
    (Join-Path $core "$rustProfile/tracewave-core.exe"),
    (Join-Path $gpui "$rustProfile/tracewave-studio-preview.exe"),
    $worker
)
