# Terra Launcher: spouštění enginu a aktualizace z GitHubu.
# Spouští se přes "Terra Launcher.bat" v kořeni projektu.

$ErrorActionPreference = 'Stop'
$Owner  = 'eda9777cz-gif'
$Repo   = 'terra'
$Branch = 'main'

$Root        = Split-Path -Parent $PSScriptRoot          # kořen projektu (Cargo.toml)
$VersionFile = Join-Path $Root '.terra-version'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()

function Get-LocalVersion {
    if (Test-Path $VersionFile) { return (Get-Content $VersionFile -Raw).Trim() }
    return ''
}

function Get-RemoteCommit {
    $url = "https://api.github.com/repos/$Owner/$Repo/commits/$Branch"
    $r = Invoke-RestMethod -Uri $url -Headers @{ 'User-Agent' = 'TerraLauncher' } -TimeoutSec 15
    return [pscustomobject]@{
        Sha     = $r.sha
        Message = ($r.commit.message -split "`n")[0]
        Date    = ([datetime]$r.commit.committer.date).ToLocalTime().ToString('d.M.yyyy HH:mm')
    }
}

function Test-Cargo {
    return [bool](Get-Command cargo -ErrorAction SilentlyContinue)
}

# ---------------------------------------------------------------- okno
$form = New-Object System.Windows.Forms.Form
$form.Text = 'Terra Launcher'
$form.Size = New-Object System.Drawing.Size(560, 420)
$form.StartPosition = 'CenterScreen'
$form.FormBorderStyle = 'FixedDialog'
$form.MaximizeBox = $false
$form.BackColor = [System.Drawing.Color]::FromArgb(24, 28, 34)
$form.ForeColor = [System.Drawing.Color]::White
$form.Font = New-Object System.Drawing.Font('Segoe UI', 10)

$title = New-Object System.Windows.Forms.Label
$title.Text = 'TERRA'
$title.Font = New-Object System.Drawing.Font('Segoe UI', 26, [System.Drawing.FontStyle]::Bold)
$title.Location = New-Object System.Drawing.Point(24, 14)
$title.AutoSize = $true
$form.Controls.Add($title)

$subtitle = New-Object System.Windows.Forms.Label
$subtitle.Text = 'fotorealistický simulátor světa'
$subtitle.ForeColor = [System.Drawing.Color]::FromArgb(150, 170, 190)
$subtitle.Location = New-Object System.Drawing.Point(28, 64)
$subtitle.AutoSize = $true
$form.Controls.Add($subtitle)

$info = New-Object System.Windows.Forms.Label
$info.Location = New-Object System.Drawing.Point(28, 100)
$info.Size = New-Object System.Drawing.Size(500, 60)
$form.Controls.Add($info)

function New-Button($text, $x, $y, $w) {
    $b = New-Object System.Windows.Forms.Button
    $b.Text = $text
    $b.Location = New-Object System.Drawing.Point($x, $y)
    $b.Size = New-Object System.Drawing.Size($w, 44)
    $b.FlatStyle = 'Flat'
    $b.FlatAppearance.BorderColor = [System.Drawing.Color]::FromArgb(70, 90, 110)
    $b.BackColor = [System.Drawing.Color]::FromArgb(38, 46, 56)
    $form.Controls.Add($b)
    return $b
}

$btnPlay   = New-Button 'Spustit' 28 168 160
$btnPlay.BackColor = [System.Drawing.Color]::FromArgb(30, 110, 200)
$btnPlay.Font = New-Object System.Drawing.Font('Segoe UI', 11, [System.Drawing.FontStyle]::Bold)
$btnUpdate = New-Button 'Aktualizovat' 198 168 160
$btnFolder = New-Button 'Otevřít složku' 368 168 160

$log = New-Object System.Windows.Forms.TextBox
$log.Multiline = $true
$log.ReadOnly = $true
$log.ScrollBars = 'Vertical'
$log.Location = New-Object System.Drawing.Point(28, 226)
$log.Size = New-Object System.Drawing.Size(500, 140)
$log.BackColor = [System.Drawing.Color]::FromArgb(16, 19, 23)
$log.ForeColor = [System.Drawing.Color]::FromArgb(180, 200, 210)
$log.Font = New-Object System.Drawing.Font('Consolas', 9)
$form.Controls.Add($log)

