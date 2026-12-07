PedalMate for macOS
===================

The macOS version of PedalMate is new. It is built for both Apple Silicon
and Intel Macs. If something does not work, please report it (see step 4).

Needs: macOS 11 Big Sur or newer, and Bluetooth LE.


1. Install
----------
Drag PedalMate onto the Applications folder in this window.


2. Start it the first time
--------------------------
PedalMate is not signed with an Apple developer certificate, so macOS
stops it the first time ("Apple could not verify PedalMate..."). To allow
it once:

- Double-click PedalMate in Applications and click Done (not Move to Bin).
- Open System Settings > Privacy & Security, scroll down to the message
  about PedalMate and click "Open Anyway", then confirm.

Or, in Terminal:

    xattr -dr com.apple.quarantine /Applications/PedalMate.app

After that it opens normally. macOS asks once whether PedalMate may use
Bluetooth: allow it, or trainers and heart rate straps cannot connect.
You can change that later in System Settings > Privacy & Security >
Bluetooth.

To look around without a trainer, run in Terminal:

    /Applications/PedalMate.app/Contents/MacOS/pedalmate --demo --workout


3. Connect your trainer
-----------------------
- Close Zwift or the Wahoo app on any phone or tablet (a trainer accepts
  only one controlling app).
- In PedalMate, open Devices, pedal to wake the trainer, click Scan,
  then Connect next to it. Do the same for a heart rate strap.


4. Report what happened
-----------------------
In Devices, click "Copy log", then open an issue at
https://github.com/cdwilson127/pedalmate/issues and paste the log there.
The log is also saved in
~/Library/Application Support/pedalmate/pedalmate.log

Your settings and rides are kept in ~/Library/Application Support/pedalmate
