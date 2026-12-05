<#
.SYNOPSIS
    @brief 승인 요구와 검수 연결, 보존 구현 근거 및 현재 Rust 공개 기능을 대조한다.
.PARAMETER Core
    @param Core 실제 capabilities.get을 호출할 tracewave-core 실행 파일이다.
.PARAMETER Report
    @param Report 별도 경로에 기록할 현행 감사 JSON이다.
.PARAMETER MarkdownReport
    @param MarkdownReport 현행 기능별 대조를 기록할 Markdown 경로다.
.PARAMETER Check
    @param Check 지정한 기존 보고서의 재현성만 검사한다.
#>
[CmdletBinding()]
param([Parameter(Mandatory)] [string] $Core, [string] $Report, [string] $MarkdownReport, [switch] $Check)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'documentation/validation.ps1')
. (Join-Path $PSScriptRoot 'documentation/audit-input.ps1')
. (Join-Path $PSScriptRoot 'documentation/audit-rules.ps1')
$code = Split-Path -Parent $PSScriptRoot
$root = Split-Path -Parent $code
$docs = Join-Path $root '01_개발문서'
$auditPath = Join-Path $docs '07_검증/01_구현감사'
$auditEncoding = [Text.UTF8Encoding]::new($false, $true)
$auditGit = (Get-Command git -CommandType Application | Select-Object -First 1).Source
$auditEvidence = @{}

Assert-Validation (!$Check -or ($Report -or $MarkdownReport)) '재현 검사에는 작성된 보고서 경로를 지정하십시오.'
foreach ($path in @($Report, $MarkdownReport) | Where-Object { $_ })
{
    $relative = [IO.Path]::GetRelativePath($auditPath, [IO.Path]::GetFullPath($path))
    Assert-Validation ($relative.StartsWith('..' + [IO.Path]::DirectorySeparatorChar)) '현행 감사 보고서는 보존 구현 감사 폴더 밖에 쓰십시오.'
}

function Get-AuditIds([string] $Text, [string] $Prefix)
{
    $found = [regex]::Matches($Text, '\[(' + $Prefix + '-\d{3})\]')
    return @($found | ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique)
}

$designNames = @('03_RFAD_사용자_요구사항.md', '06_RFAD_기능_설계.md', '11_RFAD_해석기_어댑터_계약.md',
    '14_RFAD_검증과_수용_기준.md', '17_RFAD_요구사항_추적표.md', '24_RFAD_GUI_선정과_성능_설계.md')
$pathMap = Read-ValidationJson (Join-Path $docs '10_문서목록/01_이전경로대응.json')
$designText = @{}
$designReferences = [Collections.Generic.List[object]]::new()
$approvedReferences = [Collections.Generic.List[object]]::new()
foreach ($name in $designNames)
{
    $key = "01_Docs/$name"
    $relative = $pathMap.paths[$key]
    $original = $pathMap.approved_baseline_paths[$key]
    Assert-Validation ($relative -cmatch '^01_개발문서/(?!12_보관이력/)' -and
        $original -cmatch '^01_개발문서/12_보관이력/01_승인기준선/') "현행 또는 승인 원문의 경로가 다릅니다. $name"
    $path = Join-Path $root $relative
    $frozen = Join-Path $root $original
    $designText[$name] = Get-AuditText $path
    $designReferences.Add((Get-AuditReference $path $designText[$name]))
    $approvedReferences.Add((Get-AuditReference $frozen (Get-AuditText $frozen)))
}

$history = Read-ValidationJson (Join-Path $auditPath '03_구현추적.json')
$functions = @()
$inputs = [Collections.Generic.List[object]]::new()
foreach ($name in @('01_설계기능.json', '02_해석기능.json'))
{
    $path = Join-Path $auditPath $name
    $functions += @(Read-ValidationJson $path)
    $inputs.Add((Get-AuditReference $path (Get-AuditText $path)))
}
Assert-AuditIds ($functions | ForEach-Object {$_.id}) (1..46 | ForEach-Object {'FN-{0:000}' -f $_}) 'FN'
$functionIndex = @{}
foreach ($row in $functions)
{
    $functionIndex[$row.id] = $row
    Assert-Validation ($row.implementation_status -cin @('partial', 'not_implemented', 'implemented_scope', 'deferred') -and
        $row.gaps.Count -and ($row.next_steps.Count -or $row.implementation_status -ceq 'deferred') -and
        !($row.next_steps | Where-Object { ($_ -isnot [int] -and $_ -isnot [long]) -or $_ -notin 2..13 })) "검토 상태·남은 범위·담당 단계가 필요합니다. $($row.id)"
    foreach ($category in @('code', 'tests', 'evidence'))
    {
        foreach ($evidence in $row[$category])
        {
            Resolve-AuditEvidence $evidence
        }
    }
}

