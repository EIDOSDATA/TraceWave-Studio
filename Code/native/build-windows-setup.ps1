<#
.SYNOPSIS
    @brief 검증한 네이티브 Windows ZIP과 설치 스크립트를 단일 Setup.exe로 봉인한다.
.PARAMETER Package
    @param Package package-windows.ps1이 만든 Windows x64 ZIP이다.
.PARAMETER OutputSetup
    @param OutputSetup 덮어쓰지 않을 설치 실행 파일의 경로다.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $Package,
    [Parameter(Mandatory)]
    [string] $OutputSetup
)

$ErrorActionPreference = 'Stop'
$source = Get-Item -LiteralPath $Package
$destination = [IO.Path]::GetFullPath($OutputSetup)
if ($source.PSIsContainer -or $source.Length -lt 1 -or $source.Length -gt 1073741824 -or
    [IO.Path]::GetExtension($destination) -ne '.exe' -or (Test-Path -LiteralPath $destination))
{
    throw '크기가 제한된 ZIP과 기존 파일과 겹치지 않는 새 EXE 경로가 필요합니다.'
}
$compiler = Join-Path $env:SystemRoot 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
if (!(Test-Path -LiteralPath $compiler -PathType Leaf))
{
    throw 'Windows .NET Framework x64의 C# 컴파일러가 필요합니다.'
}
$parent = Split-Path -Parent $destination
[void][IO.Directory]::CreateDirectory($parent)
$stage = Join-Path $parent ('.tracewave-setup-' + [guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($stage)
$archive = Join-Path $stage 'studio.zip'
$installer = Join-Path $stage 'install-windows.ps1'
$identity = Join-Path $stage 'studio-sha256.txt'
$candidate = Join-Path $stage 'TraceWave-Studio-Setup.exe'
try
{
    [IO.File]::Copy($source.FullName, $archive)
    $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    $check = & (Join-Path $PSScriptRoot 'install-windows.ps1') -Package $archive -ExpectedSha256 $hash -VerifyPackage
    [IO.File]::WriteAllText($installer, [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'install-windows.ps1')),
        [Text.UTF8Encoding]::new($true))
    [IO.File]::WriteAllText($identity, $hash, [Text.Encoding]::ASCII)
    $launcher = Join-Path $PSScriptRoot 'windows_setup/TraceWaveNativeSetup.cs'
    & $compiler '/nologo' '/target:exe' '/platform:x64' '/optimize+' '/codepage:65001' "/out:$candidate" `
        "/resource:$archive,studio.zip" "/resource:$installer,install-windows.ps1" "/resource:$identity,studio-sha256.txt" $launcher
    if ($LASTEXITCODE -ne 0)
    {
        throw '네이티브 Windows Setup 컴파일에 실패했습니다.'
    }
    [IO.File]::Move($candidate, $destination)
    [pscustomobject]@{
        Path = $destination
        Sha256 = (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash.ToLowerInvariant()
        PackageSha256 = $hash
        Files = $check.Files
    }
}
finally
{
    foreach ($path in @($archive, $installer, $identity, $candidate))
    {
        [IO.File]::Delete($path)
    }
    [IO.Directory]::Delete($stage)
}
