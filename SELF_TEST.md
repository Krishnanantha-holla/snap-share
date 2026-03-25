# Self Test Guide

## Ubuntu app test

1. Open terminal in project root:

```bash
cd /home/krishnanantha/phone-link-ubuntu
cargo run
```

2. Ubuntu window should open as **Ubuntu Phone Link**.

## Android app test

Use Android Studio and open:

- `android-companion/` (as project module source), or copy files into your existing Android app.

Launch activity:

- `com.example.phonelink.MainActivity`

From the demo screen:

1. Enter Ubuntu LAN IP in host field.
2. Tap **Start Companion Service**.
3. Tap **Send Battery Test**, **Send Media Test**, **Send Clipboard Test**.
4. In Ubuntu app, verify updates appear in status/activity.
5. Click **Send Ubuntu Clipboard** on Ubuntu and verify Android clipboard changes.

## Best environment for testing

- Use a **real Android phone + Ubuntu laptop on same Wi-Fi** for the most reliable clipboard/background behavior.
- Emulator also works for protocol tests, but clipboard/background behavior can differ.

## Networking checks

- Ubuntu and Android must be on same local network.
- Port `7878` must be reachable from Android to Ubuntu.
- If blocked, allow firewall inbound on `7878`.
