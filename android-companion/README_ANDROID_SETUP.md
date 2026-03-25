# Android Companion Setup (Android Studio)

This folder contains Kotlin skeleton files that match the Ubuntu protocol in [ANDROID_PROTOCOL.md](../ANDROID_PROTOCOL.md).

## 1) Add dependencies

In your app-level Gradle file, include:

```kotlin
dependencies {
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.8.1")
    implementation("org.jetbrains.kotlinx:kotlinx-serialization-json:1.7.1")
    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.appcompat:appcompat:1.7.0")
}
```

In plugins:

```kotlin
plugins {
    id("org.jetbrains.kotlin.plugin.serialization") version "2.0.21"
}
```

## 2) Add permissions and service

In AndroidManifest.xml:

```xml
<uses-permission android:name="android.permission.INTERNET" />
<uses-permission android:name="android.permission.FOREGROUND_SERVICE" />
<uses-permission android:name="android.permission.POST_NOTIFICATIONS" />

<application ...>
    <service
        android:name=".service.PhoneLinkService"
        android:exported="false"
        android:foregroundServiceType="dataSync" />
</application>
```

For Android 13+, request notification permission at runtime.

## 3) Copy source files

Copy these files into your Android app package:

- app/src/main/java/com/example/phonelink/protocol/ProtocolModels.kt
- app/src/main/java/com/example/phonelink/net/PhoneLinkClient.kt
- app/src/main/java/com/example/phonelink/service/PhoneLinkService.kt
- app/src/main/java/com/example/phonelink/MainActivity.kt
- app/src/main/res/layout/activity_main.xml
- app/src/main/AndroidManifest.xml (or merge entries into your existing manifest)

## 4) Start the service

From your Activity/ViewModel, start the companion service:

```kotlin
PhoneLinkService.start(
    context = applicationContext,
    host = "192.168.1.20", // Ubuntu machine IP
    port = 7878,
    deviceId = "pixel8-123",
    deviceName = "Pixel 8 Pro"
)
```

## 5) Confirm end-to-end

- Launch Ubuntu app.
- In Ubuntu UI, use Arm Wi-Fi Pairing and enter Android device id or IP.
- Open Android app (demo `MainActivity`) and press `Start Companion Service`.
- Verify Ubuntu shows Wi-Fi connected and receives battery/media/notification updates.
- Copy text on Android and verify Ubuntu receives clipboard update.
- In Ubuntu, click `Send Ubuntu Clipboard` and verify Android clipboard updates.

## Where to test as an app

### Ubuntu app

- Open this workspace folder in terminal: `/home/krishnanantha/phone-link-ubuntu`
- Run: `cargo run`
- App window should launch as `Ubuntu Phone Link`

### Android app

- Open the Android project in Android Studio.
- Run the app on:
    - a real Android phone (recommended for clipboard/background behavior), or
    - Android Emulator (works for Wi-Fi protocol tests; clipboard behavior may vary).

### Network testing notes

- Ubuntu and Android must be on the same Wi-Fi network.
- Use Ubuntu machine LAN IP in Android host field (e.g. `192.168.1.20`).
- Ensure firewall allows inbound TCP `7878` on Ubuntu.

## Notes

- This is an MVP socket layer and protocol shell.
- File transfer payload streaming and media session integration are intentionally left for next step.
- Clipboard sync is bidirectional in this skeleton (Android listener + Ubuntu push action + inbound apply).
