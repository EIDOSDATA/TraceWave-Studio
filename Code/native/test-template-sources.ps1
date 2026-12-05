<#
.SYNOPSIS
    @brief 보존한 문헌 원문과 해시가 다른 격리 입력을 각각 검증한다.
#>
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'documentation/validation.ps1')
$verify = Join-Path $PSScriptRoot 'verify-template-sources.ps1'
$zip = & $verify | ConvertFrom-Json -AsHashtable
$pdf = & $verify -Printed | ConvertFrom-Json -AsHashtable

Assert-Validation ($zip.geometry_id -ceq 'G031' -and $zip.members.Count -eq 3 -and
    $zip.members[0].gerber_spans_checked -eq 3 -and $zip.source_identity_checked -and
    !$zip.whole_board_reproduced -and !$zip.physics_verified) 'G031의 원문 확인 범위가 다릅니다.'
Assert-Validation ((Test-ValidationSequence @($pdf.sources.geometry_id) @('G001', 'G008', 'G009')) -and
    $pdf.source_identity_checked -and !$pdf.visual_review_automated -and !$pdf.physics_verified) 'PDF의 원문 확인 범위가 다릅니다.'

$cards = Read-ValidationJson (Join-Path $PSScriptRoot 'src/project/template/cards.json')
$g031 = $cards | Where-Object template_id -CEQ 'literature.g031_pca20006_arc'
$cases = @(@{Path = $g031.evidence.archive_path; Printed = $false},
    @{Path = $pdf.sources[0].path; Printed = $true})
$tempRoot = [IO.Path]::TrimEndingDirectorySeparator([IO.Path]::GetFullPath([IO.Path]::GetTempPath()))
$fixture = [IO.Directory]::CreateTempSubdirectory('tracewave-literature-')
try
{
    foreach ($case in $cases)
    {
        $path = Join-Path $fixture.FullName $case.Path
        [void][IO.Directory]::CreateDirectory((Split-Path -Parent $path))
        [IO.File]::WriteAllText($path, '검증용으로 바꾼 원문')
        $failure = $null
        try
        {
            & $verify -Repository $fixture.FullName -Printed:$case.Printed | Out-Null
        }
        catch
        {
            $failure = $_.Exception.Message
        }
        Assert-Validation ($failure -like '원문 해시가 다릅니다.*') "변경한 원문을 검증 단계에서 차단해야 합니다. $($case.Path)"
    }
}
finally
{
    $actual = (Resolve-Path -LiteralPath $fixture.FullName).Path
    Assert-Validation ([IO.Path]::GetDirectoryName($actual) -eq $tempRoot) '임시 원문 시험 폴더의 위치가 다릅니다.'
    Remove-Item -LiteralPath $actual -Recurse -Force
}
'G031 중첩 원문과 문헌 PDF 3건을 확인했고 별도 사본의 ZIP·PDF 해시 변경을 거절했습니다.'
