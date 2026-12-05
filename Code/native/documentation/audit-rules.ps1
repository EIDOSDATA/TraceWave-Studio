<#
.SYNOPSIS
    @brief 승인 요구, 절과 검수 사례 및 공개 API의 소유 관계를 확인한다.
#>

function Assert-AuditIds($Actual, $Expected, [string] $Label)
{
    $ids = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($id in $Actual)
    {
        Assert-Validation ($id -and $ids.Add($id)) "$Label 식별자가 중복되거나 비었습니다. $id"
    }
    Assert-Validation ($ids.SetEquals([string[]]@($Expected))) "$Label 식별자의 누락 또는 미승인 값이 있습니다."
}

function Assert-AuditTrace($Audit)
{
    $criteria = @{}
    foreach ($criterion in $Audit.acceptance_criteria)
    {
        Assert-Validation (!$criteria.ContainsKey($criterion.id)) "AC가 중복됩니다. $($criterion.id)"
        $criteria[$criterion.id] = $criterion
    }
    $expected = @($criteria.Keys | ForEach-Object { $_ -creplace '-AC\d+$', '' } | Sort-Object -Unique)
    Assert-Validation ($criteria.Count -eq 404 -and $expected.Count -eq 141 -and $Audit.acceptance_subcases.Count -eq 407) `
        '승인 요구 141개와 AC 404개 및 검수 사례 407개가 필요합니다.'
    Assert-AuditIds ($Audit.requirements | ForEach-Object { $_.id }) $expected '요구'
    $groups = @(1..30 | ForEach-Object { 'VT-{0:000}' -f $_ })
    Assert-AuditIds ($Audit.verification_groups | ForEach-Object { $_.id }) $groups 'VT'
    Assert-AuditIds ($Audit.acceptance_subcases.ac_id | Sort-Object -Unique) $criteria.Keys '검수에서 다룬 AC'
    $owners = @{}
    foreach ($requirement in $Audit.requirements)
    {
        $id = $requirement.id
        $owners[$id] = $requirement
        $owned = @($criteria.Keys | Where-Object { $_.StartsWith("$id-AC", [StringComparison]::Ordinal) })
        Assert-AuditIds $requirement.acceptance_criteria $owned "요구의 AC 연결 $id"
        Assert-Validation ($requirement.verification_groups.Count -and $requirement.verification_groups.Count -eq
            @($requirement.verification_groups | Sort-Object -Unique).Count -and
            !($requirement.verification_groups | Where-Object { $_ -cnotin $groups })) "요구의 VT 연결이 다릅니다. $id"
        Assert-Validation ($requirement.acceptance_status -ceq 'open') "감사에서 요구의 수용 판정을 변경했습니다. $id"
    }
    $subcases = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($case in $Audit.acceptance_subcases)
    {
        $id = $case.ac_id
        $match = [regex]::Match($case.subcase, '^(VT-\d{3})/' + [regex]::Escape($id) + '\.(R[123])$')
        Assert-Validation ($subcases.Add($case.subcase) -and $match.Success) "검수 사례의 AC 귀속이 다릅니다. $($case.subcase)"
        $owner = $owners[$id -creplace '-AC\d+$', '']
        $group = $match.Groups[1].Value
        $stage = $match.Groups[2].Value
        Assert-Validation ($group -cin $groups -and $group -cin $owner.verification_groups) "검수 사례의 VT가 요구 연결에 없습니다. $($case.subcase)"
        $originalStage, $selectedStage = $case.stage -csplit ';', 2
        Assert-Validation ($selectedStage -and $originalStage.Trim() -ceq $criteria[$id].stage -and $selectedStage.Trim() -ceq $stage -and
            $stage -cin $criteria[$id].stage.Split('/')) "검수 사례 단계가 승인 원문과 다릅니다. $($case.subcase)"
        Assert-Validation ($case.acceptance_status -ceq 'open') "감사에서 검수 사례의 수용 판정을 변경했습니다. $($case.subcase)"
    }
    Assert-AuditIds ($Audit.verification_groups | ForEach-Object { $_.subcases }) $subcases 'VT별 검수 사례'
    foreach ($group in $Audit.verification_groups)
    {
        Assert-Validation ($group.acceptance_status -ceq 'open' -and
            !($group.subcases | Where-Object { !$_.StartsWith("$($group.id)/", [StringComparison]::Ordinal) })) "다른 VT의 검수 사례가 연결됐습니다. $($group.id)"
    }

    $supplemental = @(1..5 | ForEach-Object { 'DES-URS-{0:000}' -f $_ }) + @(1..7 | ForEach-Object { 'GUI-SPIKE-{0:000}' -f $_ })
    Assert-AuditIds ($Audit.supplemental_design_conditions | ForEach-Object { $_.id }) $supplemental '보충 조건'
    Assert-Validation (!($Audit.supplemental_design_conditions | Where-Object { $_.acceptance_status -cne 'open' })) '보충 조건의 수용 판정이 바뀌었습니다.'
    Assert-AuditIds ($Audit.public_api | ForEach-Object { $_.id }) (1..30 | ForEach-Object { 'API-{0:000}' -f $_ }) '공개 API'
    $methods = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($api in $Audit.public_api)
    {
        Assert-Validation ($api.method -and $methods.Add($api.method)) "공개 API 메서드가 중복되거나 비었습니다. $($api.method)"
        Assert-Validation ($api.advertised -eq ($null -ne $api.descriptor) -and $api.full_contract_accepted -eq $false) "API 공개 또는 수용 상태가 다릅니다. $($api.id)"
        if ($api.advertised)
        {
            Assert-Validation ($api.descriptor.api_id -ceq $api.id) "공개 API 식별자와 코어 응답이 다릅니다. $($api.method)"
        }
    }
    Assert-Validation ($Audit.physics_validated -eq $false -and $Audit.fabrication_validated -eq $false -and
        $Audit.measurement_validated -eq $false) '정적 감사의 물리·제조·측정 판정이 바뀌었습니다.'
}
