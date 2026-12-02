# The openOMSI dedicated server, asked for what it needs (start.cmd starts this with a
# double click): the first time the OMSI 2 folder and the main settings of server.cfg, every
# time the map (a numbered list of the maps installed); and, if wanted, a start-<map>.cmd
# beside it that starts that map again without a question. The server's output goes to this
# window (the native server keeps its own logging).
#
#   start.cmd "C:\\Games\\OMSI 2"  use this OMSI 2 folder, then choose a map
#   start.cmd              ask for the OMSI 2 folder and map
#   start.cmd -Setup       ask for the folder and the settings again
#   start.cmd -Map maps/Grundorf/global.cfg   no question: this map
#
# Windows PowerShell 5.1 and PowerShell 7 alike. (start.cmd stays as it was.)
param(
    [Parameter(Position = 0)]
    [string]$OmsiFolder = '',
    [switch]$Setup,
    [string]$Map = '',
    # (a start-<map>.cmd: the map saved under this name in start.conf)
    [string]$Preset = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2

$here = $PSScriptRoot
$exe = Join-Path $here 'omsi-server.exe'

$conf = Join-Path $here 'start.conf'
$cfg = Join-Path $here 'server.cfg'
$log = Join-Path $here 'server.log'
$utf8 = New-Object System.Text.UTF8Encoding $false
# (openomsi writes UTF-8: map folders with accents read right)
$oldOut = [Console]::OutputEncoding
[Console]::OutputEncoding = $utf8

$pt = (Get-UICulture).Name -like 'pt*' -or (Get-Culture).Name -like 'pt*'
function T([string]$en, [string]$ptText) { if ($pt) { $ptText } else { $en } }
function Say([string]$en, [string]$ptText) { Write-Host (T $en $ptText) }
function Quit([int]$code, [string]$en, [string]$ptText) {
    if ($en) { Write-Host (T $en $ptText) -ForegroundColor Yellow }
    [Console]::OutputEncoding = $oldOut
    exit $code
}

if (-not (Test-Path -LiteralPath $exe)) {
    Quit 1 "omsi-server.exe is not beside this script ($here)" "o omsi-server.exe não está ao lado deste script ($here)"
}

# start.conf: root=<OMSI 2 folder>, last=<last map>, preset.<name>=<map>
# (the lines one by one into the pipeline: wrap the call in @() for an array)
function Read-Lines([string]$path) {
    if (Test-Path -LiteralPath $path) { [IO.File]::ReadAllLines($path, $utf8) }
}
function Conf-Get([string]$key) {
    $v = ''
    foreach ($l in (Read-Lines $conf)) { if ($l.StartsWith("$key=")) { $v = $l.Substring($key.Length + 1) } }
    return $v
}
function Conf-Set([string]$key, [string]$value) {
    $lines = @(Read-Lines $conf | Where-Object { -not $_.StartsWith("$key=") })
    $lines += "$key=$value"
    [IO.File]::WriteAllLines($conf, [string[]]$lines, $utf8)
}

# server.cfg: the value of a key, and a key set (its line replaced, or added at the end)
function Cfg-Key([string]$line) {
    $t = $line.Trim()
    if ($t.StartsWith('#') -or $t.IndexOf('=') -lt 0) { return $null }
    return $t.Substring(0, $t.IndexOf('=')).Trim().ToLowerInvariant()
}
function Cfg-Get([string]$key) {
    $v = ''
    foreach ($l in (Read-Lines $cfg)) { if ((Cfg-Key $l) -eq $key) { $v = $l.Substring($l.IndexOf('=') + 1).Trim() } }
    return $v
}
function Cfg-Set([string]$key, [string]$value) {
    $out = New-Object System.Collections.Generic.List[string]
    $done = $false
    foreach ($l in (Read-Lines $cfg)) {
        if ((Cfg-Key $l) -eq $key) {
            if (-not $done) { $out.Add("$key = $value") }
            $done = $true
        } else { $out.Add($l) }
    }
    if (-not $done) { $out.Add("$key = $value") }
    [IO.File]::WriteAllLines($cfg, $out.ToArray(), $utf8)
}

# the installed maps of a folder (server.cfg written with its defaults when missing); $null
# with the reason shown when the folder is not a complete OMSI 2
function List-Maps([string]$root) {
    $dir = Join-Path $root 'Maps'
    if (-not (Test-Path -LiteralPath $dir -PathType Container) -or
        -not (Test-Path -LiteralPath (Join-Path $root 'Vehicles') -PathType Container)) { return $null }
    $found = @(Get-ChildItem -LiteralPath $dir -Directory | Sort-Object Name | Where-Object {
        Test-Path -LiteralPath (Join-Path $_.FullName 'global.cfg') -PathType Leaf
    } | ForEach-Object { 'Maps/' + $_.Name + '/global.cfg' })
    return ,[string[]]$found
}

function Ask([string]$en, [string]$ptText) { return Read-Host (T $en $ptText) }

# a folder as typed: no quotes, and no backslash at its end (passed on as "D:\Games\OMSI 2\",
# Windows PowerShell 5.1 hands the program a quote that swallows the next arguments) - a
# drive's own D:\ stays
function Clean-Folder([string]$a) {
    $a = $a.Trim().Trim('"').Trim("'").Trim()
    if ($a -match '^(.*[^:\\])\\+$') { $a = $Matches[1] }
    return $a
}

$hadCfg = Test-Path -LiteralPath $cfg
if (-not $hadCfg) {
    Copy-Item -LiteralPath (Join-Path $here 'server-simulation.cfg') -Destination $cfg
}
$providedRoot = -not [string]::IsNullOrWhiteSpace($OmsiFolder)
$root = if ($providedRoot) { Clean-Folder $OmsiFolder } else { Conf-Get 'root' }
if ($root) { $root = Clean-Folder $root }
$first = -not $hadCfg
$maps = $null
if ($providedRoot -and -not $Setup) {
    $maps = List-Maps $root
    if ($null -eq $maps) {
        Quit 1 "The supplied OMSI 2 folder is not complete: $root" "A pasta informada do OMSI 2 está incompleta: $root"
    }
    Conf-Set 'root' $root
} elseif (-not $root -or $Setup) {
    $first = $true
    while ($true) {
        $a = Ask 'Folder of the original OMSI 2 (the one with Omsi.exe, maps and Vehicles)' 'Pasta do OMSI 2 original (a que tem Omsi.exe, maps e Vehicles)'
        if ($null -eq $a) { Quit 1 '' '' }
        # (a path pasted from Explorer comes in quotes)
        $a = Clean-Folder $a
        if (-not $a) { continue }
        $maps = List-Maps $a
        if ($null -ne $maps) { $root = $a; Conf-Set 'root' $root; break }
        Say 'That folder is not a complete OMSI 2 (see above). Try again, or Ctrl+C.' 'Essa pasta não é um OMSI 2 completo (veja acima). Tente de novo, ou Ctrl+C.'
    }
} else {
    $maps = List-Maps $root
    if ($null -eq $maps) {
        Quit 1 'The OMSI 2 folder saved in start.conf no longer works: start.cmd -Setup' 'A pasta do OMSI 2 salva em start.conf não funciona mais: start.cmd -Setup'
    }
}

# the main settings, the first time (Enter keeps what server.cfg has)
function Number([string]$key, [string]$en, [string]$ptText, [int]$lo, [int]$hi) {
    while ($true) {
        $v = Ask "$en [$(Cfg-Get $key)]" "$ptText [$(Cfg-Get $key)]"
        if (-not $v) { return }
        $n = 0
        if ([int]::TryParse($v.Trim(), [ref]$n) -and $n -ge $lo -and $n -le $hi) { Cfg-Set $key "$n"; return }
        Say "A whole number from $lo to $hi." "Um número inteiro de $lo a $hi."
    }
}
if ($first) {
    Write-Host ''
    Say 'Server settings (Enter keeps the value in brackets; server.cfg has the others):' 'Configurações do servidor (Enter mantém o valor entre colchetes; o server.cfg tem as outras):'
    $v = Ask "Server name [$(Cfg-Get 'name')]" "Nome do servidor [$(Cfg-Get 'name')]"
    if ($v -and $v.Trim()) { Cfg-Set 'name' $v.Trim() }
    Number 'traffic' 'AI traffic (0-512)' 'Trafego AI (0-512)' 0 512
    Number 'ai_max_humans' 'Pedestrians (0-2000)' 'Pedestres (0-2000)' 0 2000
    Number 'ai_max_scheduled' 'Scheduled buses' 'Onibus de linha' 0 512
    Number 'max_players' 'Players at most (1-64)' 'Máximo de jogadores (1-64)' 1 64
    Number 'port' 'UDP port of the game' 'Porta UDP do jogo' 1 65535
    Number 'web_port' 'Web port (status page, players by WebSocket)' 'Porta web (página de status, jogadores por WebSocket)' 1 65535
    while ($true) {
        $v = Ask "Public address through a Cloudflare tunnel (no port forwarding needed)? [y/n, now $(Cfg-Get 'tunnel')]" "Endereço público por túnel da Cloudflare (sem abrir porta no roteador)? [s/n, agora $(Cfg-Get 'tunnel')]"
        if (-not $v) { break }
        if ($v -match '^[yYsS]') { Cfg-Set 'tunnel' '1'; break }
        if ($v -match '^[nN]') { Cfg-Set 'tunnel' '0'; break }
    }
    while ($true) {
        if (Cfg-Get 'admin_password') {
            $prompt = T 'Admin password (12+ characters; Enter keeps the one set; - for none)' 'Senha de admin (12+ caracteres; Enter mantém a atual; - para nenhuma)'
        } else {
            $prompt = T 'Admin password (12+ characters; Enter for none)' 'Senha de admin (12+ caracteres; Enter para nenhuma)'
        }
        if ([Console]::IsInputRedirected) {
            # (the answers come from a file or another program: no typing to hide, and a
            # hidden read would end PowerShell there)
            $v = Read-Host $prompt
        } else {
            $secure = Read-Host $prompt -AsSecureString
            $bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
            try { $v = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($bstr) } finally { [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr) }
        }
        # (one kept from before the 12 characters: the server would ignore it)
        $kept = Cfg-Get 'admin_password'
        if (-not $v -and $kept -and $kept.Length -lt 12) { Say 'The password set is shorter than 12 characters, and the server ignores it: type a new one (- for none).' 'A senha atual tem menos de 12 caracteres, e o servidor a ignora: digite uma nova (- para nenhuma).'; if (-not [Console]::IsInputRedirected) { continue } }
        if (-not $v) { break }
        if ($v -eq '-') { Cfg-Set 'admin_password' ''; break }
        if ($v.Length -lt 12) { Say 'At least 12 characters.' 'Pelo menos 12 caracteres.'; continue }
        if ($v -ne $v.Trim()) { Say 'No spaces at the start or the end (server.cfg would cut them).' 'Sem espaço no começo ou no fim (o server.cfg cortaria).'; continue }
        Cfg-Set 'admin_password' $v
        break
    }
    Say "Saved in $cfg." "Salvo em $cfg."
}

# the map: a preset's, given, or picked from the list
if ($maps.Count -eq 0) { Quit 1 "No map is installed in $root\maps." "Nenhum mapa instalado em $root\maps." }
$askShortcut = $false
if ($Preset) {
    $Map = Conf-Get "preset.$Preset"
    if (-not $Map) { Quit 1 "start.conf has no map for start-$Preset.cmd: run start.cmd once more." "o start.conf não tem mapa para start-$Preset.cmd: rode o start.cmd de novo." }
}
if ($Map) {
    $Map = $Map.Replace('\', '/')
    if ($maps -notcontains $Map) {
        Say "The map $Map is not installed. Installed:" "O mapa $Map não está instalado. Instalados:"
        foreach ($m in $maps) { Write-Host "  $m" }
        Quit 2 '' ''
    }
} else {
    $last = Conf-Get 'last'
    if (-not $last) { $last = Cfg-Get 'map' }
    Write-Host ''
    Say 'Maps:' 'Mapas:'
    $dflt = 0
    for ($i = 0; $i -lt $maps.Count; $i++) {
        $name = $maps[$i] -replace '^maps/', '' -replace '/global\.cfg$', ''
        $mark = ''
        if ($maps[$i] -eq $last) { $dflt = $i + 1; $mark = ' *' }
        Write-Host ('  {0,3}  {1}{2}' -f ($i + 1), $name, $mark)
    }
    while ($true) {
        if ($dflt) { $v = Ask "Map number [Enter: $dflt]" "Número do mapa [Enter: $dflt]" } else { $v = Ask 'Map number' 'Número do mapa' }
        if (-not $v -and $dflt) { $v = "$dflt" }
        $n = 0
        if ($v -and [int]::TryParse($v.Trim(), [ref]$n) -and $n -ge 1 -and $n -le $maps.Count) { $Map = $maps[$n - 1]; break }
    }
    $askShortcut = $true
}
Conf-Set 'last' $Map

# a shortcut that starts this map again with no question (only when asked); its file holds
# only plain letters, the map is in start.conf (UTF-8), never in the .cmd's code page
if ($askShortcut) {
    $name = $Map -replace '^maps/', '' -replace '/global\.cfg$', ''
    $plain = -join ($name.Normalize([Text.NormalizationForm]::FormD).ToCharArray() | Where-Object { [Globalization.CharUnicodeInfo]::GetUnicodeCategory($_) -ne 'NonSpacingMark' })
    $slug = ($plain -replace '[^A-Za-z0-9._-]+', '-').Trim('-')
    if (-not $slug) { $slug = 'map' }
    $shortcut = Join-Path $here "start-$slug.cmd"
    if (-not (Test-Path -LiteralPath $shortcut)) {
        $v = Ask "Create start-$slug.cmd, which starts this map again without asking? [y/N]" "Criar start-$slug.cmd, que inicia este mapa de novo sem perguntar? [s/N]"
        if ($v -match '^[yYsS]') {
            Conf-Set "preset.$slug" $Map
            $text = "@echo off`r`nrem openOMSI server on one map, with start.cmd (made by it)`r`ncall `"%~dp0start.cmd`" -Preset `"$slug`" %*`r`n"
            [IO.File]::WriteAllText($shortcut, $text, (New-Object System.Text.ASCIIEncoding))
            Say "Made $shortcut." "Criado $shortcut."
        }
    }
}

Cfg-Set 'map' $Map
Write-Host ''
Say "Starting on $Map. Type timings on, timings report or stop in this console." "Iniciando em $Map. Digite timings on, timings report ou stop neste console."
try {
    & $exe $root $cfg '--experimental-simulation'
    $code = $LASTEXITCODE
} finally {
    [Console]::OutputEncoding = $oldOut
}
exit $code
