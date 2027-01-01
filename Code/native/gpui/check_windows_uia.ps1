<#
.SYNOPSIS
    @brief Windows GPUI 본창과 분리 창의 UI Automation 계약을 확인한다.
.PARAMETER Executable
    @param Executable 빌드한 tracewave-studio-preview.exe 경로.
.PARAMETER ProjectPath
    @param ProjectPath 선택적으로 표시할 독립 Rust 시험 프로젝트 경로.
.PARAMETER KoreanKeyboard
    @param KoreanKeyboard 한국어 Microsoft IME가 선택된 세션에서 합성 키를 전송한다.
.PARAMETER Hanja
    @param Hanja 두벌식 검사에 한자 키와 첫 후보 선택을 추가한다. 물리 키와 후보 위치는 별도 실기다.
.PARAMETER PhysicalSettings
    @param PhysicalSettings 설치 시나리오가 있는 독립 사본에서 물리 설정 이동과 입력 보호를 확인한다.
.PARAMETER SolverReview
    @param SolverReview 정상 해석 입력이 있는 독립 사본에서 실행 전 검토의 접근성 선택과 초점 이동을 확인한다.
.PARAMETER SolverTargetId
    @param SolverTargetId 첫 저장 조건에서 채택할 수 있는 목표의 ID로 이름 보호와 취소를 확인한다.
.PARAMETER SolverResultId
    @param SolverResultId 첫 저장 조건에서 재사용할 수 있는 과거 결과의 ID로 이름 보호와 취소를 확인한다.
.PARAMETER GridStudy
    @param GridStudy 연구를 시작할 수 있는 저장 조건에서 수준 오류, 초안 보존과 탭 복귀를 검사한다.
#>
param(
    [Parameter(Mandatory)]
    [string] $Executable,
    [string] $ProjectPath,
    [switch] $KoreanKeyboard,
    [switch] $PhysicalSettings,
    [switch] $SolverReview,
    [Guid] $SolverTargetId = [Guid]::Empty,
    [Guid] $SolverResultId = [Guid]::Empty,
    [switch] $GridStudy,
    [switch] $Hanja
)

$ErrorActionPreference = 'Stop'
if ($Hanja)
{
    $KoreanKeyboard = $true
}
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$search = [System.Windows.Automation.TreeScope]
$element = [System.Windows.Automation.AutomationElement]
$patterns = [System.Windows.Automation.ControlType]

function Wait-ForUi($Probe, [string] $Description)
{
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do
    {
        try
        {
            $result = & $Probe
            if ($result)
            {
                return $result
            }
        }
        catch [System.Windows.Automation.ElementNotAvailableException]
        {
            # @brief 창 전환 중 폐기된 UIA 요소는 새 트리에서 다시 찾는다.
        }
        Start-Sleep -Milliseconds 100
    } while ($timer.Elapsed.TotalSeconds -lt 8)
    throw "$Description 확인 시간 초과"
}

function Get-Window([string] $Title, [int] $ProcessId)
{
    $titleCondition = [System.Windows.Automation.PropertyCondition]::new($element::NameProperty, $Title)
    $pidCondition = [System.Windows.Automation.PropertyCondition]::new($element::ProcessIdProperty, $ProcessId)
    $condition = [System.Windows.Automation.AndCondition]::new($pidCondition, $titleCondition)
    $element::RootElement.FindFirst($search::Children, $condition)
}

# @brief 창 제목이 먼저 노출될 수 있어 메모 입력이 나타날 때까지 같은 프로세스의 창을 다시 찾는다.
function Wait-ForStudioWindow([string] $Title, [int] $ProcessId, [string] $InputId)
{
    $condition = [System.Windows.Automation.PropertyCondition]::new($element::AutomationIdProperty, $InputId)
    Wait-ForUi {
        $candidate = Get-Window $Title $ProcessId
        if ($candidate -and $candidate.FindFirst($search::Descendants, $condition))
        {
            return $candidate
        }
    } "$Title · $InputId"
}

function Get-Control($Window, [string] $Id, [string] $Name, $Role)
{
    $condition = [System.Windows.Automation.PropertyCondition]::new($element::AutomationIdProperty, $Id)
    $control = Wait-ForUi { $Window.FindFirst($search::Descendants, $condition) } $Id
    if ($control.Current.Name -ne $Name -or $control.Current.ControlType -ne $Role)
    {
        throw "$Id 이름 또는 역할 불일치"
    }
    $control
}

