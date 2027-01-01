<#
.SYNOPSIS
    @brief check_windows_uia.ps1이 연 독립 사본에서 실행 전 입력 검사와 메시 탭의 접근성을 검증한다.
#>

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

public static class TraceWaveSolverReviewProbe
{
    [DllImport("user32.dll")]
    public static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    public static extern bool PostMessage(IntPtr window, int message, IntPtr key, IntPtr data);
}
'@

# @brief 현재 검수 창에 포함된 요소를 프레임 교체 후 다시 찾는다.
function Get-SolverReviewElement($Window, [string] $Id)
{
    $condition = [System.Windows.Automation.PropertyCondition]::new($element::AutomationIdProperty, $Id)
    Wait-ForUi { $Window.FindFirst($search::Descendants, $condition) } $Id
}

# @brief 전역 키보드를 사용하지 않고 시험 프로세스의 본창에만 Tab, Enter 또는 Esc를 보낸다.
function Send-SolverReviewKey($Window, [ValidateSet(9, 13, 27)] [int] $Key)
{
    $handle = [intptr] $Window.Current.NativeWindowHandle
    if ($process.HasExited -or $Window.Current.ProcessId -ne $process.Id -or
        ![TraceWaveSolverReviewProbe]::PostMessage($handle, 256, $Key, 1) -or
        ![TraceWaveSolverReviewProbe]::PostMessage($handle, 257, $Key, 1))
    {
        throw "해석 검수 창에 키를 전달할 수 없습니다. $Key"
    }
}

# @brief 긴 보고서는 첫 행, 단추와 탭은 전체 높이가 고정 도구와 도크 사이에 들어와야 한다.
function Assert-SolverReviewFocus($Window, [string] $Id)
{
    Wait-ForUi {
        $item = (Get-SolverReviewElement $Window $Id).Current
        $area = (Get-SolverReviewElement $Window 'project-workspace').Current.BoundingRectangle
        $box = $item.BoundingRectangle
        $section = $Id -in @('solver-input-report', 'solver-input-material-detail',
            'solver-review-mesh-plot-focus', 'solver-review-mesh-resources-focus')
        $height = if ($section) { [Math]::Min($box.Height, 48.0) } else { $box.Height }
        $item.HasKeyboardFocus -and $height -gt 0 -and $box.Top -ge $area.Top -and
            ($box.Top + $height) -le $area.Bottom
    } "$Id 초점과 표시 위치" | Out-Null
}

# @brief 탭의 선택 상태와 실제 내용, 제목 초점이 함께 바뀌는지 검사한다.
function Assert-SolverReviewPage($Window, [string] $Id, [string] $Title)
{
    $pattern = [System.Windows.Automation.SelectionItemPattern]::Pattern
    Wait-ForUi {
        $tab = Get-SolverReviewElement $Window $Id
        $tab.GetCurrentPattern($pattern).Current.IsSelected -and
            (Get-SolverReviewElement $Window 'solver-input-heading').Current.Name -ceq $Title
    } "$Id 선택과 제목" | Out-Null
    Assert-SolverReviewFocus $Window 'solver-input-heading'
}

# @brief 속성과 자원 표의 셀 수, 메모리, 처리 시간, 실행 한도가 같은 계산 입력을 가리키는지 검사한다.
function Assert-MeshProperties($Window)
{
    $rows = @(
        @('cells', 'solver-review-mesh-resource-1-1', '셀 '),
        @('memory', 'solver-output-budget-memory-1', '메모리 '),
        @('time', 'solver-output-budget-time-1', '예상 시간 ')
    )
    foreach ($row in $rows)
    {
        $summary = (Get-SolverReviewElement $Window "solver-review-mesh-$($row[0])").Current.Name
        $detail = (Get-SolverReviewElement $Window $row[1]).Current.Name
        if (!$detail -or $summary -cne ($row[2] + $detail))
        {
            throw "메시 속성과 상세 표 불일치 · $summary · $detail"
        }
    }
    $limit = (Get-SolverReviewElement $Window 'solver-output-budget-time-limit-1').Current.Name
    $message = (Get-SolverReviewElement $Window 'solver-review-mesh-limit').Current.Name
    if (!$limit -or !$message.Contains("상한 $limit") -or
        (Get-SolverReviewElement $Window 'solver-review-mesh-basis').Current.Name -cne '현재 입력 기준 · 실행 전 추정' -or
        (Get-SolverReviewElement $Window 'solver-review-mesh-resource-2-1').Current.Name -cne '현재 입력 기준 · 실행 전 추정')
    {
        throw '실행 상한과 추정 근거를 확인할 수 없습니다.'
    }
}

