<#
.SYNOPSIS
    @brief 공개 내장 카드의 원본 ZIP과 Gerber 구간 또는 인쇄 문헌 PDF를 읽기 전용으로 검사한다.
.PARAMETER Repository
    @param Repository 참고자료의 논리 경로를 찾을 저장소 루트다.
.PARAMETER Printed
    @param Printed G031 중첩 ZIP 대신 G001, G008, G009의 PDF 원문 사본을 확인한다.
.PARAMETER Report
    @param Report 원본 해시와 검사한 위치의 JSON 보고서 경로다.
#>
[CmdletBinding()]
param(
    [string] $Repository = (Split-Path -Parent (Split-Path -Parent $PSScriptRoot)),
    [switch] $Printed,
    [string] $Report
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'documentation/validation.ps1')
$maximum = 64MB
$cards = @(Read-ValidationJson (Join-Path $PSScriptRoot 'src/project/template/cards.json'))

function Get-TemplateSource([string] $LogicalPath, [string] $Expected)
{
    $path = Join-Path $Repository $LogicalPath
    if (!(Test-Path -LiteralPath $path -PathType Leaf) -and $LogicalPath.StartsWith('00_REF/'))
    {
        $path = Join-Path $Repository ('00_참고자료/' + $LogicalPath.Substring('00_REF/'.Length))
    }
    Assert-Validation (Test-Path -LiteralPath $path -PathType Leaf) "참고 원문을 찾을 수 없습니다. $LogicalPath"
    $file = Get-Item -LiteralPath $path
    Assert-Validation ($file.Length -le $maximum) "원문 크기가 64 MiB 상한을 초과했습니다. $LogicalPath"
    Assert-Validation ((Get-ValidationSha256 $file.FullName) -ceq $Expected) "원문 해시가 다릅니다. $LogicalPath"
    return $file
}

function Read-TemplateMember([IO.Compression.ZipArchive] $Archive, [string] $Name, [string] $Expected)
{
    $entry = $Archive.GetEntry($Name)
    Assert-Validation ($null -ne $entry) "원문 ZIP에 파일이 없습니다. $Name"
    Assert-Validation ($entry.Length -le $maximum) "원문 ZIP 파일이 64 MiB 상한을 초과했습니다. $Name"
    $stream = $entry.Open()
    try
    {
        $data = [byte[]]::new([int]$entry.Length)
        $stream.ReadExactly($data)
        Assert-Validation ($stream.ReadByte() -eq -1) "원문 ZIP 선언 길이보다 실제 데이터가 큽니다. $Name"
        $hash = [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($data)).ToLowerInvariant()
        Assert-Validation ($hash -ceq $Expected) "원문 ZIP 파일의 해시가 다릅니다. $Name"
        return ,$data
    }
    finally
    {
        $stream.Dispose()
    }
}

function Read-G031Report($Evidence)
{
    $file = Get-TemplateSource $Evidence.archive_path $Evidence.archive_sha256
    $outer = [IO.Compression.ZipFile]::OpenRead($file.FullName)
    try
    {
        [byte[]] $innerBytes = Read-TemplateMember $outer $Evidence.inner_member $Evidence.inner_sha256
    }
    finally
    {
        $outer.Dispose()
    }
    $innerSource = [IO.MemoryStream]::new($innerBytes, $false)
    try
    {
        $inner = [IO.Compression.ZipArchive]::new($innerSource, [IO.Compression.ZipArchiveMode]::Read, $true)
        try
        {
            $members = @(
                foreach ($member in $Evidence.members)
                {
                    [byte[]] $data = Read-TemplateMember $inner $member.path $member.sha256
                    if ($member.spans.Count -gt 0)
                    {
                        $decoder = [Text.Encoding]::GetEncoding(20127, [Text.EncoderExceptionFallback]::new(), [Text.DecoderExceptionFallback]::new())
                        $lines = $decoder.GetString($data) -split '\r\n|\n|\r'
                        foreach ($span in $member.spans)
                        {
                            $start = $span.start - 1
                            Assert-Validation ($start -ge 0 -and $start + $span.lines.Count -le $lines.Count) "Gerber 인용 행의 범위가 다릅니다. $($member.path)"
                            for ($index = 0; $index -lt $span.lines.Count; $index++)
                            {
                                Assert-Validation ($lines[$start + $index] -ceq $span.lines[$index]) "Gerber 좌표 행이 원문 사본과 다릅니다. $($member.path)"
                            }
                        }
                    }
                    [ordered]@{
                        path = $member.path
                        sha256 = $member.sha256
                        bytes = $data.Length
                        gerber_spans_checked = $member.spans.Count
                        pdf_pages_referenced = $member.pdf_pages
                    }
                }
            )
        }
        finally
        {
            $inner.Dispose()
        }
    }
    finally
    {
        $innerSource.Dispose()
    }
    return [ordered]@{
        schema = 'rfad.literature-source-review/0.1'
        geometry_id = 'G031'
        archive_sha256 = $Evidence.archive_sha256
        inner_sha256 = $Evidence.inner_sha256
        members = $members
        source_identity_checked = $true
        whole_board_reproduced = $false
        physics_verified = $false
        measurement_verified = $false
    }
}

function Read-PrintedReport($PrintedCards)
{
    $sources = @(
        foreach ($card in $PrintedCards)
        {
            $evidence = $card.evidence
            $file = Get-TemplateSource $evidence.path $evidence.sha256
            [ordered]@{
                geometry_id = $evidence.geometry_id
                path = $evidence.path
                sha256 = $evidence.sha256
                bytes = $file.Length
                pdf_pages_referenced = $evidence.pdf_pages
            }
        }
    )
    return [ordered]@{
        schema = 'rfad.printed-source-review/0.1'
        sources = $sources
        source_identity_checked = $true
        visual_review_automated = $false
        physics_verified = $false
    }
}

if ($Printed)
{
    $printedCards = @($cards | Where-Object { $_.schema -ceq 'rfad.template-card/0.3' })
    Assert-Validation ($printedCards.Count -eq 3) '공개 인쇄 문헌 카드 3개가 필요합니다.'
    $result = Read-PrintedReport $printedCards
}
else
{
    $g031 = @($cards | Where-Object { $_.template_id -ceq 'literature.g031_pca20006_arc' })
    Assert-Validation ($g031.Count -eq 1) '공개 G031 문헌 카드가 필요합니다.'
    $result = Read-G031Report $g031[0].evidence
}
Write-ValidationReport $Report $result
ConvertTo-Json -InputObject $result -Depth 25