function Read-Value($Control)
{
    $pattern = [System.Windows.Automation.ValuePattern]::Pattern
    $Control.GetCurrentPattern($pattern).Current.Value
}

function Set-Value($Control, [string] $Value)
{
    $pattern = [System.Windows.Automation.ValuePattern]::Pattern
    $Control.GetCurrentPattern($pattern).SetValue($Value)
    Wait-ForUi { (Read-Value $Control) -ceq $Value } 'UIA 값 변경' | Out-Null
}

function Invoke-Button($Control)
{
    $pattern = [System.Windows.Automation.InvokePattern]::Pattern
    $Control.GetCurrentPattern($pattern).Invoke()
}

function Send-Keys([string] $Keys)
{
    Assert-Foreground
    [System.Windows.Forms.SendKeys]::SendWait($Keys)
    Start-Sleep -Milliseconds 200
}

function Assert-Foreground
{
    [uint32] $windowProcess = 0
    $handle = [TraceWaveKeyboardProbe]::GetForegroundWindow()
    $thread = [TraceWaveKeyboardProbe]::GetWindowThreadProcessId($handle, [ref]$windowProcess)
    if ($windowProcess -ne $process.Id)
    {
        throw '시험 앱을 활성화해야 합니다.'
    }
    if (([TraceWaveKeyboardProbe]::GetKeyboardLayout($thread).ToInt64() -band 0xffff) -ne 0x0412)
    {
        throw '시험 앱에서 한국어 Microsoft IME를 선택해야 합니다.'
    }
}

# @brief 같은 프로세스의 본창 메모가 전역 초점과 앱 내부 초점을 모두 되찾았는지 확인한다.
function Wait-MainNoteFocus($Control)
{
    Wait-ForUi {
        $focused = $element::FocusedElement.Current
        $focused.ProcessId -eq $process.Id -and $focused.AutomationId -ceq 'main-note' -and
            $Control.Current.HasKeyboardFocus
    } '검수 본창 메모의 전역 초점 복귀' | Out-Null
}

# @brief 후보를 기다리는 동안 검수 창이나 입력 대상이 바뀌면 전송하지 않는다.
function Assert-NoteFocus($Control, $Window)
{
    Assert-Foreground
    if (!$Control.Current.HasKeyboardFocus -or $Control.Current.ProcessId -ne $process.Id -or
        [IntPtr] $Window.Current.NativeWindowHandle -ne [TraceWaveKeyboardProbe]::GetForegroundWindow())
    {
        throw '검수 메모 또는 전경 창이 변경됐습니다.'
    }
}

# @brief 🙂와 나를 뒤에서 앞으로 선택한다. 선택 범위는 UTF-16 기준 1부터 4까지다.
function Select-ReverseNoteRange($Control)
{
    Set-Value $Control '앞🙂나뒤'
    Send-Keys '{END}{LEFT}+{LEFT 2}'
}

# @brief 첫 빈 알림과 Backspace 취소 뒤의 빈 알림을 시험 창에만 따로 보낸다.
function Test-EmptyComposition($Control, $Window, [switch] $AfterCancel)
{
    Select-ReverseNoteRange $Control
    if ($AfterCancel)
    {
        Send-Keys 'g'
        Wait-ForUi { (Read-Value $Control) -ceq '앞ㅎ뒤' } '역방향 선택에서 조합 시작' | Out-Null
        Send-Keys '{BACKSPACE}'
        Wait-ForUi { (Read-Value $Control) -ceq '앞🙂나뒤' } '조합 전 원문 복원' | Out-Null
    }
    Assert-NoteFocus $Control $Window
    $handle = [IntPtr] $Window.Current.NativeWindowHandle
    if (![TraceWaveKeyboardProbe]::NotifyEmptyComposition($handle))
    {
        throw '검수 메모에 빈 조합 알림을 전달하지 못했습니다.'
    }
    Send-Keys '+{RIGHT}'
    Send-Keys '1'
    Wait-ForUi { (Read-Value $Control) -ceq '앞🙂1뒤' } '빈 조합 이후 원문과 선택 방향' | Out-Null
}

