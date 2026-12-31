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

<p align="center"><img src="docs/pictures/current.svg" alt="" width="100%"></p>

## What is new in 0.11

- **What changed:** new programs, drivers, Windows updates and startup entries on one line of time, together with your temperatures and crashes. If the PC got worse on Tuesday, you see what was installed on Tuesday.
- **Before and after:** click any change to compare the days before it with the days after. Temperatures are compared at the same load, so playing more doesn't count as getting hotter.
- **Packets keeps nothing on your drive.** Earlier versions could leave a log called `PktMon.etl` behind; the [changelog](CHANGELOG.md) says where to look.

### And from 0.10

- **Assistant:** ask why your PC is slow or hot, and get an answer made from the app's own readings. A free AI on your PC can answer, or Claude or ChatGPT with your own key.
- **Planes by name, and a military filter:** OpenWorld shows which plane it is instead of a code, and can show only military or only civilian ones.
- **HP Omen lights:** a fix for lights that went dark and stayed dark. It hasn't been tried on a real Omen yet.
- **MSI and Asus lights:** the app takes them back after another lighting program took them over, and warns you when one is running.

### And from 0.9

- **AI tokens:** see how many tokens Claude Code and Codex used on this PC and what they would cost at API prices, by day and by model. It counts by itself, and nothing leaves your PC.
- **Your normal chats too:** save the data file from Claude or ChatGPT in Downloads, and the app finds it and estimates the rest.

### And from 0.8

- **Snowfall, a theme you can play with:** roll a snowball along a card and it grows. Stack three and you get a snowman to carry around.
- **Hacks and leaks:** companies that were hacked and what got out, plus news about ransomware, AI attacks, scams and holes to patch.
- **News without waiting:** it loads after the start and every hour, so both news pages are ready when you open them.
- **New bars and dials:** the power bar is one glowing tube, and temperatures are dials of small lights. Charts glow to match, with a beating dot at the newest reading.

<p align="center"><img src="docs/pictures/pulse.svg" alt="Moving gauges in the style of the app: a glowing power bar, dials of small lights and a running graph, with sample readings" width="100%"></p>

### And from 0.7

- **Packets:** see what goes in and out of your PC, live, with filters by app, address, port and kind. Save it and open it in Wireshark.
- **Port check:** which ports your own devices leave open at home, what answers there, and what is worth closing.
- **AI news:** the newest stories from ten well-known sites.
- **Eight space themes** with a moving sky behind the glass: a nebula, a galaxy, a black hole, an eclipse and more.
- **Check my lights:** each light blinks in turn, and the app helps with the ones that stay dark. Some Bluetooth light boxes work too.
- **Many more cooler screens**, found by themselves.
- **Diagnostics** explains blue screens and finds out where your connection breaks.
- **A soft chime** when a temperature, load or drive passes your limit, even in a game.
- **Fewer false alarms** about the firewall and antivirus.

![The Traffic page in the Nebula theme, with clouds of gas behind the panels](docs/pictures/space.jpg)

