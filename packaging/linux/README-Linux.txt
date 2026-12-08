PedalMate for Linux
===================

Install
-------
Open a terminal in this folder and run:

    ./install.sh

This copies PedalMate to ~/.local/bin and adds it to your app menu (no
administrator password needed). Then open PedalMate from the menu, or run:

    ~/.local/bin/pedalmate

To look around without a trainer:

    ~/.local/bin/pedalmate --demo --workout

Update: run  pedalmate-update  in a terminal. It downloads the newest
release from GitHub, checks it and installs it. (Or download the new
version yourself and run ./install.sh again.)
Remove: ./install.sh --uninstall (your settings and rides are kept).


Needs
-----
- A 64-bit PC with Ubuntu 22.04, Debian 12, Fedora 36, Linux Mint 21 or
  newer (any distribution with glibc 2.35 or later).
- Bluetooth LE, through BlueZ (the "bluez" package).
- A graphics card with OpenGL 3.3 (almost any from the last ten years).
- For workout sounds: pw-play, paplay or aplay (usually already installed).

On a laptop with an NVIDIA card, PedalMate opens its window through
XWayland when the desktop is Wayland: the card's frames reach the screen
a refresh sooner that way (up to twice the frames a second). To choose
yourself: Settings, 3D graphics, Window (from the next start).

If it does not start and the terminal names a missing library (such as
libXcursor or libxkbcommon-x11), install it; on Fedora:
sudo dnf install libXcursor libXrandr libXi libxkbcommon-x11


Your data
---------
Settings and rides are kept in ~/.local/share/pedalmate.
Problems? In Devices, click "Copy log", then open an issue at
https://github.com/cdwilson127/pedalmate/issues and paste the log there.