# @brief 첫 후보는 사전과 사용 이력에 따라 달라질 수 있어 변환된 한 글자와 삽입 위치를 확인한다.
function Test-HanjaCandidate($Control, $Window)
{
    Set-Value $Control ''
    Send-Keys 'gks'
    Wait-ForUi { (Read-Value $Control) -ceq '한' } '변환할 음절' | Out-Null
    Assert-NoteFocus $Control $Window
    [TraceWaveKeyboardProbe]::RequestHanja()
    Start-Sleep -Milliseconds 850
    Assert-NoteFocus $Control $Window
    Send-Keys '1'
    $converted = Wait-ForUi {
        $value = Read-Value $Control
        if ($value -cmatch '^[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]$')
        {
            return $value
        }
    } '첫 한자 후보 한 글자'
    Assert-NoteFocus $Control $Window
    Send-Keys '2'
    Wait-ForUi { (Read-Value $Control) -ceq ($converted + '2') } '한자 확정 뒤 삽입 위치' | Out-Null
    Write-Host "$($Control.Current.AutomationId) · 합성 한자 키 · 한 → $converted"
}

function Test-KoreanInput($Control, $Window, [string] $Keys, [string] $Word)
{
    Set-Value $Control ''
    Send-Keys $Keys
    if ((Read-Value $Control) -ceq $Keys)
    {
        Set-Value $Control ''
        Assert-Foreground
        [TraceWaveKeyboardProbe]::ToggleHangul()
        Start-Sleep -Milliseconds 200
        Send-Keys $Keys
    }
    Wait-ForUi { (Read-Value $Control) -ceq $Word } '두벌식 조합' | Out-Null
    Send-Keys '{ENTER}'
    Send-Keys 'r'
    Wait-ForUi { (Read-Value $Control) -ceq ($Word + 'ㄱ') } '조합 확정 후 다음 낱자 입력' | Out-Null
    Send-Keys '{BACKSPACE}'
    Wait-ForUi { (Read-Value $Control) -ceq $Word } 'Backspace 조합 취소' | Out-Null
    Test-EmptyComposition $Control $Window
    Test-EmptyComposition $Control $Window -AfterCancel
    Select-ReverseNoteRange $Control
    Send-Keys '{DELETE}'
    Wait-ForUi { (Read-Value $Control) -ceq '앞뒤' } '선택 구간 삭제' | Out-Null
    Select-ReverseNoteRange $Control
    Send-Keys 'gks'
    Send-Keys '{ENTER}'
    Send-Keys '1'
    Wait-ForUi { (Read-Value $Control) -ceq '앞한1뒤' } '선택 대체 후 삽입 위치' | Out-Null
    if ($Hanja)
    {
        Test-HanjaCandidate $Control $Window
    }
    Set-Value $Control ''
    Send-Keys $Keys
    Send-Keys '{ENTER}'
    Wait-ForUi { (Read-Value $Control) -ceq $Word } '창별 확정 메모' | Out-Null
}

