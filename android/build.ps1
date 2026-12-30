# Requires JDK 17, Android SDK 34 + Build Tools 34.0.0, Kotlin 1.7+.
param([string]$Sdk=$env:ANDROID_HOME, [string]$KotlinLib=$env:KOTLIN_LIB)
$ErrorActionPreference='Stop'
if (!$Sdk) { $Sdk=Join-Path $env:LOCALAPPDATA 'Android\Sdk' }
if (!$KotlinLib) {
    $compiler=Get-ChildItem "$HOME/.gradle/wrapper/dists/*/*/*/lib/kotlin-compiler-embeddable-*.jar" -ErrorAction SilentlyContinue | Select-Object -Last 1
    if ($compiler) { $KotlinLib=$compiler.DirectoryName }
    elseif ($env:KOTLIN_HOME) { $KotlinLib=Join-Path $env:KOTLIN_HOME lib }
    else { throw 'Set KOTLIN_LIB to the Kotlin compiler lib directory.' }
}
$kotlin=Get-ChildItem "$KotlinLib/kotlin-stdlib*.jar" | Where-Object { $_.Name -match '^kotlin-stdlib(-[0-9.]+)?\.jar$' } | Select-Object -First 1 -ExpandProperty FullName
if (!$kotlin) { throw "Kotlin stdlib not found in $KotlinLib" }
$java=Join-Path $env:JAVA_HOME 'bin/java.exe'
$bt=Join-Path $Sdk 'build-tools/34.0.0'
$platform=Join-Path $Sdk 'platforms/android-34/android.jar'
function Confirm-BuildStep { if($LASTEXITCODE -ne 0){throw "Android build failed ($LASTEXITCODE)"} }
Push-Location $PSScriptRoot
try {
    New-Item -ItemType Directory -Force build/assets,../dist | Out-Null
    foreach($name in 'deck.css','deck.js','icons.js','i18n.js','phone.html','phone.js'){
        Copy-Item "../web/$name" "build/assets/$name" -Force
    }
    & $java -cp "$KotlinLib/*" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler -no-stdlib -no-reflect -jvm-target 1.8 -cp "$platform;$kotlin" -d build/app.jar MainActivity.kt
    Confirm-BuildStep
    & $java -cp "$bt/lib/d8.jar" com.android.tools.r8.D8 --release --min-api 26 --lib $platform --output build build/app.jar $kotlin
    Confirm-BuildStep
    & "$bt/aapt.exe" package -f -M AndroidManifest.xml -S res -I $platform -A build/assets -F build/base.apk
    Confirm-BuildStep
    & "$env:JAVA_HOME/bin/jar.exe" uf build/base.apk -C build classes.dex
    Confirm-BuildStep
    & "$bt/zipalign.exe" -f 4 build/base.apk build/aligned.apk
    Confirm-BuildStep
    # Keep this private signing identity between upgrades. Neither file belongs in Git.
    if (!(Test-Path signing/streamdroid.jks)) {
        New-Item -ItemType Directory -Force signing | Out-Null
        $random=New-Object byte[] 32
        [System.Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($random)
        [Convert]::ToBase64String($random) | Set-Content signing/pass -Encoding ascii
        & "$env:JAVA_HOME/bin/keytool.exe" -genkeypair -alias streamdroid -storetype PKCS12 -keyalg RSA -keysize 3072 -validity 10000 -keystore signing/streamdroid.jks -storepass:file signing/pass -dname 'CN=StreamDroid'
        Confirm-BuildStep
    }
    & $java -jar "$bt/lib/apksigner.jar" sign --ks signing/streamdroid.jks --ks-pass file:signing/pass --out ../dist/StreamDroid.apk build/aligned.apk
    Confirm-BuildStep
    & $java -jar "$bt/lib/apksigner.jar" verify --verbose ../dist/StreamDroid.apk
    Confirm-BuildStep
} finally { Pop-Location }
