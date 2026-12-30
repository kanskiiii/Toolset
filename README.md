<p align="center"><picture><source media="(prefers-reduced-motion: reduce)" srcset="docs/pictures/hero-still.webp"><img src="docs/pictures/hero.webp" alt="Ultimate Toolset: the tools of the app spiral into a black hole. Many small tools, one app." width="100%"></picture></p>

<p align="center"><a href="https://github.com/kanskiiii/Toolset/releases/latest/download/Ultimate-Toolset-setup.exe"><img src="docs/pictures/download.svg" alt="Download for Windows" width="460"></a></p>
<p align="center">Windows 11. English, Polski, Русский. <a href="https://github.com/kanskiiii/Toolset/releases">All versions</a></p>

> [!NOTE]
> **Windows may warn you about the installer.** It isn't signed, because a certificate costs money, so SmartScreen or Defender can be wary of it, and an early version was once removed on a friend's PC. You don't have to take my word that it's fine:
> - All the code is on this page, and GitHub builds the installer from it, not my PC.
> - Each release lists the file's SHA-256, so you can check that you got the same file.
>
> If SmartScreen appears, **More info** shows **Run anyway**. If Defender names a threat, leave Defender on and tell me the name in [Issues](https://github.com/kanskiiii/Toolset/issues), so I can sort it out with Microsoft.

## See what your PC is really doing

Ultimate Toolset puts what usually takes many small programs into one: temperatures, power, your network, security, disk space and lights. There is no account, no tracking and no advertising.

<p align="center"><img src="docs/pictures/tour.svg" alt="Pages of the app sliding past: overview, disk city, crypto, lighting, cooler screen, world map and hardware" width="100%"></p>

## What is new in 0.6

- **Bill:** what your PC's electricity costs per month, quarter and year, and how long you used it.
- **Programs:** everything that runs, with buttons to close it or force it to close.
- **Cooler screen:** moving designs with your temperatures for coolers with a screen, or make your own.
- **Crypto:** prices of every coin on CoinGecko, with graphs and your own list.
- **Lights on many more PCs:** MSI, Asus, Lenovo Legion and HP Omen, and OpenRGB set up with one button for the rest.
- **It opens from Program Files too.** Installed there, it stopped with a message from Microsoft Edge.

**The 12 designs for a cooler's screen**, moving as they do in the app, here with sample readings:

<p align="center"><picture><source media="(prefers-reduced-motion: reduce)" srcset="docs/pictures/designs-still.webp"><img src="docs/pictures/designs.webp" alt="Twelve moving designs: Reactor core, Event horizon, Tesla coil, Mercury, Deep space, Neon tunnel, Northern lights, Neon sunset, Lava lamp, Light speed, Silk and Cockpit" width="100%"></picture></p>

![The crypto page with the price of Bitcoin over a week](docs/pictures/crypto.jpg)

Everything that changed, version by version, is in the [changelog](CHANGELOG.md).

## A quick tour

### Know your hardware

![The overview: power, temperatures, load and drives at a glance](docs/pictures/overview.jpg)

Live temperatures, load, clocks and memory, with the real name and model of each part. **Power** estimates what the whole PC draws and, once you enter your price, what it costs.

![The hardware page with each part of the PC](docs/pictures/hardware.jpg)

### See what fills your drives

**Disk space** scans a drive and shows it as blocks, a tree, a list or a 3D city, where bigger folders are bigger buildings. It can only look, never delete.

![A drive drawn as a 3D city](docs/pictures/city.jpg)

### Light it up

**Lighting** gives the lights inside your PC colours and moving effects. They can start with Windows and keep going when the window is closed.

If your lights don't change, hold the LED button on your case for 5 seconds. On many cases that hands the fans over to the motherboard, as long as the fan hub has a cable to its 3-pin lighting header.

![The lighting page with a spinning effect, and a green note about the LED button on the case](docs/pictures/lighting.jpg)

### Watch the world

**OpenWorld** puts aircraft, ships, weather, earthquakes and satellite pictures on one map. Every layer is off until you turn it on.

![The world map with recent earthquakes, storms and fires](docs/pictures/world.jpg)

### And the rest

| Section | What you get |
|---|---|
| **Devices** | What is on your home network, scanned when you open the page |
| **Traffic** | Which app uses the connection, and how much each day |
| **World map** | Where your PC connects to |
| **Programs** | What runs right now, how much it uses, and buttons to close it |
| **Bill** | The cost of your PC by month, quarter and year, also as a table for Excel |
| **Cooler screen** | 12 moving designs, your own pictures and readings, on a cooler with a screen |
| **Crypto** | Prices, graphs and a list of your coins |
| **Security** | Unusual programs, startup items and firewall rules, each with the reason it was flagged |
| **Diagnostics** | A health check of heat, drives, crashes and updates |
| **Test bench** | Tests for the keyboard, mouse, screen and sound |
| **Reports** | What you choose, as PDF, CSV, text or JSON |

The app speaks English, Polish and Russian. The setup window is in English. There are eight themes, and you can make your own.

![The overview in English, Polish and Russian](docs/pictures/languages.jpg)

![Eight themes and one of your own](docs/pictures/themes.jpg)

The tabs and window buttons can also be on the right.

![Settings with the tabs and window buttons on the right](docs/pictures/right-side.jpg)

## Installing

1. Run the installer. If Windows warns you, see the note at the top.
2. The installer offers to set up **Core Temp**, the free program by Arthur Liberman that reads the CPU temperature. Its licence doesn't allow copies inside other installers, so Windows downloads it from [alcpu.com](https://www.alcpu.com/CoreTemp/). The app then runs it out of sight. If you say no, everything except the CPU temperature and some power figures still works.
3. The app needs administrator rights to read data per app, so Windows asks each time you open it.

**Updates:** when there is a new version, an **Update** button appears in the app's sidebar. It downloads the new installer from this page, checks its SHA-256 and opens the app again. Your settings and history stay. Version 0.1.0 doesn't have the button yet, so update that one by hand once.

Your readings and settings are in a `data` folder beside the program. The uninstaller leaves that folder, so delete it yourself if you want it gone.

## What works on which PC

- Made for and tested on one Windows 11 PC. Other PCs may show less. Tell me in [Issues](https://github.com/kanskiiii/Toolset/issues).
- **Graphics cards:** NVIDIA, AMD and Intel. Power is read on NVIDIA and AMD cards. AMD and Intel support is new and hasn't been tried on real cards yet.
- **Lights:** tried on one Gigabyte board, where they work. By their makers' lighting controllers the app also reaches other Gigabyte boards, MSI, Asus, newer ASRock boards, and Lenovo Legion and HP Omen PCs. None of those has been confirmed on a real PC yet, and on the one ASRock board tried, the lights didn't react. Older boards, graphics cards, memory and other brands go through Windows Dynamic Lighting or [OpenRGB](https://openrgb.org), which the app can set up for you.
- **Cooler screens:** Corsair, Lian Li and some Thermalright screens over USB, NZXT Kraken through NZXT CAM, and any small screen that Windows sees as a monitor. None has been tried on a real cooler yet, so please tell me how it goes.
- **Not available:** fan speeds, and motherboard and drive power. Windows offers no reading for them without a kernel driver, or at all.

## What the numbers mean

- **Measured:** CPU power comes from the processor's energy counters, GPU power from the NVIDIA or AMD driver, and wall power from a Shelly plug if you connect one.
- **Estimated:** whole PC = (CPU + GPU + an allowance for other parts) / power supply efficiency. You can change both in Settings.
- **Data per app** counts sizes and addresses, never contents, and only while the app is open.
- **Places on the map** are estimates for a network. An address that isn't in the file stays unknown.
- **Alerts** say what looked unusual and why. They don't replace an antivirus.
- **Firewall:** nothing changes without a confirmation, and only rules made in the app can be deleted there.

## What is sent

Nothing about you or your PC is uploaded. The app makes one request to the internet by itself: when its window opens, and every few hours after that, it asks github.com for the newest version number. You can turn that off in Settings, General. The rest happens only when you open a page or ask for it:

- **Devices:** a request to each address on your home network, and name lookups through your DNS server. This runs when you open the page and every two minutes while it stays open. In Settings, General you can turn that off, so it runs only when you press Scan. Do that on a network that isn't yours.
- **Smart plug:** a request to the address you enter.
- **Location data:** a download of about 65 MB from download.db-ip.com. Your connections are never sent.
- **Threat list:** a small download from www.spamhaus.org.
- **OpenWorld**, for a layer you turn on, while its page is open: OpenSky Network, Digitraffic, Open-Meteo, RainViewer, USGS and NASA. They see your IP address, and NASA and RainViewer see which part of the map you look at. With **Countries and networks** on, the country you click goes to the World Bank, RIPE NCC and PeeringDB. An address or network number you type into the search goes to RIPE NCC.
- **Crypto**, while its page is open: CoinGecko. It sees your IP address, your currency and which coins you look at.
- **OpenRGB**, if you agree to set it up: winget downloads it from its authors.
- **The installer** contacts winget and alcpu.com if you agree to Core Temp. Core Temp may look for its own updates.

The screen of an NZXT Kraken gets its picture from an address that only your own PC can open, and only while you have it turned on.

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

[MIT](LICENSE). The licences of everything it is built from are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). Location data comes from [DB-IP](https://db-ip.com) and is downloaded only if you ask for it. How lighting controllers and cooler screens want to be spoken to was learned from the [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), [liquidctl](https://github.com/liquidctl/liquidctl), [OpenLinkHub](https://github.com/jurkovic-nikola/OpenLinkHub), lian-li-linux and thermalright-lcd-control projects. Thank you. Core Temp belongs to its author and isn't part of this project.
