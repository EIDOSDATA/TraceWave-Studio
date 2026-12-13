<#
.SYNOPSIS
    @brief 연구를 제출하거나 저장하지 않고 수준별 오류, 진행 복귀와 초안 폐기를 검사한다.
#>

# @brief 이름과 잘못된 입력 원문을 모두 대조해 빈 초안을 다시 연 경우도 검출한다.
function Assert-StudyDraftValues($Window, [string] $Name, [string] $Level)
{
    if ((Read-Value (Get-SolverReviewElement $Window 'grid-study-name')) -cne $Name -or
        (Read-Value (Get-SolverReviewElement $Window 'grid-study-level-1')) -cne $Level)
    {
        throw '연구 이름 또는 두 번째 수준의 입력이 달라졌습니다.'
    }
}

<#
.SYNOPSIS
    @brief 연구 탭의 초점과 미저장 입력, 취소 뒤의 상태 파일을 검증한다.
.PARAMETER Window
    @param Window UI Automation으로 찾은 본창.
.PARAMETER Folder
    @param Folder 단일 급전 조건을 가진 독립 프로젝트 사본.
#>
function Test-GridStudyDraft($Window, [string] $Folder)
{
    $state = Join-Path $Folder 'state.json'
    $before = (Get-FileHash -LiteralPath $state).Hash
    $name = '수준별 오류 위치 검수'
    $invalid = '잘못된 수치'
    $pattern = [System.Windows.Automation.SelectionItemPattern]::Pattern
    Invoke-Button (Get-SolverReviewElement $Window 'show-solver-review')
    Invoke-Button (Get-SolverReviewElement $Window 'solver-input-study')
    Assert-SolverReviewFocus $Window 'grid-study-name'
    Set-Value (Get-SolverReviewElement $Window 'grid-study-name') $name
    Invoke-Button (Get-SolverReviewElement $Window 'grid-study-level-add')
    Set-Value (Get-SolverReviewElement $Window 'grid-study-level-1') $invalid
    Invoke-Button (Get-SolverReviewElement $Window 'grid-study-check')
    if (!(Get-SolverReviewElement $Window 'grid-study-error').Current.Name.Contains('grid_levels_mm[1]'))
    {
        throw '두 번째 수준의 진단 경로가 맞지 않습니다.'
    }
    Assert-SolverReviewFocus $Window 'grid-study-level-1'
    Invoke-Button (Get-SolverReviewElement $Window 'grid-study-close')
    Wait-ForUi { (Get-SolverReviewElement $Window 'grid-study-keep').Current.HasKeyboardFocus } '입력 유지 기본 초점' | Out-Null
    Send-SolverReviewKey $Window 27
    Assert-StudyDraftValues $Window $name $invalid

    foreach ($page in 'recording', 'criteria', 'setup')
    {
        $id = "grid-study-tab-$page"
        (Get-SolverReviewElement $Window $id).GetCurrentPattern($pattern).Select()
        Wait-ForUi { (Get-SolverReviewElement $Window $id).GetCurrentPattern($pattern).Current.IsSelected } $id | Out-Null
        (Get-SolverReviewElement $Window 'grid-study-tab-progress').GetCurrentPattern($pattern).Select()
        Invoke-Button (Get-SolverReviewElement $Window 'study-progress-setup')
        $expected = if ($page -eq 'setup') { 'grid-study-name' } else { 'grid-study-header' }
        Assert-SolverReviewFocus $Window $expected
        if (!(Get-SolverReviewElement $Window $id).GetCurrentPattern($pattern).Current.IsSelected)
        {
            throw "$id 복귀 실패"
        }
    }
    Assert-StudyDraftValues $Window $name $invalid
    Invoke-Button (Get-SolverReviewElement $Window 'grid-study-close')
    Invoke-Button (Get-SolverReviewElement $Window 'grid-study-discard')
    Get-SolverReviewElement $Window 'solver-input-heading' | Out-Null
    if ((Get-FileHash -LiteralPath $state).Hash -cne $before)
    {
        throw '연구 편집 취소 후 프로젝트 상태가 달라졌습니다.'
    }
    Write-Output '격자 수준 오류 위치, 연구 탭 복귀, 초안 유지·폐기와 상태 해시 대조 통과'
}
