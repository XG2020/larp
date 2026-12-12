# Shared provenance validation for the deliberately small Our Radio v0.2.0 patch.
function Get-OurRadioPins {
    [pscustomobject]@{
        Version = '0.2.0'
        Commit = '63adc336e374b2afc81d8e74b28ad68ed184bd38'
        ArchiveSha256 = '20E759BCB4C1265970573EA66A7580B8690C03322495AECFD3DF9C23BCE256BF'
        PublisherSha256 = 'AEE32DE6D9623A5D93B7508A1EEF138C4CAEF1E3273005374A17F9173CC356E7'
        ModuleSha256 = 'FBC2475C61B982E380395A0630AC65990A8D4252B31A6563E78AA3C839C82C7C'
    }
}

function Get-OurRadioSourcePins([switch]$Patched) {
    $files = [ordered]@{
        '.gitignore' = '0B99A050AEA6AB5B18CEBD347687D521CABA3977C94DF6BB13F6F9B09D7BBD90'
        'Cargo.lock' = '90ABE692B50331F40932902A67F10B9A13FAB5F2E7C3C76C794483F2E3C13632'
        'Cargo.toml' = '45D132854E00529A517D070EBD23C833CF585979B6D552AAE30D5C37CC455336'
        'README.md' = '41DD47C154B9D2560F41CF61CB095DB305C6BECC62A177020AACA4C5E79E3136'
        'docs/radio-wheel.png' = '11B37A538C6188EF1BE385B09B3DCA03CABBC7E92B346D59367F93BD8BA50596'
        'docs/station-logo.jpg' = 'B6EB79E836F14EB892F23E155088FFE4EEF2F917DE96D2B7EB33B04CD3D01158'
        'src/effect.rs' = '473192E230C602F9D0DC560C1E0D41434940A7CFF8172DB97896422BC2F097F9'
        'src/game_radio.rs' = '75A60BE49D88B2C15F31F6CC627486E4972F56C57EDABE06FE954895E2C82B1B'
        'src/lib.rs' = 'A074F8B9C741622E433305A9B7D3D8E878F17A37AEC16EA7365793B6A951EAC4'
        'src/logo.rs' = '1966B564A207807825C32C627568F6977A4FCCF057F9B980DB065203B7B8D253'
        'src/media.rs' = 'E1389FC7D848BFCB2F892DD0C70C06BADE34061C66201D96944BA801A74D9A1E'
        'src/song.rs' = '62076ADFED46E737C088912A27446EAE8FD8C8F5D1A1F73472D56AC421361B95'
        'src/station-logo.bc7' = '2E9FCCA928EEE7639F5D6B55876FF6709543AF3458A89E1442B70E2F9D475FB0'
        'tools/encode_logo.py' = 'D32852ACABA16771A2B2841C781057802366F8413507ED0019010A3D45333B09'
    }
    if ($Patched) {
        $files['Cargo.toml'] = '9BC3F16C03C393ACECCBBBAC992DF870C311033F5C075253D6E1E6ECC6516B50'
        $files['src/lib.rs'] = '6910A975292E806F07CBDA3F26CA80E869FDBFB1BCD1D47BB16B597388873556'
        $files['src/volume.rs'] = (Get-OurRadioPins).ModuleSha256
    }
    return ,$files
}