<#
.SYNOPSIS
    @brief 준비나 해석을 요청하지 않고 입력 보고서와 메시·자원 사이를 왕복한다.
.PARAMETER Window
    @param Window 본창과 분리 메모 검수에 사용한 본창.
.PARAMETER Folder
    @param Folder 정상 입력 검사가 가능한 저장 조건을 가진 독립 프로젝트 사본.
#>
function Test-SolverReview($Window, [string] $Folder)
{
    $state = Join-Path $Folder 'state.json'
    $before = (Get-FileHash -LiteralPath $state).Hash
    Invoke-Button (Get-SolverReviewElement $Window 'show-solver-review')
    Assert-SolverReviewPage $Window 'solver-review-input-tab' '해석 실행 전 검토'
    $handle = [intptr] $Window.Current.NativeWindowHandle
    if (![TraceWaveSolverReviewProbe]::SetWindowPos($handle, 0, 0, 0, 1440, 1440, 22))
    {
        throw '실행 전 검토 창의 크기를 변경할 수 없습니다.'
    }
    Wait-ForUi {
        $size = $Window.Current.BoundingRectangle
        $size.Width -eq 1440 -and $size.Height -eq 1440
    } '실행 전 검토 창 1440 × 1440' | Out-Null
    Send-SolverReviewKey $Window 9
    Assert-SolverReviewFocus $Window 'solver-input-check'
    Send-SolverReviewKey $Window 13
    Get-SolverReviewElement $Window 'solver-input-ready' | Out-Null
    foreach ($id in @('solver-input-conditions', 'solver-input-ports', 'solver-input-report', 'solver-input-material-detail'))
    {
        Send-SolverReviewKey $Window 9
        Assert-SolverReviewFocus $Window $id
    }

    $pattern = [System.Windows.Automation.SelectionItemPattern]::Pattern
    $mesh = (Get-SolverReviewElement $Window 'solver-review-mesh-tab').GetCurrentPattern($pattern)
    if ($mesh.Current.IsSelected)
    {
        throw '선택 요청 전에 메시 탭이 이미 열려 있습니다.'
    }
    $mesh.Select()
    Assert-SolverReviewPage $Window 'solver-review-mesh-tab' '메시와 자원'
    Assert-MeshProperties $Window
    $resources = 'solver-review-mesh-resources-focus'
    foreach ($id in @('solver-input-check', 'solver-input-conditions', 'solver-review-mesh-plot-focus', $resources,
        'solver-review-mesh-detail', 'solver-input-study', 'solver-input-study-progress'))
    {
        Send-SolverReviewKey $Window 9
        Assert-SolverReviewFocus $Window $id
    }

    (Get-SolverReviewElement $Window $resources).SetFocus()
    Assert-SolverReviewFocus $Window $resources
    (Get-SolverReviewElement $Window 'solver-review-input-tab').SetFocus()
    Assert-SolverReviewFocus $Window 'solver-review-input-tab'
    if ((Get-SolverReviewElement $Window 'solver-review-input-tab').GetCurrentPattern($pattern).Current.IsSelected)
    {
        throw '초점 이동만으로 입력 탭이 활성화됐습니다.'
    }
    Send-SolverReviewKey $Window 13
    Assert-SolverReviewPage $Window 'solver-review-input-tab' '해석 실행 전 검토'
    Get-SolverReviewElement $Window 'solver-input-ready' | Out-Null
    if ((Get-FileHash -LiteralPath $state).Hash -cne $before)
    {
        throw '실행 전 검토에서 프로젝트 상태가 바뀌었습니다.'
    }
    Write-Output '실행 전 입력과 메시·자원의 접근성 선택, 자원 값 대조, 키보드 초점과 상태 파일 보존 통과'
}
