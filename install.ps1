& {
    $ErrorActionPreference = 'Stop'
    if ($PSVersionTable.PSVersion -lt [version]'5.1') {
        throw 'PowerShell 5.1 or later is required.'
    }
    $arch = $env:PROCESSOR_ARCHITEW6432
    if (-not $arch) { $arch = $env:PROCESSOR_ARCHITECTURE }
    if ($env:OS -ne 'Windows_NT' -or $arch -ne 'AMD64') {
        throw "Unsupported platform: $env:OS $arch. The Windows release requires x86-64."
    }
    if (-not $env:LOCALAPPDATA) {
        throw 'LOCALAPPDATA is not set.'
    }

    $folder = 'tasklode-x86_64-pc-windows-msvc'
    $archive = "$folder.zip"
    $installDir = Join-Path $env:LOCALAPPDATA 'Programs\tasklode'
    if ($env:TASKLODE_INSTALL_DIR) {
        $installDir = [IO.Path]::GetFullPath($env:TASKLODE_INSTALL_DIR)
    }
    $destination = Join-Path $installDir 'tasklode.exe'
    $id = [Guid]::NewGuid().ToString('N')
    $temp = Join-Path ([IO.Path]::GetTempPath()) "tasklode-$id"
    $staged = Join-Path $installDir ".tasklode-$id.tmp"

    $protocol = [Net.ServicePointManager]::SecurityProtocol
    try {
        if ($PSVersionTable.PSEdition -eq 'Desktop') {
            [Net.ServicePointManager]::SecurityProtocol = $protocol -bor [Net.SecurityProtocolType]::Tls12
        }
        $tag = $env:TASKLODE_VERSION
        if (-not $tag) {
            $uri = 'https://api.github.com/repos/FTarkowski/tasklode/releases'
            $release = (Invoke-RestMethod -UseBasicParsing -Uri $uri -TimeoutSec 30 -Headers @{
                Accept = 'application/vnd.github+json'
            }) | Where-Object { $_.draft -eq $false } | Select-Object -First 1
            if (-not $release.tag_name) { throw 'No published Tasklode release found.' }
            $tag = $release.tag_name
        }
        if ($tag -cnotmatch '\A[a-zA-Z0-9][a-zA-Z0-9._+-]*\z') {
            throw "Invalid release tag: $tag"
        }
        $base = "https://github.com/FTarkowski/tasklode/releases/download/$tag"
        [void][IO.Directory]::CreateDirectory($temp)
        $zip = Join-Path $temp $archive
        $sums = Join-Path $temp 'SHA256SUMS'
        Invoke-WebRequest -UseBasicParsing -Uri "$base/$archive" -OutFile $zip -TimeoutSec 180
        Invoke-WebRequest -UseBasicParsing -Uri "$base/SHA256SUMS" -OutFile $sums -TimeoutSec 180
        $pattern = '^([a-fA-F0-9]{64})\s+\*?' + [regex]::Escape($archive) + '\s*$'
        $hashes = @(foreach ($line in Get-Content -LiteralPath $sums) {
            if ($line -cmatch $pattern) { $Matches[1] }
        })
        if ($hashes.Count -ne 1) { throw "Missing or invalid SHA256SUMS entry for $archive." }
        if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $hashes[0]) {
            throw "SHA-256 mismatch for $archive."
        }

        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [void][IO.Directory]::CreateDirectory($installDir)
        $package = [IO.Compression.ZipFile]::OpenRead($zip)
        try {
            $entry = $package.GetEntry("$folder/tasklode.exe")
            if (-not $entry -or $entry.Length -eq 0) { throw "Could not extract $folder/tasklode.exe." }
            [IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $staged)
        } finally {
            $package.Dispose()
        }
        if ([IO.File]::Exists($destination)) {
            [IO.File]::Replace($staged, $destination, [NullString]::Value)
        } else {
            [IO.File]::Move($staged, $destination)
        }

        $userEnvironment = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment')
        try {
            # Preserve expandable entries such as %USERPROFILE% in the user's PATH.
            $userPath = $userEnvironment.GetValue('Path', $null, 'DoNotExpandEnvironmentNames')
            $entries = [Environment]::ExpandEnvironmentVariables([string]$userPath) -split ';'
            if (($entries | ForEach-Object { $_.TrimEnd('\') }) -notcontains $installDir) {
                $kind = if ($null -eq $userPath) { 'String' } else { $userEnvironment.GetValueKind('Path') }
                $newPath = $installDir
                if ($userPath) { $newPath += ";$userPath" }
                $userEnvironment.SetValue('Path', $newPath, $kind)
            }
        } finally {
            $userEnvironment.Dispose()
        }
        if ((($env:Path -split ';') | ForEach-Object { $_.TrimEnd('\') }) -notcontains $installDir) {
            $env:Path = "$installDir;$env:Path"
        }
        Write-Output "Installed Tasklode $tag in $installDir"
        $autostart = $env:TASKLODE_AUTOSTART -ceq '1'
        if (-not $env:TASKLODE_AUTOSTART -and $Host.Name -eq 'ConsoleHost' -and [Environment]::UserInteractive -and
            -not [Console]::IsInputRedirected -and -not [Console]::IsOutputRedirected -and
            -not ([Environment]::GetCommandLineArgs() -match '^[-/]noni')) {
            $autostart = (Read-Host 'Start Tasklode at login? [y/N]') -match '^y(es)?$'
        }
        if ($autostart) {
            & $destination service install
            if ($LASTEXITCODE -ne 0) { throw 'Could not install the Tasklode login service.' }
        }
        Write-Output 'Next: cd your-repo; tasklode'
        Write-Output "Uninstall: remove $installDir and remove its entry from your user Path."
    } finally {
        if ($PSVersionTable.PSEdition -eq 'Desktop') {
            [Net.ServicePointManager]::SecurityProtocol = $protocol
        }
        Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $staged -Force -ErrorAction SilentlyContinue
    }
}
