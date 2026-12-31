# What is new

## 0.11.1

**Better**
- **Pages open more smoothly:** the first time a page was opened, the window could stop for up to 0.8 seconds. The app now uses the older of WebView2's two drawing engines, which was three to five times quicker at this in tests
- **Settings no longer freezes:** the pictures of the space themes are prepared in the background
- The moving space themes give the window less to do while a page opens
- **Full names in the tree:** on Disk space, the name column grows with the names, so folders deep inside others stay readable

## 0.11.0

**New**
- **What changed:** a new page that puts new programs, drivers, Windows updates and startup entries on one line of time, right under your temperatures and above your crashes. If the PC got worse on Tuesday, you see what was installed on Tuesday
- **It starts with a past:** Windows' own lists and logs often go back months, so the page isn't empty on the first day
- **Before and after:** click a change to compare up to 7 days before it with 7 days after: temperatures, quiet power, load, memory and crashes. Temperatures are compared at the same load, so a long evening of games doesn't make a change look guilty
- **Honest about doubt:** it says when too little was recorded, and when other changes came at the same time and could be the reason too
- Removed programs and startup entries are noticed by the app itself, because Windows doesn't write those down

**Better**
- Diagnostics names the program that stopped answering

**Fixed**
- **Packets left a file behind:** since 0.7, Windows wrote a log of up to 512 MB while the Packets page was reading, although its live mode is documented to write none. The log stayed on your own PC, but it can hold parts of your network traffic. Now nothing is written to the drive
- The app deletes that old log from its own folder. If you started the app with Windows, there can be another one: look for PktMon.etl in C:\Windows\System32. You can delete it unless you made it with Windows' Packet Monitor yourself

## 0.10.0

**New**
- **Assistant:** ask why your PC is slow or hot, and get an answer made from the app's own readings and health check
- **You choose who answers:** a free AI that runs on your PC through Ollama, or Claude or ChatGPT with your own key. Paid answers show what they cost
- **It only reads:** it can't change anything on your PC, and the page shows the exact text it gets
- **Military or civilian planes:** on OpenWorld you can show all planes, only civilian ones or only military ones. Military planes are red and bigger, and they get their own list
- **Planes have names:** the map says "Boeing 737-800" instead of a code, with the flight number and what is painted on the plane

**Fixed**
- **HP Omen lights:** the lights could go dark and stay dark. The app now sends colours the way HP's own program does, and knows both versions of the controller. This still needs a try on a real Omen
- **MSI, Asus and Jginyue lights:** when MSI Center or another program took the lights over, the app's colours were ignored without a word. Now the app takes the lights back when you pick something or press Test
- **The Lighting page warns** when another lighting program is running, and names it. The details you can copy say so too
- When a lighting controller or cooler screen refuses a message, the app shows the real reason
- A rare freeze or crash that could happen when the firewall page and another check asked Windows something at the same moment

## 0.9.1

**Better**
- **AI tokens** shows the real logos of Claude, Claude Code, Codex and ChatGPT, in the cards, the table of models and the list of chats. The bar has colours to match

## 0.9.0

**New**
- **AI tokens:** how many tokens Claude Code and Codex used on this PC, and what they would cost at API prices. By day, by model, and for today, 7 days, 30 days or all time
- **Counted by itself:** at the start of the app and every hour. Old sessions stay counted after Claude Code deletes them
- **Normal chats too:** ask Claude or ChatGPT for your data and save the ZIP file in Downloads. The app finds it and estimates the tokens of your chats

## 0.8.2

**New**
- **Snowfall theme**: dark, with falling snow and snow on the panels. Roll a snowball along a card and it grows, stack three and you have a snowman to carry around, or to throw

**Better**
- **Charts and small graphs** match the new bars: smooth glowing lines that get brighter towards now, and fills that fade out
- **A beating dot** in live charts shows the newest reading
- **Crypto prices, the bill and the traffic pipes** have the new colours too
- **The power bar** no longer shows a thin dark line between its colours on enlarged screens

## 0.8.1

**Better**
- **The power bar is one glowing tube:** the colours flow into each other, each part shows its percentage, and energy moves through it
- **Temperature dials** made of small lights that go from cool blue to red, where your warning is set
- **All other bars, rings and sliders** have richer colours, a bright end and a smooth start
- **Supply losses** are orange now, so they are easy to tell from the purple part next to them

## 0.8.0

**New**
- **Hacks and leaks:** companies whose data got out, how many accounts and what was in it, from Have I Been Pwned. Below that, security news from ten sites, sorted into leaks, ransomware, AI attacks, holes to patch, and scams and malware
- **The news loads by itself**, a few seconds after the start and then every hour, whatever page is open. You can turn that off in Settings, General

**Fixed**
- **AI news could take half a minute to open**, and started over if you left meanwhile. The page now opens at once and stories appear as each site answers

## 0.7.0