$criteria = [ordered]@{}
$requirementSource = $designText[$designNames[0]]
foreach ($match in [regex]::Matches($requirementSource, '(?m)^- \*\*([A-Z]+(?:-[A-Z]+)?-\d{3}-AC\d+)\*\*\s*,\s*(.*?)\s*,\s*출처 (.*?): (.+)$'))
{
    $id = $match.Groups[1].Value
    Assert-Validation (!$criteria.Contains($id)) "AC가 중복됩니다. $id"
    $criteria[$id] = [ordered]@{id = $id; stage = $match.Groups[2].Value; source = $match.Groups[3].Value; text = $match.Groups[4].Value}
}
Assert-Validation ($criteria.Count -eq 404) '승인 원문 AC 404개를 확인해야 합니다.'

$cases = [Collections.Generic.List[object]]::new()
$requirements = @(foreach ($line in ($designText[$designNames[4]] -split "`n"))
{
    if ($line.StartsWith('| <a id="trace-', [StringComparison]::Ordinal))
    {
        $columns = ($line.Split('|'))[1..($line.Split('|').Length - 2)] | ForEach-Object { $_.Trim() }
        $id = [regex]::Match($columns[0], '\[([A-Z]+(?:-[A-Z]+)?-\d{3})\]').Groups[1].Value
        $references = @(Get-AuditIds $columns[3] 'FN')
        $groups = @(Get-AuditIds $columns[4] 'VT')
        $linked = @($criteria.Keys | Where-Object { $_.StartsWith("$id-AC", [StringComparison]::Ordinal) })
        Assert-Validation ($id -and $linked.Count -and $references.Count -and
            !($references | Where-Object { !$functionIndex.ContainsKey($_) })) "요구의 AC 또는 FN 연결이 다릅니다. $id"
        $record = [ordered]@{id = $id; stage = ($columns[0] -csplit '<br>')[-1]; functions = $references;
            verification_groups = $groups; acceptance_criteria = $linked; acceptance_status = 'open';
            evidence_scope = 'linked_function_review_not_clause_pass';
            next_steps = @($references | ForEach-Object { $functionIndex[$_].next_steps } | Sort-Object -Unique)}
        $record
    }
    elseif ($line -cmatch '^\| \[([A-Z]+(?:-[A-Z]+)?-\d{3}-AC\d+)\]')
    {
        $id = $Matches[1]
        $columns = ($line.Split('|'))[1..($line.Split('|').Length - 2)] | ForEach-Object { $_.Trim() }
        Assert-Validation ($criteria.Contains($id)) "승인 원문에 AC가 없습니다. $id"
        $cases.Add([ordered]@{ac_id = $id; stage = $columns[1]; subcase = $columns[2].Trim('`'); assertion_summary = $columns[3];
            required_evidence = $columns[4].Split(','); acceptance_status = 'open'})
    }
})
$casesByGroup = @{}
foreach ($case in $cases)
{
    $group = ($case.subcase -csplit '/', 2)[0]
    if (!$casesByGroup.ContainsKey($group))
    {
        $casesByGroup[$group] = [Collections.Generic.List[string]]::new()
    }
    $casesByGroup[$group].Add($case.subcase)
}
$verification = @(foreach ($part in ([regex]::Split($designText[$designNames[3]], '(?m)(?=^### VT-)') | Select-Object -Skip 1))
{
    $match = [regex]::Match($part, '^### (VT-\d{3}) - (.+)')
    $group = $match.Groups[1].Value
    $stage = [regex]::Match($part, '(?m)^\*\*단계:.+$')
    Assert-Validation ($match.Success -and $stage.Success) "승인 VT의 이름과 단계가 다릅니다. $group"
    [ordered]@{id = $group; title = $match.Groups[2].Value; stage_contract = $stage.Value; acceptance_status = 'open';
        subcases = if ($casesByGroup.ContainsKey($group)) { $casesByGroup[$group].ToArray() } else { @() }}
})
$supplemental = @(foreach ($match in [regex]::Matches(($requirementSource + "`n" + $designText[$designNames[5]]), '(?m)^\| ((?:DES-URS|PERF|GUI-SPIKE)-\d{3}) \|.*$'))
{
    [ordered]@{id = $match.Groups[1].Value; specified_row = $match.Value; acceptance_status = 'open'}
})
$runtimePath = (Get-Item -LiteralPath $Core).FullName
$runtime = Read-NativeAuditCapabilities $runtimePath
$methods = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
$apis = @(foreach ($match in [regex]::Matches($designText[$designNames[2]], '(?m)^\| (API-\d{3}) `([^`]+)`'))
{
    $id = $match.Groups[1].Value
    $method = $match.Groups[2].Value
    [void]$methods.Add($method)
    $descriptor = $runtime.methods[$method]
    [ordered]@{id = $id; method = $method; advertised = [bool]$descriptor; descriptor = $descriptor; full_contract_accepted = $false}
})
Assert-Validation (Test-ValidationSequence @($apis.method) @($history.public_api.method)) '보존 감사의 승인 메서드 순서가 다릅니다.'