> [!IMPORTANT]
> Packets and Port check are for **your own PC and your own home network**. Please read [Using the network tools fairly](#using-the-network-tools-fairly) first.

**The 12 designs for a cooler's screen**, moving as they do in the app, here with sample readings:

<p align="center"><picture><source media="(prefers-reduced-motion: reduce)" srcset="docs/pictures/designs-still.webp"><img src="docs/pictures/designs.webp" alt="Twelve moving designs: Reactor core, Event horizon, Tesla coil, Mercury, Deep space, Neon tunnel, Northern lights, Neon sunset, Lava lamp, Light speed, Silk and Cockpit" width="100%"></picture></p>

![The crypto page with the price of Bitcoin over a week](docs/pictures/crypto.jpg)

Everything that changed, version by version, is in the [changelog](CHANGELOG.md).

<p align="center"><img src="docs/pictures/current.svg" alt="" width="100%"></p>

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

Not sure what the app can reach? Press **Check my lights**. Each light blinks white in turn, and if one stays dark the app shows what helps: a sync button on the remote, a cable that was never plugged in, or Bluetooth.

![The lighting page with a drawing of the lights and the check](docs/pictures/lighting.jpg)

### Watch the world

**OpenWorld** puts aircraft, ships, weather, earthquakes and satellite pictures on one map. Every layer is off until you turn it on.

![The world map with recent earthquakes, storms and fires](docs/pictures/world.jpg)

### And the rest

| Section | What you get |
|---|---|
| **Assistant** | Answers questions about your PC from its readings, on your PC or with your own Claude or ChatGPT key |
| **Devices** | What is on your home network, scanned when you open the page |
| **Traffic** | Which app uses the connection, and how much each day |
| **Packets** | What goes in and out of this PC, with filters, details and a file for Wireshark |
| **Port check** | Open ports on your own home devices, and what they mean |
| **World map** | Where your PC connects to |
| **Programs** | What runs right now, how much it uses, and buttons to close it |
| **Bill** | The cost of your PC by month, quarter and year, also as a table for Excel |
| **Cooler screen** | 12 moving designs, your own pictures and readings, on a cooler with a screen |
| **Crypto** | Prices, graphs and a list of your coins |
| **AI news** | New stories from ten sites, with search. Clicking one opens the site |
| **AI tokens** | Tokens and cost of Claude Code and Codex over all time, and an estimate for your Claude and ChatGPT chats |
| **Hacks and leaks** | Confirmed leaks with the number of accounts, and security news from ten sites, sorted by kind |
| **Security** | Unusual programs, startup items and firewall rules, each with the reason it was flagged |
| **Diagnostics** | A health check of heat, drives, crashes, updates and speed, blue screens explained, and a connection test |
| **What changed** | Programs, drivers, updates, startup entries and crashes on one line of time, with a before and after for each change |
| **Test bench** | Tests for the keyboard, mouse, screen and sound |
| **Reports** | What you choose, as PDF, CSV, text or JSON |

The app speaks English, Polish and Russian. The setup window is in English. There are 17 themes, and you can make your own.

![The overview in English, Polish and Russian](docs/pictures/languages.jpg)

<p align="center"><img src="docs/pictures/skins.svg" alt="The same window changing through seven of the themes: Aurora, Nebula, Ember, Black hole, Reef, Northern lights and Neon" width="100%"></p>

![Eight space themes and eight calm ones](docs/pictures/themes.jpg)

The tabs and window buttons can also be on the right.

![Settings with the tabs and window buttons on the right](docs/pictures/right-side.jpg)

<p align="center"><img src="docs/pictures/current.svg" alt="" width="100%"></p>

## Using the network tools fairly

**Packets** and **Port check** do a small part of what Wireshark and Nmap do. Such tools are normal for looking after your own things. Used on someone else's, they can break the law or the rules of a workplace, school or internet provider, and that differs by country.

**Use them only on a PC and a network that are yours, or where the owner said yes.** At work, at school or as a guest, ask first. If other people use the PC, tell them before you read its traffic. What you do with these tools is your responsibility.

| | Packets | Port check |
|---|---|---|
| **When it runs** | After you press Start. It stops when you leave the page | After you press Check and confirm |
| **What it reaches** | What passes through this PC's own network adapters | Devices on the home network this PC is connected to. Addresses on the internet are refused |
| **What it does** | Reads. It can't change, block or send packets | Knocks on ports and reads what a service says about itself. It tries no passwords and uses no security holes |
| **What it keeps** | Who talks to whom and how much, in memory only: the newest 30,000 packets | The last result, in memory only |

- **Contents are off.** Normally the app throws away what is inside a packet. You can turn on **Keep contents too**, after a warning, because unencrypted traffic can hold private things, even passwords. Encrypted traffic stays unreadable: the app doesn't decrypt anything.
- **Saved files are private.** A file for Wireshark goes to your Downloads folder and nowhere else. It holds addresses, and contents if you kept them. Look at it before you share it.
- **A port check can be noticed.** Some routers and antivirus programs report it, and a fragile device can get confused. The app never asks printers for a web page, because some would print the question.
- **The results are hints.** An open port isn't a danger by itself, and the kind of device is a guess.

There is no hidden mode, and please don't ask for one. Found a security problem in the app itself? See [SECURITY.md](SECURITY.md).

## Installing

1. Run the installer. If Windows warns you, see the note at the top.
2. The installer offers to set up **Core Temp**, the free program by Arthur Liberman that reads the CPU temperature. Its licence doesn't allow copies inside other installers, so Windows downloads it from [alcpu.com](https://www.alcpu.com/CoreTemp/). The app then runs it out of sight. If you say no, everything except the CPU temperature and some power figures still works.
3. The app needs administrator rights to read data per app, so Windows asks each time you open it.

**Updates:** when there is a new version, an **Update** button appears in the app's sidebar. It downloads the new installer from this page, checks its SHA-256 and opens the app again. Your settings and history stay. Version 0.1.0 doesn't have the button yet, so update that one by hand once.

Your readings and settings are in a `data` folder beside the program. The uninstaller leaves that folder, so delete it yourself if you want it gone.

## What works on which PC

- Made for and tested on one Windows 11 PC. Other PCs may show less. Tell me in [Issues](https://github.com/kanskiiii/Toolset/issues).
- **Graphics cards:** NVIDIA, AMD and Intel. Power is read on NVIDIA and AMD cards. AMD and Intel support is new and hasn't been tried on real cards yet.
- **Lights:** tried on one Gigabyte board, where they work. By their makers' lighting controllers the app also reaches other Gigabyte boards, MSI, Asus, newer ASRock boards, and Lenovo Legion and HP Omen PCs. None of those has been confirmed on a real PC yet, and on the one ASRock board tried, the lights didn't react. On one HP Omen they went dark, which 0.10 should fix. Older boards, graphics cards, memory and other brands go through Windows Dynamic Lighting or [OpenRGB](https://openrgb.org), which the app can set up for you.
- **Cooler screens:** Corsair, NZXT, DeepCool, Lian Li, Thermalright, Thermaltake and LovingCool over USB, small USB screens for inside the case, and any small screen that Windows sees as a monitor. The app lists which models. None has been tried on a real cooler yet, so please tell me how it goes.
- **Bluetooth light boxes:** a few common kinds. Not tried on real ones yet. A box that only listens to its own radio or infrared remote can't be reached by a PC. Often a sync button on that remote hands the lights to the motherboard.
- **Packets:** tried with a network cable on Windows 11. Wi-Fi and Windows 10 are untested.
- **Not available:** fan speeds, and motherboard and drive power. Windows offers no reading for them without a kernel driver, or at all.

## What the numbers mean

- **Measured:** CPU power comes from the processor's energy counters, GPU power from the NVIDIA or AMD driver, and wall power from a Shelly plug if you connect one.
- **Estimated:** whole PC = (CPU + GPU + an allowance for other parts) / power supply efficiency. You can change both in Settings.
- **Data per app** on the Traffic page counts sizes and addresses, never contents, and only while the app is open.
- **Places on the map** are estimates for a network. An address that isn't in the file stays unknown.
- **AI tokens** come from the session files of Claude Code and Codex on this PC. The app keeps only the numbers, the model and the day, never what you wrote. It also looks through the ZIP files in Downloads for a chat file from Claude or ChatGPT. Those have no token counts, so chats are estimated from their length.
- **AI cost** is what the same tokens would cost at the public API prices of December 31, 2026. With a subscription you pay its fixed price instead. Fast mode in Codex and web searches are not added.
- **Alerts** say what looked unusual and why. They don't replace an antivirus.
- **Firewall:** nothing changes without a confirmation, and only rules made in the app can be deleted there.

## What is sent

Nothing about you or your PC is uploaded. The app does two things on the internet by itself, and you can turn off each in Settings, General:

- **Updates:** when its window opens, and every few hours after that, it asks github.com for the newest version number.
- **News:** after the start and every hour it asks the sites of the two news pages, listed below, for their newest headlines.

The rest happens only when you open a page or ask for it:

- **Devices:** a request to each address on your home network, and name lookups through your DNS server. This runs when you open the page and every two minutes while it stays open. In Settings, General you can turn that off, so it runs only when you press Scan. Do that on a network that isn't yours.
- **Packets:** nothing is sent. Names come from what your PC looked up anyway.
- **Port check**, when you confirm it: connections to the home devices you picked, and a ping to each.
- **Connection test** in Diagnostics, when you press it: 25 pings each to your router, Cloudflare (1.1.1.1) and Google (8.8.8.8), and a name lookup for www.microsoft.com, www.wikipedia.org, github.com, www.cloudflare.com and store.steampowered.com.
- **AI news**, by itself every hour and every five minutes while its page is open: TechCrunch, The Verge, Ars Technica, The Decoder, MIT Technology Review, OpenAI, Google, Google DeepMind, Hugging Face and Hacker News.
- **Hacks and leaks**, just as often: BleepingComputer, The Hacker News, Krebs on Security, SecurityWeek, Dark Reading, The Record, DataBreaches, The Register, Help Net Security, CyberScoop and Have I Been Pwned.
- All of these see your IP address and nothing else. Stories open in your browser.
- **Smart plug:** a request to the address you enter.
- **Location data:** a download of about 65 MB from download.db-ip.com. Your connections are never sent.
- **Threat list:** a small download from www.spamhaus.org.
- **OpenWorld**, for a layer you turn on, while its page is open: OpenSky Network, Digitraffic, Open-Meteo, RainViewer, USGS and NASA. For the names of planes it downloads a list of about 9 MB from github.com when you turn on Aircraft, and again after 30 days. They see your IP address, and NASA and RainViewer see which part of the map you look at. With **Countries and networks** on, the country you click goes to the World Bank, RIPE NCC and PeeringDB. An address or network number you type into the search goes to RIPE NCC.
- **Crypto**, while its page is open: CoinGecko. It sees your IP address, your currency and which coins you look at.
- **Assistant**, when you ask it something: with the AI on your PC, nothing is sent. With your own key, your question, the conversation and the readings go to Anthropic or OpenAI, whichever you picked. The readings hold your parts, the busiest programs, the health check and Windows' error counts, but no files, websites, addresses or your name. The page shows the exact text. Saving a key sends it to its maker once to check it. It is kept in Windows' own store for passwords (Credential Manager), and you can remove it on the page.
- **Ollama** and its AI model, if you agree to get them: winget downloads the program from its authors, and Ollama downloads the model from ollama.com.
- **OpenRGB**, if you agree to set it up: winget downloads it from its authors.
- **The installer** contacts winget and alcpu.com if you agree to Core Temp. Core Temp may look for its own updates.

The screen of an NZXT Kraken gets its picture from an address that only your own PC can open, and only while you have it turned on.

Reports and packet files are saved only when you press a button. They can hold your computer's name, addresses and programs, so read one before you share it.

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

[MIT](LICENSE): free to use, change and share. It comes as it is, without any warranty, and the author isn't liable for damage from using it. The licence has the exact words.

This is a hobby project. It isn't connected to or endorsed by any company or project named here, and their names and logos belong to them. That includes Anthropic, OpenAI, Wireshark, Nmap, Microsoft, the makers of the hardware and the news sites. Prices and news come from others and can be wrong or late. **Nothing in the app is financial advice.**

The licences of everything it is built from are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). Names of planes, and which are military, come from the [Mictronics aircraft database](https://github.com/Mictronics/aircraft-database) (ODC-By 1.0), as packed by [tar1090-db](https://github.com/wiedehopf/tar1090-db). The list of confirmed leaks comes from [Have I Been Pwned](https://haveibeenpwned.com) under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The shapes of the Claude and OpenAI logos come from [Lobe Icons](https://github.com/lobehub/lobe-icons). Location data comes from [DB-IP](https://db-ip.com) and is downloaded only if you ask for it. How lighting controllers and cooler screens want to be spoken to was learned from the [OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB), [liquidctl](https://github.com/liquidctl/liquidctl), [OpenLinkHub](https://github.com/jurkovic-nikola/OpenLinkHub), lian-li-linux and thermalright-lcd-control projects. Thank you. Core Temp belongs to its author and isn't part of this project.