function Test-KoreanKeyboard($MainNote, [string] $NoteTitle)
{
    Add-Type -AssemblyName System.Windows.Forms
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class TraceWaveKeyboardProbe
{
    [DllImport("user32.dll")]
    public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")]
    public static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint processId);
    [DllImport("user32.dll")]
    public static extern IntPtr GetKeyboardLayout(uint threadId);
    [StructLayout(LayoutKind.Sequential)]
    private struct GuiThreadInfo
    {
        public uint Size;
        public uint Flags;
        public IntPtr Active, Focus, Capture, MenuOwner, MoveSize, Caret;
        public int Left, Top, Right, Bottom;
    }
    [DllImport("user32.dll", EntryPoint = "GetGUIThreadInfo")]
    private static extern bool GetGuiThreadInfo(uint threadId, ref GuiThreadInfo info);

    /// <summary>@brief 시험 본창의 소유 스레드만 확인하고 외부 창의 정보는 반환하지 않는다.</summary>
    public static string MainFocusState(IntPtr main, uint processId)
    {
        uint owner;
        uint threadId = GetWindowThreadProcessId(main, out owner);
        if (threadId == 0 || owner != processId)
        {
            return "본창 소유자 확인 불가";
        }
        var info = new GuiThreadInfo();
        info.Size = (uint)Marshal.SizeOf(typeof(GuiThreadInfo));
        if (!GetGuiThreadInfo(threadId, ref info))
        {
            return "본창 스레드 확인 불가";
        }
        return "본창 전경 " + (GetForegroundWindow() == main) +
            " · 본창 입력 " + (info.Focus == main) + " · 메뉴 활성 " + ((info.Flags & 0x1c) != 0);
    }

    [DllImport("user32.dll")]
    private static extern void keybd_event(byte key, byte scan, uint flags, UIntPtr extra);

    [DllImport("user32.dll", EntryPoint = "PostMessageW")]
    private static extern bool PostMessage(IntPtr hwnd, uint message, IntPtr wParam, IntPtr lParam);

    /// <summary>@brief 조합 문자열이 없는 WM_IME_COMPOSITION을 재현한다.</summary>
    public static bool NotifyEmptyComposition(IntPtr hwnd)
    {
        return PostMessage(hwnd, 0x010f, IntPtr.Zero, IntPtr.Zero);
    }

    /// <summary>@brief 선택된 Microsoft IME에 한자 키 누름과 해제를 보낸다.</summary>
    public static void RequestHanja()
    {
        const byte hanja = 0x19;
        const byte keyUp = 2;
        keybd_event(hanja, 0x71, 0, UIntPtr.Zero);
        keybd_event(hanja, 0x71, keyUp, UIntPtr.Zero);
    }

    /// <summary>@brief 활성 시험 창에 한글/영문 전환 키를 보낸다.</summary>
    public static void ToggleHangul()
    {
        const byte hangul = 0x15;
        const uint keyUp = 2;
        keybd_event(hangul, 0, 0, UIntPtr.Zero);
        keybd_event(hangul, 0, keyUp, UIntPtr.Zero);
    }
}
'@
    $shell = New-Object -ComObject WScript.Shell
    $null = $shell.AppActivate($process.Id)
    Wait-ForUi { $element::FocusedElement.Current.AutomationId -eq 'main-note' } '본창 메모 초점' | Out-Null
    Send-Keys '{TAB}'
    Wait-ForUi { $element::FocusedElement.Current.AutomationId -eq 'open-note' } 'Tab' | Out-Null
    Send-Keys '+{TAB}'
    Wait-ForUi { $element::FocusedElement.Current.AutomationId -eq 'main-note' } 'Shift+Tab' | Out-Null

    Test-KoreanInput $MainNote $main 'gksrmf' '한글'
    Send-Keys '{TAB}{ENTER}'
    Wait-ForUi { $element::FocusedElement.Current.AutomationId -eq 'detached-note' } 'Enter로 분리 창 열기' | Out-Null
    $window = Wait-ForStudioWindow $NoteTitle $process.Id 'detached-note'
    $control = Get-Control $window 'detached-note' '분리 창 메모' $patterns::Edit
    Test-KoreanInput $control $window 'dlqfur' '입력'
    if ((Read-Value $MainNote) -cne '한글')
    {
        throw '분리 창 편집 중 본창 메모가 바뀌었습니다.'
    }
    Send-Keys '%{F4}'
    Wait-ForUi { -not (Get-Window $NoteTitle $process.Id) } 'Alt+F4 분리 창 닫기' | Out-Null
    try
    {
        Wait-MainNoteFocus $MainNote
    }
    catch
    {
        # @brief 다른 앱의 입력 정보는 수집하지 않고 활성 창과 앱 내부 초점을 구분한다.
        [uint32] $owner = 0
        $handle = [TraceWaveKeyboardProbe]::GetForegroundWindow()
        $null = [TraceWaveKeyboardProbe]::GetWindowThreadProcessId($handle, [ref]$owner)
        $active = $owner -eq $process.Id
        $native = [TraceWaveKeyboardProbe]::MainFocusState([intptr] $main.Current.NativeWindowHandle, $process.Id)
        $local = $MainNote.Current.HasKeyboardFocus
        throw "$($_.Exception.Message) · 시험 앱 활성 $active · 본창 메모 초점 $local · $native"
    }
}