function Write-Log($msg) {
    $log.AppendText(("[{0}] {1}`r`n" -f (Get-Date -Format 'HH:mm:ss'), $msg))
    [System.Windows.Forms.Application]::DoEvents()
}

function Update-Info {
    $local = Get-LocalVersion
    $localTxt = if ($local) { $local.Substring(0, [Math]::Min(7, $local.Length)) } else { 'neznámá' }
    try {
        $remote = Get-RemoteCommit
        $state = if ($local -eq $remote.Sha) { 'máš nejnovější verzi' } else { 'je k dispozici aktualizace' }
        $info.Text = "Nainstalovaná verze: $localTxt`nNa GitHubu: $($remote.Sha.Substring(0,7)) ($($remote.Date)) - $($remote.Message)`n$state"
        $btnUpdate.Enabled = $true
    } catch {
        $info.Text = "Nainstalovaná verze: $localTxt`nGitHub není dostupný (repozitář $Owner/$Repo neexistuje, je soukromý, nebo jsi offline)."
    }
    if (-not (Test-Cargo)) {
        Write-Log 'Rust (cargo) není nainstalovaný. Nainstaluj ho z https://rustup.rs a launcher spusť znovu.'
    }
}

# ---------------------------------------------------------------- akce
$btnPlay.Add_Click({
    if (-not (Test-Cargo)) {
        Write-Log 'Chybí Rust. Otevírám https://rustup.rs ...'
        Start-Process 'https://rustup.rs'
        return
    }
    Write-Log 'Spouštím engine (první build trvá několik minut, průběh je v konzoli)...'
    $cmd = "cd /d `"$Root`" && cargo run --release || pause"
    Start-Process -FilePath 'cmd.exe' -ArgumentList '/c', $cmd -WorkingDirectory $Root
})

$btnUpdate.Add_Click({
    $btnUpdate.Enabled = $false
    $btnPlay.Enabled = $false
    try {
        $remote = Get-RemoteCommit
        if ((Get-LocalVersion) -eq $remote.Sha) {
            Write-Log 'Už máš nejnovější verzi.'
            return
        }
        $tmp = Join-Path $env:TEMP ("terra-update-" + [guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $tmp | Out-Null
        $zip = Join-Path $tmp 'terra.zip'
        Write-Log "Stahuji $($remote.Sha.Substring(0,7)): $($remote.Message)"
        Invoke-WebRequest -Uri "https://github.com/$Owner/$Repo/archive/$($remote.Sha).zip" -OutFile $zip -UseBasicParsing -Headers @{ 'User-Agent' = 'TerraLauncher' }
        Write-Log 'Rozbaluji...'
        Expand-Archive -Path $zip -DestinationPath $tmp -Force
        $src = Get-ChildItem -Path $tmp -Directory | Select-Object -First 1
        # přepíše soubory projektu; složka target (build cache) a lokální nastavení zůstanou
        Write-Log 'Kopíruji nové soubory (build cache se zachová)...'
        Get-ChildItem -Path $src.FullName -Force | ForEach-Object {
            Copy-Item -Path $_.FullName -Destination $Root -Recurse -Force
        }
        Set-Content -Path $VersionFile -Value $remote.Sha -NoNewline
        Remove-Item -Path $tmp -Recurse -Force -ErrorAction SilentlyContinue
        Write-Log 'Hotovo. Při dalším spuštění se engine přeloží v nové verzi.'
    } catch {
        Write-Log ("Aktualizace selhala: " + $_.Exception.Message)
    } finally {
        $btnUpdate.Enabled = $true
        $btnPlay.Enabled = $true
        Update-Info
    }
})

$btnFolder.Add_Click({ Start-Process explorer.exe $Root })

$form.Add_Shown({
    Write-Log "Projekt: $Root"
    Update-Info
})
[void]$form.ShowDialog()
