# Memory use

[Back to Jellybeacon](../README.md)

![Memory in megabytes. Installed: 8 in the background, 43 with the settings window open and 9 after closing it. AppImage: 21, 59 and 25.](../assets/memory.svg)

The settings window is a separate process, so its memory is given back when you close it.

## How this was measured

With version 0.2.2 on KDE's window manager (KWin 6.8.4) and an AMD graphics card, in January 2027,
while an episode was playing on a test server. The numbers are the middle value of three runs, with
all processes of Jellybeacon included. They are the proportional set size (PSS), in which memory
shared with other programs is divided among them. They vary a little between systems, and for the
AppImage also between runs.