$exe = (Resolve-Path -LiteralPath $Executable).Path
if ($PhysicalSettings)
{
    if (!$ProjectPath)
    {
        throw '물리 설정 검사는 설치 시나리오가 있는 독립 프로젝트 경로를 지정하십시오.'
    }
    . (Join-Path $PSScriptRoot 'check_physical_settings.ps1')
}
$bandCheck = $SolverTargetId -ne [Guid]::Empty -or $SolverResultId -ne [Guid]::Empty
if ($SolverReview -or $bandCheck -or $GridStudy)
{
    if (!$ProjectPath)
    {
        throw '해석 화면 검수에는 해석 조건을 저장한 독립 프로젝트 경로가 필요합니다.'
    }
    . (Join-Path $PSScriptRoot 'check_solver_review.ps1')
}
if ($bandCheck)
{
    . (Join-Path $PSScriptRoot 'check_solver_band.ps1')
}
if ($GridStudy)
{
    . (Join-Path $PSScriptRoot 'check_grid_study.ps1')
}
$arguments = @{}
if ($ProjectPath)
{
    $arguments.ArgumentList = ('"' + (Resolve-Path -LiteralPath $ProjectPath).Path + '"')
}
$process = Start-Process -FilePath $exe -PassThru -WindowStyle Normal @arguments
try
{
    $mainTitle = 'TraceWave Studio'
    $noteTitle = 'TraceWave Studio · 분리 메모'
    $main = Wait-ForStudioWindow $mainTitle $process.Id 'main-note'
    $mainNote = Get-Control $main 'main-note' '작업 메모' $patterns::Edit
    $open = Get-Control $main 'open-note' '분리 메모 열기' $patterns::Button
    Set-Value $mainNote '본창 한글🙂'
    Invoke-Button $open
    $detached = Wait-ForStudioWindow $noteTitle $process.Id 'detached-note'
    $note = Get-Control $detached 'detached-note' '분리 창 메모' $patterns::Edit
    $close = Get-Control $detached 'close-note' '분리 메모 닫기' $patterns::Button
    Set-Value $note '분리 한자 韓'
    Invoke-Button $close
    Wait-ForUi { -not (Get-Window $noteTitle $process.Id) } '분리 창 닫기' | Out-Null
    Wait-MainNoteFocus $mainNote
    if ((Read-Value $mainNote) -cne '본창 한글🙂')
    {
        throw '분리 창을 연 뒤 본창 값이 변경됐습니다.'
    }
    Invoke-Button $open
    $detached = Wait-ForStudioWindow $noteTitle $process.Id 'detached-note'
    $note = Get-Control $detached 'detached-note' '분리 창 메모' $patterns::Edit
    if ((Read-Value $note) -cne '분리 한자 韓')
    {
        throw '분리 창을 다시 연 뒤 메모 값이 변경됐습니다.'
    }
    $keyboard = '미실행'
    if ($KoreanKeyboard -or $PhysicalSettings -or $SolverReview -or $bandCheck -or $GridStudy)
    {
        $close = Get-Control $detached 'close-note' '분리 메모 닫기' $patterns::Button
        Invoke-Button $close
        Wait-ForUi { -not (Get-Window $noteTitle $process.Id) } '분리 창 닫기' | Out-Null
    }
    if ($KoreanKeyboard)
    {
        Test-KoreanKeyboard $mainNote $noteTitle
        Invoke-Button $open
        $again = Wait-ForStudioWindow $noteTitle $process.Id 'detached-note'
        $saved = Get-Control $again 'detached-note' '분리 창 메모' $patterns::Edit
        if ((Read-Value $saved) -cne '입력' -or (Read-Value $mainNote) -cne '한글')
        {
            throw '분리 메모 재열기 후 창별 확정값이 다릅니다.'
        }
        Invoke-Button (Get-Control $again 'close-note' '분리 메모 닫기' $patterns::Button)
        Wait-ForUi { -not (Get-Window $noteTitle $process.Id) } '분리 메모 재종료' | Out-Null
        Wait-MainNoteFocus $mainNote
        $keyboard = '합성 키 및 Microsoft 두벌식 조합·확정·취소 통과'
    }
    if ($PhysicalSettings)
    {
        Test-PhysicalSettings $main $ProjectPath
    }
    if ($SolverReview)
    {
        Test-SolverReview $main $ProjectPath
    }
    if ($SolverTargetId -ne [Guid]::Empty)
    {
        Test-SolverBand $main $ProjectPath $SolverTargetId
    }
    if ($SolverResultId -ne [Guid]::Empty)
    {
        Test-SolverBand $main $ProjectPath $SolverResultId -Historical
    }
    if ($GridStudy)
    {
        Test-GridStudyDraft $main $ProjectPath
    }
    [pscustomobject]@{
        '본창과 분리 창' = '통과'
        'UIA 이름과 역할' = '통과'
        'UIA 값과 동작' = '통과'
        '본창 초점과 메모 값' = '통과'
        '키보드' = $keyboard
    }
}
finally
{
    if (!$process.HasExited)
    {
        Stop-Process -Id $process.Id
        $process.WaitForExit()
    }
}
