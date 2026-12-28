# Builds dist\TripPlanner-<version>.apk. Needs the Android SDK and NDK, a JDK,
# Rust's Android targets and cargo-ndk. No Gradle.
#   powershell -ExecutionPolicy Bypass -File android\build.ps1 [-Emulator]
param([switch]$Emulator)   # also build for the x86_64 emulator
$ErrorActionPreference = 'Stop'

$here = $PSScriptRoot
$root = Split-Path $here
$sdk = if ($env:ANDROID_HOME) { $env:ANDROID_HOME } else { "$env:LOCALAPPDATA\Android\Sdk" }
$tools = (Get-ChildItem "$sdk\build-tools" | Sort-Object Name | Select-Object -Last 1).FullName
$ndk = (Get-ChildItem "$sdk\ndk" | Sort-Object Name | Select-Object -Last 1).FullName
$androidJar = "$sdk\platforms\android-34\android.jar"
$java = "$env:JAVA_HOME".TrimEnd('\') + '\bin'
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version\s*=\s*"(.+)"').Matches[0].Groups[1].Value
$out = "$root\target\apk"

function Invoke-Tool([string]$what, [scriptblock]$run) {
    & $run
    if ($LASTEXITCODE) { throw "$what failed" }
}

if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force "$out\classes", "$out\dex", "$out\aar", "$here\libs", "$root\dist" | Out-Null

# 1. The Rust code, as a library the Java activity loads.
$env:ANDROID_NDK_HOME = $ndk
$targets = @{ 'arm64-v8a' = 'aarch64-linux-android' }
if ($Emulator) { $targets['x86_64'] = 'x86_64-linux-android' }
$abiArgs = $targets.Keys | ForEach-Object { '-t', $_ }
Push-Location $root
try {
    Invoke-Tool 'The Rust build' { cargo ndk @abiArgs --platform 30 rustc --release --lib --crate-type cdylib }
} finally { Pop-Location }
foreach ($abi in $targets.Keys) {
    New-Item -ItemType Directory -Force "$out\lib\$abi" | Out-Null
    Copy-Item "$root\target\$($targets[$abi])\release\libtrip_planner.so" "$out\lib\$abi"
    Invoke-Tool 'Stripping' { & "$ndk\toolchains\llvm\prebuilt\windows-x86_64\bin\llvm-strip.exe" "$out\lib\$abi\libtrip_planner.so" }
}

# 2. Java libraries: the certificate checker (from the rustls project) and the
#    Kotlin runtime it needs.
$verifier = "$here\libs\rustls-platform-verifier-0.2.0.aar"
$kotlin = "$here\libs\kotlin-stdlib-1.9.24.jar"
if (-not (Test-Path $verifier)) {
    Invoke-WebRequest -UseBasicParsing -OutFile $verifier 'https://raw.githubusercontent.com/rustls/rustls-platform-verifier/maven-archive/android-release-support/maven/org/rustls/rustls-platform-verifier/0.2.0/rustls-platform-verifier-0.2.0.aar'
}
if (-not (Test-Path $kotlin)) {
    Invoke-WebRequest -UseBasicParsing -OutFile $kotlin 'https://repo1.maven.org/maven2/org/jetbrains/kotlin/kotlin-stdlib/1.9.24/kotlin-stdlib-1.9.24.jar'
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::ExtractToDirectory($verifier, "$out\aar")

# 3. Compile the Java and turn everything into Android's format.
$sources = (Get-ChildItem "$here\java" -Recurse -Filter *.java).FullName
Invoke-Tool 'javac' { & "$java\javac.exe" -nowarn -encoding UTF-8 --release 11 -classpath $androidJar -d "$out\classes" $sources }
Invoke-Tool 'jar' { & "$java\jar.exe" --create --file "$out\app.jar" -C "$out\classes" . }
Invoke-Tool 'd8' { & "$tools\d8.bat" --release --min-api 30 --lib $androidJar --output "$out\dex" "$out\app.jar" "$out\aar\classes.jar" $kotlin }

# 4. Package, align and sign.
Invoke-Tool 'aapt2 compile' { & "$tools\aapt2.exe" compile --dir "$here\res" -o "$out\res.zip" }
# Android only installs an update with a higher number: 1.2.3 is 10203.
$v = [version]$version
$code = $v.Major * 10000 + $v.Minor * 100 + $v.Build
Invoke-Tool 'aapt2 link' { & "$tools\aapt2.exe" link -o "$out\unaligned.apk" -I $androidJar --manifest "$here\AndroidManifest.xml" --min-sdk-version 30 --target-sdk-version 34 --version-code $code --version-name $version "$out\res.zip" }
$zip = [IO.Compression.ZipFile]::Open("$out\unaligned.apk", 'Update')
try {
    foreach ($dex in Get-ChildItem "$out\dex" -Filter *.dex) {
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $dex.FullName, $dex.Name) | Out-Null
    }
    foreach ($abi in $targets.Keys) {
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, "$out\lib\$abi\libtrip_planner.so", "lib/$abi/libtrip_planner.so") | Out-Null
    }
} finally { $zip.Dispose() }
Invoke-Tool 'zipalign' { & "$tools\zipalign.exe" -f -p 4 "$out\unaligned.apk" "$out\aligned.apk" }

# The same key must sign every version, or the phone refuses the update.
$key = "$here\signing.keystore"
if (-not (Test-Path $key)) {
    Invoke-Tool 'keytool' { & "$java\keytool.exe" -genkeypair -keystore $key -storepass tripplanner -keypass tripplanner -alias tripplanner -keyalg RSA -keysize 2048 -validity 10000 -dname 'CN=Trip Planner' }
}
$apk = "$root\dist\TripPlanner-$version.apk"
Invoke-Tool 'apksigner' { & "$tools\apksigner.bat" sign --ks $key --ks-pass pass:tripplanner --out $apk "$out\aligned.apk" }
Remove-Item "$apk.idsig" -ErrorAction SilentlyContinue
"Built $apk"
