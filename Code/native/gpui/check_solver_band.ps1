<#
.SYNOPSIS
    @brief 독립 사본에서 해석 대역 채택 이름이 이동과 취소를 구별하는지 검증한다.
#>

# @brief 화면 밖 단추를 좌표로 누르지 않고 지정한 컨트롤에 초점을 준 뒤 Enter로 연다.
function Open-SolverBandControl($Window, [string] $Id)
{
    (Get-SolverReviewElement $Window $Id).SetFocus()
    Wait-ForUi { (Get-SolverReviewElement $Window $Id).Current.HasKeyboardFocus } "$Id 선택" | Out-Null
    Send-SolverReviewKey $Window 13
}

<#
.SYNOPSIS
    @brief 대역 채택과 다른 화면으로 이동하는 시도를 구별하고 명시적으로 취소한다.
.PARAMETER Window
    @param Window 검사 대상 본창.
.PARAMETER Folder
    @param Folder 해석 조건과 대역 출처를 저장한 독립 프로젝트 사본.
.PARAMETER SourceId
    @param SourceId 저장 목표 또는 완료 결과의 ID.
.PARAMETER Historical
    @param Historical 과거 대역 재사용 경로를 선택한다.
#>
function Test-SolverBand($Window, [string] $Folder, [Guid] $SourceId, [switch] $Historical)
{
    $state = Join-Path $Folder 'state.json'
    $before = (Get-FileHash -LiteralPath $state).Hash
    $comparison = 'solver-target-comparison'
    $action = 'solver-target-adoption'
    $choice = "solver-target-choice-$SourceId"
    if ($Historical)
    {
        $comparison = 'solver-historical'
        $action = 'solver-executed-adoption'
        $choice = "solver-historical-result-$SourceId"
    }
    Invoke-Button (Get-SolverReviewElement $Window 'show-solver-conditions')
    Assert-SolverReviewFocus $Window 'solver-conditions-heading'
    $condition = (Get-SolverReviewElement $Window 'solver-condition-selected-id').Current.Name
    Open-SolverBandControl $Window "$comparison-open"
    Open-SolverBandControl $Window $choice
    Open-SolverBandControl $Window "$action-open"
    $name = "$action-name"
    $draft = '미적용 이름 검수'
    Assert-SolverReviewFocus $Window $name
    Set-Value (Get-SolverReviewElement $Window $name) $draft

    $pattern = [System.Windows.Automation.SelectionItemPattern]::Pattern
    $tab = 'solver-conditions-grid-tab'
    (Get-SolverReviewElement $Window $tab).SetFocus()
    Assert-SolverReviewFocus $Window $tab
    (Get-SolverReviewElement $Window $tab).GetCurrentPattern($pattern).Select()
    Assert-SolverReviewFocus $Window $name
    Get-SolverReviewElement $Window "$action-error" | Out-Null
    Open-SolverBandControl $Window "$comparison-close"
    Assert-SolverReviewFocus $Window $name
    Open-SolverBandControl $Window 'show-design'
    Assert-SolverReviewFocus $Window $name
    if ((Read-Value (Get-SolverReviewElement $Window $name)) -cne $draft -or
        (Get-SolverReviewElement $Window 'solver-condition-selected-id').Current.Name -cne $condition)
    {
        throw '화면 이동 시 채택할 조건 또는 입력한 이름이 바뀌었습니다.'
    }

    Send-SolverReviewKey $Window 27
    Assert-SolverReviewFocus $Window "$action-open"
    Open-SolverBandControl $Window "$comparison-close"
    Assert-SolverReviewFocus $Window "$comparison-open"
    if ((Get-FileHash -LiteralPath $state).Hash -cne $before)
    {
        throw '채택 취소 후 프로젝트 상태가 변경됐습니다.'
    }
    Write-Host "대역 출처 $SourceId · 탭과 화면 이동 차단, 이름 보존과 취소 후 상태 해시 대조 통과"
}
