<#
.SYNOPSIS
    @brief 내부 검수용 Windows ZIP을 확인하고 지정한 폴더에 설치하거나 제거한다.
.PARAMETER InstallPath
    @param InstallPath 이 검수판을 설치할 전용 폴더다.
.PARAMETER Package
    @param Package 설치할 ZIP 파일이다.
.PARAMETER ExpectedSha256
    @param ExpectedSha256 패키지 생성 시 기록한 선택적 ZIP SHA-256이다.
.PARAMETER VerifyPackage
    @param VerifyPackage 파일을 설치하지 않고 ZIP 항목, 길이와 해시를 확인한다.
#>
[CmdletBinding(DefaultParameterSetName = 'Install')]
param(
    [Parameter(Mandatory, ParameterSetName = 'Install')]
    [Parameter(Mandatory, ParameterSetName = 'Remove')]
    [string] $InstallPath,
    [Parameter(Mandatory, ParameterSetName = 'Install')]
    [Parameter(Mandatory, ParameterSetName = 'Verify')]
    [string] $Package,
    [Parameter(ParameterSetName = 'Install')]
    [Parameter(ParameterSetName = 'Verify')]
    [ValidatePattern('^[a-fA-F0-9]{64}$')]
    [string] $ExpectedSha256,
    [Parameter(Mandatory, ParameterSetName = 'Remove')]
    [switch] $Remove,
    [Parameter(Mandatory, ParameterSetName = 'Verify')]
    [switch] $VerifyPackage
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Assert-PlainPath([string] $Path)
{
    $item = Get-Item -LiteralPath $Path -Force -ErrorAction SilentlyContinue
    if ($item -and ($item.Attributes -band [IO.FileAttributes]::ReparsePoint))
    {
        throw "연결점 또는 심볼릭 링크는 설치 입출력으로 사용할 수 없습니다. $Path"
    }
}

function Read-Manifest([string] $Json)
{
    $manifest = ConvertFrom-Json -InputObject $Json
    if ($manifest.schema -ne 'tracewave.windows-preview/0.1' -or $manifest.platform -ne 'windows-x64' -or
        @($manifest.files).Count -notin (4..256))
    {
        throw 'Windows x64 Preview의 파일 매니페스트가 필요합니다.'
    }
    $index = [Collections.Generic.Dictionary[string,object]]::new([StringComparer]::OrdinalIgnoreCase)
    $total = 0L
    foreach ($file in $manifest.files)
    {
        if ($file.uri -notmatch '^(?:(?:bin|cad|openems)/[A-Za-z0-9][A-Za-z0-9_.-]*\.(?:exe|dll)|notices/[A-Za-z0-9][A-Za-z0-9_.-]*\.txt)$' -or
            $file.uri -match '/(?:python[^/]*\.(?:exe|dll)|pyw?\.exe|pip[^/]*\.exe)$' -or
            $file.sha256 -notmatch '^[a-f0-9]{64}$' -or $file.bytes -lt 1 -or $file.bytes -gt 268435456 -or
            $index.ContainsKey($file.uri))
        {
            throw '설치 구성에 유효하지 않거나 중복된 파일 참조가 있습니다.'
        }
        $index.Add($file.uri, $file)
        $total += [long]$file.bytes
    }
    if ($total -gt 1073741824)
    {
        throw '설치 구성의 풀린 크기가 상한을 넘었습니다.'
    }
    foreach ($name in @('bin/tracewave-core.exe', 'bin/tracewave-studio-preview.exe',
        'cad/tracewave-cad-worker.exe', 'openems/openEMS.exe'))
    {
        if (!$index.ContainsKey($name))
        {
            throw "필수 실행 파일이 없습니다. $name"
        }
    }
    return ,$index
}

function Assert-Hash([string] $Path, $Reference)
{
    if ((Get-Item -LiteralPath $Path -Force).Length -ne [long]$Reference.bytes -or
        (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash -ne $Reference.sha256)
    {
        throw "기록한 파일 크기 또는 SHA-256과 다릅니다. $Path"
    }
}

function Read-Entry($Entry, [IO.Stream] $Target)
{
    $source = $Entry.Open()
    $digest = [Security.Cryptography.SHA256]::Create()
    try
    {
        $buffer = [byte[]]::new(65536)
        $remaining = $Entry.Length
        while ($remaining -gt 0)
        {
            $read = $source.Read($buffer, 0, [int][Math]::Min($buffer.Length, $remaining))
            if ($read -eq 0)
            {
                throw "압축 자료가 표시한 길이보다 짧습니다. $($Entry.FullName)"
            }
            $Target.Write($buffer, 0, $read)
            [void]$digest.TransformBlock($buffer, 0, $read, $buffer, 0)
            $remaining -= $read
        }
        if ($source.ReadByte() -ne -1)
        {
            throw "압축 자료가 표시한 길이를 넘습니다. $($Entry.FullName)"
        }
        [void]$digest.TransformFinalBlock([byte[]]::new(0), 0, 0)
        return [BitConverter]::ToString($digest.Hash).Replace('-', '').ToLowerInvariant()
    }
    finally
    {
        $digest.Dispose()
        $source.Dispose()
    }
}

if (!$VerifyPackage)
{
    $root = [IO.Path]::GetFullPath($InstallPath).TrimEnd('\', '/')
    $parent = Split-Path -Parent $root
    if (!$parent -or !$root -or $root -eq $parent -or $root.Length -le 3)
    {
        throw '볼륨 루트 아래의 전용 설치 폴더가 필요합니다.'
    }
    Assert-PlainPath $root
    Assert-PlainPath $parent
}
if ($Remove)
{
    $manifestPath = Join-Path $root 'manifest.json'
    Assert-PlainPath $manifestPath
    if ((Get-Item -LiteralPath $manifestPath).Length -gt 1048576)
    {
        throw '설치 파일 매니페스트 크기가 상한을 넘었습니다.'
    }
    $files = Read-Manifest ([IO.File]::ReadAllText($manifestPath))
    $owned = @(foreach ($file in $files.Values)
    {
        $path = Join-Path $root $file.uri
        Assert-PlainPath (Split-Path -Parent $path)
        Assert-PlainPath $path
        if (Test-Path -LiteralPath $path -PathType Leaf)
        {
            Assert-Hash $path $file
            $path
        }
    })
    foreach ($path in $owned)
    {
        [IO.File]::Delete($path)
    }
    [IO.File]::Delete($manifestPath)
    foreach ($folder in @('bin', 'cad', 'openems', 'notices'))
    {
        $path = Join-Path $root $folder
        if ((Test-Path -LiteralPath $path -PathType Container) -and
            !([IO.Directory]::EnumerateFileSystemEntries($path) | Select-Object -First 1))
        {
            [IO.Directory]::Delete($path)
        }
    }
    if (!([IO.Directory]::EnumerateFileSystemEntries($root) | Select-Object -First 1))
    {
        [IO.Directory]::Delete($root)
    }
    return
}

if (!$VerifyPackage -and (Test-Path -LiteralPath $root))
{
    throw '전용 설치 폴더가 이미 있습니다.'
}
$bundle = (Resolve-Path -LiteralPath $Package).Path
if ($ExpectedSha256 -and (Get-FileHash -Algorithm SHA256 -LiteralPath $bundle).Hash -ne $ExpectedSha256)
{
    throw '패키지 SHA-256이 빌드 기록과 다릅니다.'
}
$stage = $null
$zip = [IO.Compression.ZipFile]::OpenRead($bundle)
try
{
    $metadata = $zip.GetEntry('manifest.json')
    if (!$metadata -or $metadata.Length -gt 1048576)
    {
        throw '크기가 제한된 패키지 매니페스트가 필요합니다.'
    }
    $manifestBuffer = [IO.MemoryStream]::new()
    try
    {
        [void](Read-Entry $metadata $manifestBuffer)
        $manifestBytes = $manifestBuffer.ToArray()
    }
    finally
    {
        $manifestBuffer.Dispose()
    }
    $manifestText = [Text.UTF8Encoding]::new($false, $true).GetString($manifestBytes).TrimStart([char]0xfeff)
    $files = Read-Manifest $manifestText
    if ($zip.Entries.Count -ne $files.Count + 1)
    {
        throw 'ZIP 항목 수가 패키지 매니페스트와 다릅니다.'
    }
    if (!$VerifyPackage)
    {
        [void][IO.Directory]::CreateDirectory($parent)
        $stage = Join-Path $parent ('.tracewave-install-' + [guid]::NewGuid().ToString('N'))
        [void][IO.Directory]::CreateDirectory($stage)
        [IO.File]::WriteAllBytes((Join-Path $stage 'manifest.json'), $manifestBytes)
    }
    foreach ($file in $files.Values)
    {
        $entry = $zip.GetEntry($file.uri)
        if (!$entry -or $entry.Length -ne [long]$file.bytes)
        {
            throw "ZIP 항목 또는 길이가 다릅니다. $($file.uri)"
        }
        if ($VerifyPackage)
        {
            $hash = Read-Entry $entry ([IO.Stream]::Null)
        }
        else
        {
            $path = Join-Path $stage $file.uri
            [void][IO.Directory]::CreateDirectory((Split-Path -Parent $path))
            $target = [IO.File]::Open($path, [IO.FileMode]::CreateNew)
            try
            {
                $hash = Read-Entry $entry $target
            }
            finally
            {
                $target.Dispose()
            }
            Assert-Hash $path $file
        }
        if ($hash -ne $file.sha256)
        {
            throw "ZIP 항목의 SHA-256이 다릅니다. $($file.uri)"
        }
    }
    if ($VerifyPackage)
    {
        [pscustomobject]@{ Files = $files.Count }
        return
    }
    [IO.Directory]::Move($stage, $root)
    Get-Item -LiteralPath $root
}
finally
{
    $zip.Dispose()
    if ($stage -and (Test-Path -LiteralPath $stage -PathType Container))
    {
        $actual = (Resolve-Path -LiteralPath $stage).Path
        $destinationParent = (Resolve-Path -LiteralPath $parent).Path
        if ((Split-Path -Parent $actual) -ne $destinationParent -or (Split-Path -Leaf $actual) -notmatch '^\.tracewave-install-[a-f0-9]{32}$')
        {
            throw "임시 설치 폴더가 지정 경로를 벗어났습니다. $actual"
        }
        Assert-PlainPath $actual
        [IO.Directory]::Delete($actual, $true)
    }
}
