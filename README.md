# Ripple Dock

One more pill in the dock of [rustyfiles](https://github.com/gelenmedya/rustyfiles), as an add-on. It stands beside the clock, in the dock's own glass and height.

![The pill](assets/dock.png)

<sub>The song, the people and the devices in the picture are made up.</sub>

- **Music**: cover, title, how far the song is, previous, pause and next. For music players that tell Windows what they play, not for browsers.
- **Discord call**: who is in it, who speaks and who is muted. Mute and deafen yourself with a click.
- **Batteries**: percent and a bar for each wireless device; red from 20 % down.
- **Small**: take the pill by its left end and pull it together. The cover becomes a record that turns with the music (click it to pause), and there is only who speaks,
  mute above deafen, and the emptiest battery. Pull it out again, or use Small in the menu.
- **Cables**: two short notes and a word above the pill when a device starts or stops charging. Your own `.wav` if you like, or no sound.
- It takes rustyfiles' colours, font, text size and language, or one of its own themes. It stands on every screen, leaves things out where the dock has little room, and hides while a program is full screen.

## Colours

![Themes, and the word about a cable](media/ripple-dock-colours.gif)

Twelve themes in Settings, Appearance. The last is yours: type two #hex colours, pick them in Windows' colour window, or press "CSS file", which opens `%APPDATA%\Ripple Dock\theme.css`. Save it and the pill takes the colours at once:

```css
:root {
  --background: #1E2A38;
  --accent: #FFD166;
  --text: #FFFFFF; /* optional */
}
```

Only these three are read; it is not a whole style sheet. The pill can also lean to the colour of the song's cover, or follow Ripple Island's theme.

## Settings

![Changing the settings](media/ripple-dock.gif)

<sub>Recorded from the program itself; the pointer is drawn in. Song, people and devices are made up.</sub>

Right-click the pill for a short menu, or its Settings. The preview at the top changes with every switch. There you choose what to show, how many people of the call, from which percent a battery is red and which devices are left out, how large the pill is and how much room its sections have, whether it is pinned to the bottom right corner of the screen, how far from there and how high it stands,
the colours, glass or a solid background, and the charging sound, the small pill, on which screens, and starting with Windows (off at first). It speaks English and Polish.

The search box finds any setting. The Ideas page lets you suggest something on GitHub and see the approved ones, and there are five animations for the
change of song, or the same one as on Ripple Island.

**Lyrics**: the CC button beside the music's buttons (or Settings, Music) lets the song's words run in the pill, line by line. They come from [lrclib.net](https://lrclib.net), which is told the song's title, artist, album and length; off until you turn it on.

![The song's words and the call in the pill](media/ripple-dock-lyrics.gif)

## The first start

A window in three steps says how the pill is used, shows in a moving picture how to make a Discord app, and takes its Client ID. Settings, About, "How it works" opens it again.

## Connecting Discord

The call needs a Discord app of your own; it is free. Music and batteries work without it.

1. Open <https://discord.com/developers/applications> and choose New Application.
2. Under OAuth2, add the redirect `http://localhost` and save.
3. Turn on **Public Client** there. Then no secret is needed.
4. Copy the Client ID and press Paste in the window, then Connect, and Authorize in Discord.

Without Public Client, use "Client Secret" in the same window: the secret goes to nobody but Discord and is kept encrypted for your Windows account.
Only one program at a time can change Discord's voice settings this way.

## Which batteries

| Device | How |
| --- | --- |
| Bluetooth devices | as Windows knows it |
| Corsair HS80 and Virtuoso receivers | asked over USB, without iCUE |
| Logitech Unifying, Bolt and Lightspeed receivers | asked over USB, without G HUB |
| Xbox controllers | XInput, in four steps |
| Attack Shark mice | their receiver, the way [BatTray](https://github.com/MertBak/battray) (MIT) reads it; not yet tried on a real one |
| Others | from the BatTray add-on, while it runs |

It only asks, it never changes anything on a device. Confirmed on a real device so far: the Corsair HS80 (also while iCUE runs). Please open an issue with what you see on others.

## Buttons and layout

In Settings, Layout: turn each section on or off and move it left. Two more buttons are off at first: one sends the sound to the next output
(headphones or speakers), one mutes the microphone for every program.

## What it keeps and what it sends

Settings are in `%APPDATA%\Ripple Dock`. It goes online only for: Discord once you connect it (to discord.com for the permission, and for the pictures of the people in the call), lyrics once you
turn them on (lrclib.net), and the approved suggestions of the Ideas page while you look at it (the GitHub API).

The code for a yearly recap ("Wrapped") is in it, switched off and with no page yet: nothing is counted unless the file `%APPDATA%\Ripple\wrapped.on`
exists. When on, it keeps in `%APPDATA%\Ripple\wrapped.json`, on this PC only, how many keys, clicks and copies there were (never which keys or what was
copied), and the names of the songs, artists and programs with their time. Nothing of it is sent.

`ripple-dock.exe --quit` (`rippledock.exe` when you build it yourself) ends it, `--uninstall` ends it and takes its start entry back.

## Building

Windows 11 and Rust (MSVC): `cargo build --release`, `cargo test`.

## Thanks

To rustyfiles for the glass, and to [PixelPerch](https://github.com/Rover1218/PixelPerch) by Rover1218, from which the music part comes.
Ideas and testing for its sister, Ripple Island: [IAmSympathy](https://github.com/IAmSympathy). MIT licence.
