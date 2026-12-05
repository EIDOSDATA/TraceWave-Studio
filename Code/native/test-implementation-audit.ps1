<#
.SYNOPSIS
    @brief 현행 감사의 원래 연결과 잘못된 식별자, 귀속, 판정의 거절을 검증한다.
.PARAMETER Report
    @param Report 실제 코어를 읽어 생성한 현행 구현 감사 JSON이다.
#>
[CmdletBinding()]
param([Parameter(Mandatory)] [string] $Report)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'documentation/validation.ps1')
. (Join-Path $PSScriptRoot 'documentation/audit-input.ps1')
. (Join-Path $PSScriptRoot 'documentation/audit-rules.ps1')
$source = [IO.File]::ReadAllText([IO.Path]::GetFullPath($Report))
$valid = ConvertFrom-Json -InputObject $source -AsHashtable
Assert-AuditTrace $valid
Assert-Validation (($valid.acceptance_subcases | Where-Object ac_id -CEQ 'NFR-003-AC01').assertion_summary -match '취소' -and
    ($valid.acceptance_subcases | Where-Object ac_id -CEQ 'NFR-001-AC02').assertion_summary -match '배율') `
    '수용 명세의 취소와 배율 검수 조건이 없습니다.'

$tests = @(
    @('누락 VT', '요구의 VT 연결', { param($audit); $audit.requirements[0].verification_groups = @('VT-999') }),
    @('다른 AC', '검수 사례의 AC 귀속', { param($audit); $audit.acceptance_subcases[0].subcase = 'VT-999/UNRELATED.R1' }),
    @('중복 VT', 'VT 식별자가 중복', { param($audit); $audit.verification_groups[1].id = $audit.verification_groups[0].id }),
    @('중복 API', '공개 API 식별자가 중복', { param($audit); $audit.public_api[1].id = $audit.public_api[0].id }),
    @('중복 보충 조건', '보충 조건 식별자가 중복', { param($audit); $audit.supplemental_design_conditions[1].id = $audit.supplemental_design_conditions[0].id }),
    @('철회 권장 성능 조건', '보충 조건 식별자의 누락 또는 미승인', { param($audit); $audit.supplemental_design_conditions += @{id = 'PERF-001'} }),
    @('다른 요구의 VT', '검수 사례의 VT가 요구 연결', {
        param($audit)
        $case = $audit.acceptance_subcases[0]
        $owner = $audit.requirements | Where-Object { $case.ac_id -cin $_.acceptance_criteria }
        $other = $audit.verification_groups | Where-Object { $_.id -cnotin $owner.verification_groups } | Select-Object -First 1
        $case.subcase = $other.id + '/' + ($case.subcase -split '/', 2)[1]
    }),
    @('다른 수용 단계', '검수 사례 단계', { param($audit); $audit.acceptance_subcases[0].stage = 'M/R2; R1' }),
    @('다른 요구의 AC', '요구의 AC 연결', { param($audit); $audit.requirements[0].acceptance_criteria[0] = $audit.requirements[1].acceptance_criteria[0] }),
    @('다른 공개 식별자', '공개 API 식별자와 코어 응답', { param($audit); ($audit.public_api | Where-Object advertised | Select-Object -First 1).descriptor.api_id = 'API-999' }),
    @('누락 하위 검수', 'VT별 검수 사례 식별자의 누락', {
        param($audit)
        $group = $audit.verification_groups | Where-Object { $_.subcases.Count -ge 2 } | Select-Object -First 1
        $group.subcases = @($group.subcases | Select-Object -Skip 1)
    }),
    @('검수 합격 강제', '검수 사례의 수용 판정을 변경', { param($audit); $audit.acceptance_subcases[0].acceptance_status = 'passed' })
)
foreach ($test in $tests)
{
    $description, $message, $mutate = $test
    $copy = ConvertFrom-Json -InputObject $source -AsHashtable
    & $mutate $copy
    try
    {
        Assert-AuditTrace $copy
        throw "잘못된 감사를 수용했습니다. $description"
    }
    catch
    {
        if (!$_.Exception.Message.Contains($message))
        {
            throw
        }
    }
}

$evidence = @'
class Evidence:
    """
    def fake_symbol():
        pass
    """
    def test_approved(self):
        pass
'@
Assert-AuditTestSymbol $evidence 'Evidence.test_approved' '문자열 안의 선언 시험'
try
{
    Assert-AuditTestSymbol $evidence 'Evidence.fake_symbol' '문자열 안의 선언 시험'
    throw '문서 문자열 안의 시험 심볼을 수용했습니다.'
}
catch
{
    if (!$_.Exception.Message.StartsWith('시험 심볼이 없습니다.'))
    {
        throw
    }
}
ConvertTo-Json -InputObject @{valid_report = 'accepted'; invalid_cases_rejected = $tests.Count + 1} -Compress