$profiles = [ordered]@{}
$extensions = [ordered]@{}
foreach ($key in $runtime.Keys)
{
    if ($key.EndsWith('_profile', [StringComparison]::Ordinal) -or $key -cin @('profile', 'tested_envelopes', 'transport'))
    {
        $profiles[$key] = $runtime[$key]
    }
}
foreach ($method in ($runtime.methods.Keys | Sort-Object))
{
    if (!$methods.Contains($method))
    {
        $extensions[$method] = $runtime.methods[$method]
    }
}
$result = [ordered]@{
    schema = 'rfad.implementation-audit/0.1'
    design_baseline = $history.design_baseline
    initial_review_date_kst = $history.initial_review_date_kst
    initial_reviewed_commit = $history.initial_reviewed_commit
    review_date_kst = $history.review_date_kst
    reviewed_commit = $history.reviewed_commit
    working_tree_review = $true
    scope = $history.scope
    generator = Get-AuditReference $PSCommandPath (Get-AuditText $PSCommandPath)
    review_inputs = $inputs.ToArray()
    design_sources = $designReferences.ToArray()
    approved_design_sources = $approvedReferences.ToArray()
    design_source_scope = $history.design_source_scope
    functions = @($functions | Sort-Object { $_.id })
    requirements = $requirements
    acceptance_criteria = @($criteria.Values)
    acceptance_subcases = $cases.ToArray()
    verification_groups = $verification
    public_api = $apis
    supplemental_design_conditions = $supplemental
    source_and_test_files = @($auditEvidence.Keys | Sort-Object | ForEach-Object { $auditEvidence[$_].reference })
    capability_scope = 'native_temporary_workspace_capabilities_only'
    native_core_sha256 = Get-ValidationSha256 $runtimePath
    capability_profiles = $profiles
    extension_methods = $extensions
    physics_validated = $false
    fabrication_validated = $false
    measurement_validated = $false
}
Assert-AuditTrace $result
if ($Report)
{
    if ($Check)
    {
        $previous = Get-AuditText ([IO.Path]::GetFullPath($Report))
        $encoded = (ConvertTo-Json -InputObject $result -Depth 30).Replace("`r`n", "`n") + "`n"
        Assert-Validation ($previous -ceq $encoded) '감사 JSON이 현재 입력과 코어 기능 응답으로 재현되지 않습니다.'
    }
    else
    {
        Write-ValidationReport $Report $result
    }
}
if ($MarkdownReport)
{
    Write-AuditMarkdown $MarkdownReport $result -Check:$Check
}
ConvertTo-Json -InputObject ([ordered]@{requirements = $requirements.Count; acs = $criteria.Count; subcases = $cases.Count;
    functions = $functions.Count; verification_groups = $verification.Count; apis = $apis.Count;
    native_advertised_apis = @($apis | Where-Object advertised).Count; native_extensions = $extensions.Count;
    supplemental_conditions = $supplemental.Count; source_and_test_files = $auditEvidence.Count; acceptance_passes_claimed = 0;
    mode = if ($Check) { 'checked' } elseif ($Report -or $MarkdownReport) { 'generated' } else { 'inspected' }}) -Compress
