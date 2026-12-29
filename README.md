# Ultimate Toolset

A free Windows 11 app that shows what your PC is doing: hardware, power, network, security, disk space and lights. Everything stays on your PC. There is no account and no tracking.

**[Download the installer](https://github.com/kanskiiii/Toolset/releases/latest/download/Ultimate-Toolset-setup.exe)** or see [all versions](https://github.com/kanskiiii/Toolset/releases).

![A drive drawn as a 3D city, where bigger folders are bigger buildings](docs/pictures/city.jpg)

## What it does

| Section | What you get |
|---|---|
| Overview, Hardware, Power | Live temperatures, load, clocks and an estimate of what the PC draws and costs |
| Devices, Traffic, World map | What is on your home network, which app uses the connection, and where it connects to |
| Security | Unusual programs, startup items and firewall rules, each with the reason it was flagged |
| Disk space | What fills a drive, as blocks, a 3D city, a tree or a list. It can only look, never delete |
| Lighting | Colours and moving effects for the lights inside the PC |
| OpenWorld | Aircraft, ships, weather, earthquakes and satellite pictures on a map |
| Diagnostics, Test bench, Reports | A health check, tests for keyboard, mouse, screen and sound, and reports as PDF, CSV, text or JSON |

There are eight themes, and you can make your own.

![Eight themes and one of your own](docs/pictures/themes.jpg)
![The lighting page with a spinning effect](docs/pictures/lighting.jpg)

## Installing

1. Run the installer. It isn't signed, because a certificate costs money, so Windows may say it doesn't know the publisher. Each release lists the file's SHA-256, so you can check your download.
2. The installer offers to set up **Core Temp**, the free program by Arthur Liberman that reads the CPU temperature. Its licence doesn't allow copies inside other installers, so Windows downloads it from [alcpu.com](https://www.alcpu.com/CoreTemp/). The app then runs it out of sight. If you say no, everything except the CPU temperature and some power figures still works.
3. The app needs administrator rights to read data per app, so Windows asks each time you open it.

**Updates:** when there is a new version, an **Update** button appears in the app's sidebar. It downloads the new installer from this page, checks its SHA-256 and opens the app again. Your settings and history stay. Version 0.1.0 doesn't have the button yet, so update that one by hand once.

Your readings and settings are in a `data` folder beside the program. The uninstaller leaves that folder, so delete it yourself if you want it gone.

## What works on which PC

- Made for and tested on one Windows 11 PC. Other PCs may show less. Tell me in [Issues](https://github.com/kanskiiii/Toolset/issues).
- **Graphics cards:** NVIDIA, AMD and Intel. Power is read on NVIDIA and AMD cards. AMD and Intel support is new and hasn't been tried on real cards yet.
- **Lights:** Gigabyte boards with an ITE lighting controller are reached directly. Other brands go through Windows Dynamic Lighting or [OpenRGB](https://openrgb.org), which hasn't been tried on real hardware yet.
- **Not available:** fan speeds, and motherboard and drive power. Windows offers no reading for them without a kernel driver, or at all.

## What the numbers mean

- **Measured:** CPU power comes from the processor's energy counters, GPU power from the NVIDIA or AMD driver, and wall power from a Shelly plug if you connect one.
- **Estimated:** whole PC = (CPU + GPU + an allowance for other parts) / power supply efficiency. You can change both in Settings.
- **Data per app** counts sizes and addresses, never contents, and only while the app is open.
- **Places on the map** are estimates for a network. An address that isn't in the file stays unknown.
- **Alerts** say what looked unusual and why. They don't replace an antivirus.
- **Firewall:** nothing changes without a confirmation, and only rules made in the app can be deleted there.

## What is sent

Nothing about you or your PC is uploaded. The app makes one request by itself: when its window opens, it asks github.com for the newest version number. You can turn that off in Settings, General. The rest happens only when you ask for it:

- **Scan:** a request to each address on your home network, and name lookups through your DNS server.
- **Smart plug:** a request to the address you enter.
- **Location data:** a download of about 65 MB from download.db-ip.com. Your connections are never sent.
- **Threat list:** a small download from www.spamhaus.org.
- **OpenWorld**, for a layer you turn on, while its page is open: OpenSky Network, Digitraffic, Open-Meteo, RainViewer, USGS and NASA. They see your IP address, and NASA and RainViewer see which part of the map you look at. With **Countries and networks** on, the country you click goes to the World Bank, RIPE NCC and PeeringDB. An address or network number you type into the search goes to RIPE NCC.
- **The installer** contacts winget and alcpu.com if you agree to Core Temp. Core Temp may look for its own updates.

Reports are saved only when you press a button. They can hold your computer's name, addresses and programs, so read one before you share it.

## Good to know

- If a lighting effect needs the app to keep moving, closing the window leaves it as an icon near the clock. The switch for this is on the Lighting page.
- **Start with Windows** (Settings, General; off at first) adds a task that starts the app at sign-in with administrator rights and without a window. The uninstaller removes it.

## Building it yourself

You need [Rust](https://rustup.rs), [Node.js](https://nodejs.org) and the Visual Studio C++ build tools.

```bash
npm ci
npx tauri dev                    # run while developing, without administrator rights
npx tauri build                  # program and installer
cd src-tauri && cargo test       # tests
```

A tag such as `v0.2.0` makes GitHub test the code, build the installer, try it, and publish it as a release. After changing a dependency, run `node scripts/notices.mjs`.

The Rust code in `src-tauri/src` reads the PC, and the React code in `src` draws the interface.

## Licence

[MIT](LICENSE). The licences of everything it is built from are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). Location data comes from [DB-IP](https://db-ip.com) and is downloaded only if you ask for it. Core Temp belongs to its author and isn't part of this project.
