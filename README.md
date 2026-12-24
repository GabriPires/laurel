# Laurel

*[Em português](README.pt-BR.md)*

**A free, open-source game clip recorder for Windows. No ads, no account, and every feature is included.**

Laurel keeps the last seconds of the game you are playing. When something good happens, press **F8** and it becomes a clip. Laurel finds your games by itself, records the game's sound separately from your voice, and keeps everything on your PC.

![Laurel's library, with clips and screenshots of Balatro, ARC Raiders, Deadlock and Overwatch grouped by day](docs/images/library.en.webp)

- **No setup before you play.** Laurel finds the games from Steam, Epic, Riot and Xbox, and some from elsewhere, such as Minecraft. It starts to record when a game opens and stops when it closes. If it misses one, you can add it.
- **Your voice on its own track.** Each clip has a track with the game's sound, another with your microphone, and one with both. Discord and music stay out, unless you want them in.
- **Clips of your Steam achievements.** When you unlock one that few players have, Laurel saves the clip by itself.
- **The whole game, if you want it.** From version 1.1.0 on, Laurel can also record each game from start to end. **F8** then marks the moment in the recording, and you cut the clips later. It is off until you turn it on.
- **A library to find clips later.** Search, filter by game, put tags on clips, and use **Keep** on the ones that the size limit must not remove.

![The viewer, with the trim of a Balatro clip around the moment an achievement was unlocked](docs/images/trim.en.webp)

**Trim and share.** Drag the two handles to the part you want and save it. **Copy file** copies the clip, so you can paste it into Discord.

![The viewer, with the tags of an ARC Raiders clip open](docs/images/tags.en.webp)

**Tags.** Laurel comes with 12, such as **Clutch**, **Funny** and **Fail**, and you can create your own.

## Download

**[Download the latest version of Laurel](https://github.com/GabriPires/laurel/releases/latest)**. The link always opens the newest stable version. On the [releases page](https://github.com/GabriPires/laurel/releases), the versions marked **Pre-release** are test versions: they come out first and may have bugs.

**Before you download:**

- You need Windows 10 (version 2004 or newer) or Windows 11, 64-bit.
- **The installer is not signed**, so Windows shows a warning before it opens. Step 3 below gets you past it.
- **Smart App Control may keep Laurel from opening.** If it is on in your Windows 11, read [Known limits](#known-limits) first.
- **Laurel was only tested on NVIDIA graphics cards.** If yours is AMD or Intel, [tell us how it runs](https://github.com/GabriPires/laurel/issues/new?template=3-amd-intel.yml).

**To install:**

1. Open the page of the [latest version](https://github.com/GabriPires/laurel/releases/latest).
2. Under **Assets**, download the file that ends in `_x64-setup.exe`.
3. Open it. If **Windows protected your PC** shows up, click **More info** and then **Run anyway**.
4. Follow the installer's steps. Laurel is installed only for your user. Windows asks for administrator permission only if your PC does not have the Microsoft Visual C++ Runtime, which Laurel needs to record.

To check the file before you open it, compare its SHA-256 with the one on the version's page. In PowerShell, in the folder you downloaded it to: `Get-FileHash .\Laurel_*_x64-setup.exe`

## How to use

1. **Open a game.** At the top of Laurel's window, **Waiting for a game** changes to **Recording**, with the name of the game.
2. **Press F8** to save a clip of the last 30 seconds, or **Shift+F8** to take a screenshot. A sound tells you it worked.
3. **Open Laurel** to see, trim and share your clips. They are also in the **Laurel** folder, inside your **Videos** folder.

When you close the window, Laurel keeps running in the tray, next to the clock. To close it for good, right-click its icon there and choose **Quit**.

You can change the hotkeys, the length of the clips, the video quality, the microphone and the folder in **Settings**. Clips and screenshots use up to 50 GB, and then Laurel removes the oldest ones that you did not mark with **Keep**; the limit is in **Settings > Storage**.

**To record whole games** (from version 1.1.0 on), choose **Whole session** in **Settings > Recording > What to record**. During the game, **F8** puts a marker in the recording instead of saving a clip. When the game closes, open the session in the library, click a marker and save that part as a clip. With the video settings Laurel comes with, a session takes about 8.4 GB per hour. One under 1 minute with no marker is not kept. Sessions have a limit of their own, also 50 GB: past it, the oldest ones are deleted for good, without going to the Recycle Bin, unless you marked them with **Keep**.

New versions show up in Laurel itself, and are installed only when you click **Install and restart**. To uninstall, use the list of installed apps in Windows: your clips stay.

The [usage guide](docs/guia-de-uso.md) explains all of it step by step, in Portuguese for now.

## Known limits

- **The installer is not signed.** Nothing in the file tells Windows who made it, and that is why the warning shows up. Download Laurel only from the [releases page](https://github.com/GabriPires/laurel/releases) of this repository.
- **Smart App Control may block Laurel.** The **Windows Security** app shows whether this protection of Windows 11 is on. When it is, it blocks unsigned programs that it does not know, and there is no way to allow only one program. If it blocks Laurel, Laurel will not work on that PC for now. Do not turn the protection off because of Laurel.
- **Only tested on NVIDIA.** Laurel was made to record on AMD and Intel cards too, but nobody has told us yet how it runs on them. [A report](https://github.com/GabriPires/laurel/issues/new?template=3-amd-intel.yml) helps even if everything went well.

## Privacy

Laurel has no account, no ads and no telemetry of its own. Your clips, your recorded games, your voice and your settings stay on your PC.

While it runs, Laurel asks GitHub whether there is a new version (Windows may then ask the companies that issued GitHub's certificates whether they are still valid) and, if the clips of Steam achievements are on, asks Valve how rare the achievements of your game are. You can turn both off. Microsoft Edge WebView2, the part of Windows that draws Laurel's window, also makes requests of its own to Microsoft, and Laurel has no option to turn those off. The [privacy page](PRIVACY.md) says who receives each request and what we know about what it carries.

## Help

- **Something went wrong:** see the [common problems](docs/guia-de-uso.md#problemas-comuns), in Portuguese, or fill in the [problem form](https://github.com/GabriPires/laurel/issues/new?template=1-problem.yml).
- **You have an idea:** use the [idea form](https://github.com/GabriPires/laurel/issues/new?template=2-idea.yml).
- **You found a security flaw:** do not open an issue. [Report it privately](SECURITY.md#security).
- **You want to help with code:** read [how to contribute](CONTRIBUTING.md) before you write it.

## Building

Laurel is written in Rust: the recording engine (`engine/`), on OBS Studio's libobs; the app (`app/`), with Tauri 2; and a small helper for the Steam achievements (`steam/`). It is built for Windows from Linux, in WSL 2. You need Rust, `clang`, `lld`, `llvm`, `make`, `gcc` and Python 3.

```bash
rustup target add x86_64-pc-windows-msvc
cargo install --locked cargo-xwin

# Laurel in a folder of its own, ready to run, and a zip of it
tools/package.sh

# The installer
cargo install tauri-cli --version "^2" --locked
tools/installer.sh

# While you change the code: build one part and run it, the engine first
tools/winrun.sh engine --obs -- <work-dir>
tools/winrun.sh app
```

The result goes to `%USERPROFILE%\laurel-dev`. The scripts download the official OBS Studio 32.1.2 and FFmpeg 7.1.1 releases and check their SHA-256; Laurel does not use an OBS Studio you have installed. The top of each script says what it does and which options it has.

## Licenses

Laurel is under the [GPL-2.0-or-later](LICENSE), except `steam/`, which is under the [MIT license](steam/LICENSE). Third-party software and assets are in [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md). The games in the images belong to their owners.

## Made with AI

The code and the texts of Laurel are written with AI coding agents (Claude Code), guided and tested by the owner of the project.

## Medal

The Medal desktop app is the reference for what Laurel does. Laurel has no code, images, sounds or data from Medal, does not change or unlock the Medal app, and does not use its servers. Laurel is an independent project, not affiliated with, endorsed by or sponsored by Medal B.V.