**New**
- **Packets:** what goes in and out of this PC, live. Filter by app, address, port, kind and size, look inside one, and save a file for Wireshark. Contents are thrown away unless you ask for them. Tried with a cable on Windows 11, not on Wi-Fi yet
- **Port check:** open ports on your own home devices, what answers there and what is worth a look. It refuses addresses on the internet
- **AI news:** the newest stories from ten sites, with search
- **Eight space themes** with a moving sky: Nebula, Galaxy, Black hole, Eclipse, Ringed planet, Northern lights, Light speed and Neon sunset. Three new scenes for cooler screens too
- **Check my lights:** each light blinks in turn, you say if you saw it, and the app helps with the ones that stay dark. This replaces the note about holding the LED button, which doesn't work on every PC
- **Bluetooth light boxes** of a few common kinds. Not tried on real ones yet
- **Many more cooler screens**, found by themselves: more Corsair, Lian Li and Thermalright, and now NZXT Kraken without NZXT CAM, DeepCool, Thermaltake, LovingCool and small USB case screens. Not tried on real ones yet
- **Diagnostics:** blue screens in plain words, checks of updates, memory, monitor and cable speed, and a test that shows where your connection breaks
- **A soft chime when a limit is passed:** heat, load, memory, power or drive space. It also rings in a game or with the window closed to the tray. Turn it off in Settings, Warnings
- Rules for using the network tools fairly in the README, and a security page

**Better**
- The sky drifts with your mouse and rushes forward when you change page, panes rise as you scroll, and the list of sections fades at its ends
- Moving scenes no longer rebuild their drawing surface for every picture

**Fixed**
- **False alarms that the firewall or antivirus is off**, for example while Windows starts or after removing another antivirus
- **Lights could ignore the app** after another program had used their controller. Turning them on or changing them now sends everything again

## 0.6.0

**New**
- **Bill:** what your PC's electricity costs per month, quarter and year, how long it was on, a forecast, and a table you can open in Excel
- **Programs:** everything that runs, what it uses, and buttons to close it or force it to close. What Windows needs can't be closed
- **Cooler screen:** 12 moving designs with your temperatures, or your own with pictures, GIFs, numbers, rings and graphs. For Corsair, Lian Li, some Thermalright and NZXT coolers, or a small second monitor. Not tried on a real cooler yet
- **Crypto:** prices and logos of every coin on CoinGecko, graphs from a day to a year, search, a converter and stars for your own coins
- **Lights on MSI and Asus boards, Lenovo Legion and HP Omen PCs**, and on many more Gigabyte boards. Not tried on real ones yet
- **OpenRGB with one button**, for older boards, graphics cards, memory and other brands
- **Mark all as fine** on the Security page

**Better**
- Programs, Traffic and World map show each program's own icon
- Tabs and buttons grow a little as you point at them, and pages slide in from the side you came from

**Fixed**
- **Installed in Program Files, the app stopped with a message from Microsoft Edge** that it can't write to its folder

## 0.5.1

**Fixed**
- **The CPU temperature could stay missing** when a hidden Core Temp got stuck. The app now closes the stuck one and starts it again
- When Core Temp can't start, its error message is shown instead of hidden

## 0.5.0

**New**
- **Tabs and window buttons on the right**, if you prefer them there. Choose in Settings, Appearance
- **A Test button for each light**, so you can see which one the app reaches. It blinks white for six seconds
- A clear note on the Lighting page: if your lights don't change, hold the LED button on the case for 5 seconds
- **A switch for ASRock boards when fans stay dark**, and lighting details you can copy into a report. ASRock is still experimental: on the one real board tried so far, the lights didn't react yet
- A glass outline that glides along the tabs as you move over them

**Better**
- **Brightness rises gently**, over about two and a half seconds, instead of jumping. A sudden jump to full brightness can be hard on a weak power supply. Flashing effects still change at once
- The world map needs about half the processor time or less, and Lighting far less with a steady colour

**Fixed**
- A single light, like the one on the motherboard, stays steady instead of flashing when the fans spin

## 0.4.0

**New**
- The app speaks **English, Polish and Russian**. Choose in Settings, General. Reports come out in the same language
- **Devices scans by itself** when you open the page, and again every two minutes while it stays open. You can turn that off in Settings, General
- The app looks for updates every few hours, not only when its window opens

**Better**
- Charts redraw only when there is something new, which is a quarter to half less work on Power and Traffic
- A device counts as new for a whole day, and one missed answer no longer marks a sleeping phone as gone
- Charts keep their lines after the app was restarted, instead of showing single dots
- Numbers and dates on the pages are written the way your language writes them

**Fixed**
- The coloured power bar on Overview and Power has its full height again

## 0.3.0

- A new setup window that shows what the app can do
- Lighting on newer ASRock boards (Polychrome RGB over USB). It is new and hasn't been tried on a real board yet
- A new project page with pictures and a tour

## 0.2.0

- An Update button: the app finds new versions, checks and installs them
- AMD and Intel graphics cards, and power on more AMD processors
- Memory modules show their real maker, type and model

## 0.1.0

- The first version: hardware, power, network, security, disk space and lights in one app