function Assert-OurRadioSource([string]$SourceDirectory, [switch]$Patched) {
    $root = (Resolve-Path -LiteralPath $SourceDirectory).ProviderPath
    $rootItem = Get-Item -LiteralPath $root -Force
    if (!$rootItem.PSIsContainer -or ($rootItem.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Our Radio source must be a regular directory.'
    }
    $pins = Get-OurRadioSourcePins -Patched:$Patched
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($item in Get-ChildItem -LiteralPath $root -Recurse -Force) {
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Linked Our Radio source: $($item.FullName)" }
        if ($item.PSIsContainer) { continue }
        $name = $item.FullName.Substring($root.Length + 1).Replace('\', '/')
        if (!$pins.Contains($name) -or (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash -cne $pins[$name]) {
            throw "Unrecognized or changed Our Radio source: $name"
        }
        [void]$seen.Add($name)
    }
    if ($seen.Count -ne $pins.Count) { throw 'Our Radio source is incomplete.' }
    $root
}

function Assert-OurRadioBuild([string]$ManifestPath, [string]$PluginPath) {
    $manifestFile = Get-Item -LiteralPath $ManifestPath -Force
    if ($manifestFile.PSIsContainer -or ($manifestFile.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Our Radio build manifest must be a regular file.'
    }
    $manifest = [IO.File]::ReadAllText($manifestFile.FullName) | ConvertFrom-Json
    $pins = Get-OurRadioPins
    if ($manifest.Schema -ne 1 -or $manifest.Patch -cne 'saved-volume-on-resume-v1' -or
        $manifest.UpstreamVersion -cne $pins.Version -or $manifest.UpstreamCommit -cne $pins.Commit -or
        $manifest.ArchiveSha256 -cne $pins.ArchiveSha256 -or $manifest.PublisherSha256 -cne $pins.PublisherSha256 -or
        $manifest.ModuleSha256 -cne $pins.ModuleSha256 -or $manifest.Target -cne 'x86_64-pc-windows-msvc' -or
        $manifest.SourceDirectory -cne 'source' -or $manifest.PluginFile -cne 'our-radio.asi' -or
        $manifest.TestLog -cne 'test.log' -or $manifest.BuildLog -cne 'build.log' -or
        $manifest.TestCommand -cne 'cargo test --locked --target x86_64-pc-windows-msvc' -or
        $manifest.BuildCommand -cne 'cargo build --release --locked --target x86_64-pc-windows-msvc' -or
        $manifest.RustVersion -cnotmatch '^rustc 1\.98\.1 ' -or $manifest.TestsPassed -ne 8 -or $manifest.VolumeTestsPassed -ne 2) {
        throw 'Our Radio build provenance differs from the approved volume patch.'
    }
    $expected = Get-OurRadioSourcePins -Patched
    if (@($manifest.SourceSha256.PSObject.Properties).Count -ne $expected.Count) { throw 'Our Radio source manifest is incomplete.' }
    foreach ($name in $expected.Keys) {
        if ($manifest.SourceSha256.$name -cne $expected[$name]) { throw "Our Radio source manifest differs: $name" }
    }
    $buildRoot = $manifestFile.DirectoryName
    $source = Assert-OurRadioSource (Join-Path $buildRoot 'source') -Patched
    foreach ($pair in @(@('test.log', $manifest.TestLogSha256), @('build.log', $manifest.BuildLogSha256))) {
        $file = Get-Item -LiteralPath (Join-Path $buildRoot $pair[0]) -Force
        if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash -cne $pair[1]) {
            throw "Our Radio build log differs: $($pair[0])"
        }
    }
    $testText = [IO.File]::ReadAllText((Join-Path $buildRoot 'test.log'))
    if ($testText -notmatch 'test result: ok\. 8 passed; 0 failed;' -or
        $testText -notmatch 'reentering_the_car_restores_saved_gain_before_resuming_the_same_track .*ok' -or
        $testText -notmatch 'a_replacement_output_sink_uses_the_saved_step_and_mute_stays_silent .*ok') {
        throw 'Our Radio volume regressions did not pass.'
    }
    if ([IO.File]::ReadAllText((Join-Path $buildRoot 'build.log')) -notmatch 'Finished .release. profile') {
        throw 'Our Radio release build did not finish.'
    }
    $plugin = Get-Item -LiteralPath $PluginPath -Force
    $built = Get-Item -LiteralPath (Join-Path $buildRoot 'our-radio.asi') -Force
    foreach ($file in $plugin, $built) {
        if ($file.PSIsContainer -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            $manifest.PluginSha256 -cnotmatch '^[A-F0-9]{64}$' -or
            (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash -cne $manifest.PluginSha256) {
            throw 'Our Radio plugin differs from its verified build manifest.'
        }
    }
    [pscustomobject]@{ Manifest = $manifest; ManifestPath = $manifestFile.FullName; SourceDirectory = $source; PluginSha256 = $manifest.PluginSha256 }
}
