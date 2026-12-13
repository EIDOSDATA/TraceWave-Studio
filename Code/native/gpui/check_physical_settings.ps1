<#
.SYNOPSIS
    @brief check_windows_uia.ps1의 실행 창에서 물리 설정 메뉴와 미적용 입력을 확인한다.
#>

function Get-PhysicalElement($Window, [string] $Identifier)
{
    $condition = [System.Windows.Automation.PropertyCondition]::new($element::AutomationIdProperty, $Identifier)
    Wait-ForUi { $Window.FindFirst($search::Descendants, $condition) } $Identifier
}

<#
.SYNOPSIS
    @brief 저장 개정을 건드리지 않고 도형 편집 화면에서 설정 다섯 개를 순환한다.
.PARAMETER Window
    @param Window 이번 시험 프로세스의 본창.
.PARAMETER Folder
    @param Folder 기존 설치 시나리오가 있는 별도 시험 프로젝트.
#>
function Test-PhysicalSettings($Window, [string] $Folder)
{
    $state = Join-Path $Folder 'state.json'
    $before = (Get-FileHash -LiteralPath $state).Hash
    Invoke-Button (Get-PhysicalElement $Window 'open-stack-editor')
    Get-PhysicalElement $Window 'stack-editor' | Out-Null
    foreach ($page in @('surface', 'scenario', 'installation', 'part', 'stack'))
    {
        Invoke-Button (Get-PhysicalElement $Window "physical-$page")
        Get-PhysicalElement $Window "$page-editor" | Out-Null
        $current = Get-PhysicalElement $Window "physical-$page"
        if (!$current.Current.Name.EndsWith('현재 화면'))
        {
            throw "현재 물리 설정의 접근성 이름이 다릅니다. $page"
        }
    }
    $nominal = Get-PhysicalElement $Window 'stack-nominal'
    $draft = if ((Read-Value $nominal) -ceq '1.25') { '1.5' } else { '1.25' }
    Set-Value $nominal $draft
    Invoke-Button (Get-PhysicalElement $Window 'physical-surface')
    Get-PhysicalElement $Window 'stack-error' | Out-Null
    if ((Read-Value (Get-PhysicalElement $Window 'stack-nominal')) -cne $draft)
    {
        throw '화면을 전환할 때 미적용 명목 두께가 바뀌었습니다.'
    }
    Invoke-Button (Get-PhysicalElement $Window 'stack-close')
    Invoke-Button (Get-PhysicalElement $Window 'stack-discard')
    Get-PhysicalElement $Window 'open-stack-editor' | Out-Null
    if ((Get-FileHash -LiteralPath $state).Hash -cne $before)
    {
        throw '물리 설정을 검토한 뒤 상태 파일이 바뀌었습니다.'
    }
    Write-Output '물리 설정 다섯 화면 전환, 미적용 입력 보호와 상태 파일 해시 대조 통과'
}
