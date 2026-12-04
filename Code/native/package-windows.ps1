<#
.SYNOPSIS
    @brief 빌드한 Windows Preview와 실제 PE 의존 DLL을 해시 매니페스트가 있는 ZIP으로 묶는다.
.PARAMETER OutputZip
    @param OutputZip 새로 만들 내부 검수용 ZIP 경로다.
.PARAMETER NoticeFiles
    @param NoticeFiles 공급 배포본의 원본 고지 파일들을 지정한다. 파일 이름은 서로 달라야 한다.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)]
    [string] $Core,
    [Parameter(Mandatory)]
    [string] $Studio,
    [Parameter(Mandatory)]
    [string] $CadWorker,
    [Parameter(Mandatory)]
    [string[]] $CadRuntimeDirectories,
    [Parameter(Mandatory)]
    [string] $OpenEms,
    [Parameter(Mandatory)]
    [string[]] $NoticeFiles,
    [Parameter(Mandatory)]
    [string] $OutputZip,
    [string] $PeReader = 'llvm-readobj'
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$reader = (Get-Command $PeReader -CommandType Application).Source
$destination = [IO.Path]::GetFullPath($OutputZip)
if ([IO.Path]::GetExtension($destination) -ne '.zip' -or [IO.File]::Exists($destination))
{
    throw '기존 파일과 겹치지 않는 새 ZIP 경로가 필요합니다.'
}

$files = [Collections.Generic.SortedDictionary[string,string]]::new([StringComparer]::OrdinalIgnoreCase)
$platform = [Collections.Generic.SortedSet[string]]::new([StringComparer]::OrdinalIgnoreCase)

function Add-BinaryTree([string] $Executable, [string] $Folder, [string[]] $SearchDirectories)
{
    $root = (Resolve-Path -LiteralPath $Executable).Path
    $directories = @((Split-Path -Parent $root)) + $SearchDirectories
    $queue = [Collections.Generic.Queue[string]]::new()
    $queue.Enqueue($root)
    while ($queue.Count -gt 0)
    {
        $current = $queue.Dequeue()
        $uri = "$Folder/$(Split-Path -Leaf $current)"
        if ($files.ContainsKey($uri))
        {
            if ($files[$uri] -ne $current)
            {
                throw "같은 이름의 DLL 경로가 겹칩니다. $uri"
            }
            continue
        }
        $files.Add($uri, $current)
        $imports = & $reader --file-headers --coff-imports $current
        if ($LASTEXITCODE -ne 0 -or -not ($imports -match '^\s*Machine: IMAGE_FILE_MACHINE_AMD64 '))
        {
            throw "x64 PE 파일을 확인할 수 없습니다. $current"
        }
        foreach ($line in $imports)
        {
            if ($line -notmatch '^\s*Name: ([A-Za-z0-9_.-]+\.dll)$')
            {
                continue
            }
            $dll = $Matches[1]
            if ($dll -match '^python.*\.dll$')
            {
                throw "배포 구성에 Python DLL 참조가 있습니다. $current"
            }
            $resolved = $null
            foreach ($directory in $directories)
            {
                $candidate = Join-Path $directory $dll
                if (Test-Path -LiteralPath $candidate -PathType Leaf)
                {
                    $resolved = (Resolve-Path -LiteralPath $candidate).Path
                    break
                }
            }
            if ($resolved)
            {
                $queue.Enqueue($resolved)
            }
            elseif ($dll -match '^(api|ext)-ms-win-' -or (Test-Path -LiteralPath (Join-Path ([Environment]::SystemDirectory) $dll)))
            {
                [void]$platform.Add($dll)
            }
            else
            {
                throw "필요한 DLL을 찾지 못했습니다. $current / $dll"
            }
        }
    }
}

Add-BinaryTree $Core 'bin' @()
Add-BinaryTree $Studio 'bin' @()
Add-BinaryTree $CadWorker 'cad' $CadRuntimeDirectories
Add-BinaryTree $OpenEms 'openems' @()
Add-BinaryTree (Join-Path (Split-Path -Parent (Resolve-Path -LiteralPath $OpenEms).Path) 'nf2ff.exe') 'openems' @()
$entrypoints = @('bin/tracewave-core.exe', 'bin/tracewave-studio-preview.exe',
    'cad/tracewave-cad-worker.exe', 'openems/openEMS.exe', 'openems/nf2ff.exe')
foreach ($uri in $entrypoints)
{
    if (!$files.ContainsKey($uri))
    {
        throw "배포 실행 파일 이름이 다릅니다. $uri"
    }
}
foreach ($notice in $NoticeFiles)
{
    $path = (Resolve-Path -LiteralPath $notice).Path
    $name = Split-Path -Leaf $path
    if ($name -notmatch '^[A-Za-z0-9_.-]+\.txt$')
    {
        throw "공급 고지에는 영문 파일 이름과 .txt 확장자가 필요합니다. $name"
    }
    $files.Add("notices/$name", $path)
}

$parent = Split-Path -Parent $destination
[void][IO.Directory]::CreateDirectory($parent)
$temporary = Join-Path $parent ('.tracewave-preview-' + [guid]::NewGuid().ToString('N') + '.zip')
$stream = [IO.File]::Open($temporary, [IO.FileMode]::CreateNew)
$zipTimestamp = [DateTimeOffset]::new(1980, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
try
{
    $zip = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create, $true)
    try
    {
        $manifest = [ordered]@{
            schema = 'tracewave.windows-preview/0.1'
            platform = 'windows-x64'
            entrypoints = $entrypoints
            system_imports = @($platform)
            files = @(foreach ($file in $files.GetEnumerator())
            {
                $source = [IO.File]::OpenRead($file.Value)
                try
                {
                    $entry = $zip.CreateEntry($file.Key, [IO.Compression.CompressionLevel]::Optimal)
                    $entry.LastWriteTime = $zipTimestamp
                    $target = $entry.Open()
                    try
                    {
                        $hash = (Get-FileHash -Algorithm SHA256 -InputStream $source).Hash.ToLowerInvariant()
                        $source.Position = 0
                        $source.CopyTo($target)
                    }
                    finally
                    {
                        $target.Dispose()
                    }
                    [ordered]@{ uri = $entry.FullName; bytes = $source.Length; sha256 = $hash }
                }
                finally
                {
                    $source.Dispose()
                }
            })
        }
        $index = $zip.CreateEntry('manifest.json')
        $index.LastWriteTime = $zipTimestamp
        $writer = [IO.StreamWriter]::new($index.Open(), [Text.UTF8Encoding]::new($false))
        try
        {
            $writer.Write(($manifest | ConvertTo-Json -Depth 5))
        }
        finally
        {
            $writer.Dispose()
        }
    }
    finally
    {
        $zip.Dispose()
    }
    $stream.Dispose()
    [IO.File]::Move($temporary, $destination)
    Get-FileHash -Algorithm SHA256 -LiteralPath $destination
}
finally
{
    $stream.Dispose()
    [IO.File]::Delete($temporary)
}
