# GHZ Voice on Linux

**State: written, not compiled and not tried on any desktop.** The table says what the code is made
to do, and what the sources of each desktop allow. It is a plan to test, not a promise. "Known app":
the text goes back to the window where you started to talk, and a terminal gets Ctrl+Shift+V.

## What should work where

| Desktop | Shortcut | Paste | Known app |
| --- | --- | --- | --- |
| X11 | Press, and hold | With `xdotool` | Yes |
| GNOME 48 or later, Wayland | After a question of GNOME | Doubtful, see below | No |
| GNOME 45 to 47, Wayland | With a command, see below | Doubtful, see below | No |
| KDE Plasma 6, Wayland | After a question of Plasma | After a question of Plasma | No |
| KDE Plasma 5.27, Wayland | After a question of Plasma | The question comes back each time the app starts | No |
| Hyprland | Link a key to the shortcut of the app | With `wtype` | Yes, with `hyprctl` |
| Sway | With a command, see below | With `wtype` | Yes, with `swaymsg` |

Try X11 first ("on Xorg" at the login screen, where it is still offered): it has the fewest limits.

- **GNOME, Wayland:** GNOME lets only the window in front use the clipboard. `wl-clipboard` opens a
  tiny window to get around it, and its manual says that this can hang. GHZ Voice then gives up after
  a few seconds and says so: the text is only in the history, if you keep one.
- **Older than GNOME 45 or Plasma 5.27, Wayland:** turn off the paste in Settings. On Plasma 5.26 and
  older, the desktop accepts the keys and ignores them: GHZ Voice believes that it pasted.
- **Other desktops** were not looked at.

When the desktop refuses the paste, the text stays in the clipboard and the bar says it: press Ctrl+V.

At the first paste on GNOME and KDE, the desktop asks if GHZ Voice can control the keyboard. That
first text is copied, not pasted, unless you answer within 3 seconds. The next ones are pasted. GHZ
Voice only uses this to press Ctrl+V, but the desktop gives the whole keyboard: it is your choice.
After a no, GHZ Voice only copies, and asks again after it is restarted.

On Wayland, the shortcuts are asked once, at the start. Change them in the settings of the desktop,
not in GHZ Voice. Recent portals (1.21 and later) refuse the shortcuts to an app that the desktop
does not know, which is probably the case of the AppImage: use a command. If the portal restarts, the
shortcuts stop until GHZ Voice restarts.

## A shortcut with a command

GHZ Voice must be running: if not, the command opens it and does not listen. In the keyboard settings
of the desktop, link a key to:

    ghz-voice --toggle

Sway can also do "hold to talk":

    bindsym Mod4+g exec ghz-voice --start
    bindsym --release Mod4+g exec ghz-voice --stop

On Wayland, Escape does not forget a dictation: link a key to `ghz-voice --cancel` for that. And
`ghz-voice --again` writes the last dictation again.

With the AppImage, write the full path of the file instead of `ghz-voice`.

## What it needs

- X11: `xclip` and `xdotool`. Wayland: `wl-clipboard`, and `wtype` on Sway and Hyprland.
- For the key of an online service only: `secret-tool` (package `libsecret-tools` or `libsecret`)
  and a keyring that is open.

The deb and rpm packages ask for these. The AppImage does not contain them: add them yourself.

## What Wayland does not allow

These are choices of Wayland and of the desktops. No code of GHZ Voice can change them.

- **Take a key without the desktop.** The desktop asks you once, or you link a command. Escape cannot
  be taken for the time of a dictation.
- **Paste without the desktop.** On GNOME and KDE, its question comes at the first paste, and it
  lends the whole keyboard or nothing.
- **Know the app in front, on GNOME and KDE.** So the text goes where the cursor is when it is ready,
  and not where you started to talk. The clean-up does not know that you are in a terminal or in a
  mail. For the terminals, turn on "Paste with Ctrl+Shift+V" in Settings: it then serves everywhere,
  and some apps do something else with it.
- **Choose the place of the bar, and keep it above the other windows.** The desktop decides.

## Limits

- **Passwords:** Linux does not tell when you are in a password field. Do not dictate a password: it
  would stay in the history.
- **Terminals:** xterm and urxvt have no key to paste the clipboard. The text is copied, and the bar
  says it. The terminal inside an editor is seen as the editor: there, GHZ Voice presses Ctrl+V.
- **Two dictations that follow each other:** no space is put between them. Linux does not say if you
  moved the cursor in between.
- **The window** still says "Mac" in some sentences.
- **Clipboard:** what you had copied comes back in one form only (files, a PNG picture, or plain
  text). A clipboard manager can keep your dictations.
- **fn key:** no app can see it on Linux. The default is Ctrl+Alt+Space to hold, Ctrl+Alt+G to press,
  and Ctrl+Alt+V to write the last dictation again.
- **Speed:** Whisper uses the processor, not the graphics card. Take a small model.

## Build

Build on the oldest system that you want to support: the packages do not work on older ones. On
Debian and Ubuntu, the build needs these packages: build-essential, cmake, clang, file,
libwebkit2gtk-4.1-dev, libssl-dev, libxdo-dev, libayatana-appindicator3-dev, librsvg2-dev and
libasound2-dev. Then, as on the Mac: `npm run build`. The packages are in
`src-tauri/target/release/bundle`.

The clipboard has a test of its own, which needs an X11 screen that is not yours: run the ignored test
`x11_gives_back_what_was_copied` under `xvfb-run`, with `xclip`. The usual tests never touch the
clipboard.
