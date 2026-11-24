# Cherry Git shell integration for PowerShell (dot-sourced after the user's
# profile). Wraps the prompt function to report the prompt cycle with
# OSC 133 marks: D;<code> the previous command finished, A prompt starts,
# B typed input starts. PowerShell gives no hook before a command runs, so
# there is no C mark.
if ($null -eq $Global:__CherryGitLoaded) {
    $Global:__CherryGitLoaded = $true
    $Global:__CherryGitPrompt = $function:prompt
    $Global:__CherryGitHistoryId = -1

    function Global:prompt {
        $succeeded = $?
        $nativeCode = $global:LASTEXITCODE
        $escape = [char]27
        $bell = [char]7
        $marks = ''
        $last = Get-History -Count 1
        if ($null -ne $last -and $last.Id -ne $Global:__CherryGitHistoryId) {
            $Global:__CherryGitHistoryId = $last.Id
            $code = 0
            if (-not $succeeded) {
                $code = 1
                if ($nativeCode -is [int] -and $nativeCode -ne 0) { $code = $nativeCode }
            }
            $marks += "$escape]133;D;$code$bell"
        }
        $text = & $Global:__CherryGitPrompt
        $global:LASTEXITCODE = $nativeCode
        return "$marks$escape]133;A$bell$text$escape]133;B$bell"
    }
}
