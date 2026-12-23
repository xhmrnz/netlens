<div align="center">

<img src="assets/icon.png" width="88" alt="Pingcardia logo">

# Pingcardia

**See beyond the ping, and know exactly where your connection falters.**

A lightweight native network monitor for Windows, written in Rust.

[![Download](https://img.shields.io/github/v/release/xhmrnz/pingcardia?label=download&color=2ea043)](https://github.com/xhmrnz/pingcardia/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/Rust-2024_edition-orange.svg)
![Windows](https://img.shields.io/badge/Windows-10_%7C_11-0078d4.svg)

**English** · [Bahasa Indonesia](README.id.md)

<sub>Formerly NetLens. <a href="#coming-from-netlens">What changes for you</a></sub>

</div>

![Pingcardia showing packet loss that starts at the ISP](docs/overview.png)

<sub>Demo mode with made-up data.</sub>

Most ping tools give you numbers and leave the diagnosis to you. Pingcardia measures every router between you and a
target, once per second, and turns the result into an answer: **is there a problem, where is it, when did it happen,
and what can you do about it.**

## Highlights

- **Pinpoint.** Names the part of the path that is failing: your PC, the local network, the ISP, the internet, or the target.
- **Honest.** Routers that merely limit their ping replies are marked "Safe to ignore", never blamed.
- **Panoramic.** Watch many targets at once, by ping or TCP port, over IPv4 or IPv6.
- **Rewind.** Go back up to 30 days. Drag, zoom, or click any outage to jump straight to that moment.
- **Throughput.** Test your download and upload speed, and see how much latency suffers when the line is busy.
- **Proof.** Export an HTML report your ISP can read, or CSV for a spreadsheet.
- **Featherlight.** One 8 MB file using about 40 MB of memory. Runs without installing, admin rights, or a packet driver.
- **Bilingual.** Speaks English and Indonesian. You choose on first launch and can switch at any time.
- **Private.** No account, no telemetry, no cloud. Your history stays on your PC.

![Per-hop route table with loss over time](docs/route.png)

<sub>Hops 1 and 4 lose replies all the time but the traffic passes, so they are grey. Hop 2 is where the real loss begins.</sub>

## Try it

1. **[Download Pingcardia.exe](https://github.com/xhmrnz/pingcardia/releases/latest/download/Pingcardia.exe)** (8 MB, 64-bit Windows 10 or 11).
2. Double-click it. It runs right away, no installing needed.
3. Type an address such as `example.com`, `192.168.1.10`, or `server:443` for TCP.

> **Windows may show "Windows protected your PC".** Pingcardia is not signed with a paid certificate yet. Click
> **More info**, then **Run anyway**. To check your download first, compare its SHA-256 with the one on the
> [release page](https://github.com/xhmrnz/pingcardia/releases/latest):
>
> ```powershell
> Get-FileHash Pingcardia.exe
> ```

To look around without sending anything to your network, open it with sample data:

```powershell
.\Pingcardia.exe --demo
```

Click **Diagnose** at the top to see the verdict. It stays hidden until you ask for it.

### Install it (optional)

Click the gear, then **Install** under **Program**. Pingcardia is added to the Start menu and to Windows' list of installed
apps, for your account only and without admin rights. You can delete the downloaded file afterwards.

- **Update:** download the new version, close Pingcardia, open the new file, then click **Update** in the same place.
- **Remove:** use Windows **Settings > Apps > Installed apps**, or **Uninstall** in Pingcardia. Your history stays unless you
  choose to delete it too.
- **From a script:** `Pingcardia.exe --install` and `Pingcardia.exe --uninstall --quiet`. The exit code is 0 on success.

### Coming from NetLens

Pingcardia is NetLens with a new name, starting with version 0.4.0. Close NetLens and open Pingcardia: your targets,
settings, and history move over by themselves. If NetLens was installed, installing Pingcardia removes it. Reports you
saved earlier stay in `Documents\NetLens`.

### Speed test

Click **Speed test** in the connection card at the bottom left. It takes about 20 seconds and uses up to 300 MB of data,
less on slower lines. Pause other downloads first. Latency to your targets can rise while the test runs, because it fills
the line on purpose.

### Language

On first launch Pingcardia asks which language you want, English or Indonesian. It uses the region set in Windows only to
mark a suggestion, and nothing changes until you choose. To switch later, use the **EN / ID** button at the top left or
the settings. The region is read on your PC only and is never sent anywhere.

## The core

```mermaid
flowchart TB
    P["Probe thread<br>ICMP, all targets and hops"] --> M["In-memory statistics<br>8 bytes per sample"]
    T["TCP thread<br>handshake timing"] --> M
    L["Link sampler<br>adapter, Wi-Fi, traffic"] --> D
    N["DNS workers<br>names, network owner"] --> D
    M --> D["Diagnosis engine"]
    D --> U["GPU-drawn interface"]
    M --> S["SQLite history"]
```

- **One thread probes everything.** It uses the asynchronous Windows ICMP API ([`IcmpSendEcho2`][icmp]), so hundreds of
  probes can be in flight without a thread for each.
- **Every hop is measured continuously**, not just once like a traceroute.
- **The diagnosis engine** compares each hop with everything behind it, checks whether their losses happen at the same
  time, and looks at your own traffic to recognise a link that is simply full.
- **TCP answers are verified.** Firewalls, proxies, and antivirus software sometimes answer on behalf of the target.
  Pingcardia detects this and tells you the number is not end to end.

### Why Rust

- **Steady timing.** There is no garbage collector to pause the program in the middle of a measurement.
- **Safe concurrency.** Probing, DNS, storage, and drawing run in parallel, and the compiler rejects data races in safe
  code. The `unsafe` blocks that call Windows carry a comment explaining why they are sound.
- **Small and native.** It compiles to one executable, with no browser engine or runtime to install.

The interface uses [egui](https://github.com/emilk/egui), and history is stored in [SQLite](https://sqlite.org).

## How light is it?

Average of two runs, side by side on the same Windows 11 PC with windows of the same size, December 2026:

| | Pingcardia 0.2.1 (then NetLens), **1 target** | PingPlotter Free 5.28.2, 1 target |
|---|---:|---:|
| Size on disk | **8.4 MB**, 1 file | 137 MB, 341 files |
| Private memory, window open | **39 MB** | 196 MB |
| Private memory, minimized | **38 MB** | 189 MB |
| CPU, window open | **0.83%** | 2.23% |
| CPU, minimized | **0.60%** | 1.60% |

CPU is the share of **one** core. On a 6-core, 12-thread processor, 0.83% is about 0.07% in Task Manager.

What Pingcardia spends its CPU on, with 1 target and the window open:

| Work | Share |
|---|---:|
| Graphics driver and Windows | 45% |
| Sending and timing pings, to the target and every hop, once per second | 28% |
| Drawing the window, once per second | 27% |

- **Memory stays bounded.** With a full 30 days of history it was 50 MB for 1 target and 66 MB for 3.
- **Extra targets cost little memory.** They add CPU, because each one brings its own pings: 1.55% with 3 targets.

PingPlotter is the sum of its two processes, with the settings it had on that PC. Each run lasted 35 to 40 seconds on one
machine, so treat the numbers as an indication. Versions of this page before 0.2.1 showed lower CPU figures for both
programs, because the old method missed very short bursts of work. These figures count processor cycles.

## How accurate is it?

| Check | Result |
|---|---|
| **Timing**, against Windows' own figure for the same 181 replies | Median 0.76 ms higher, at most 1.8 ms. Windows reports whole milliseconds only, which explains part of the gap. |
| **Loss**, against an independent script pinging the same 3 targets at the same time | Pingcardia 0.9% (4 of 452), script 1.4% (19 of 1,350). The gap is within chance for samples this small. |

What keeps the numbers honest:

- **Small samples do not raise alarms.** Loss is judged by the lower bound of the [Wilson interval][wilson], which stays
  reliable with few samples. One lost ping in twenty is not called an outage.
- **Targets are probed at different moments.** An early version pinged them all in the same millisecond, so one brief
  blip counted as loss everywhere. An earlier comparison exposed that, and it was fixed.
- **Median and P95 instead of averages**, so one spike does not distort the picture.

## Research behind it

Pingcardia started with a look at existing tools and at how traceroute data is commonly misread.

| Source | What we learned | What Pingcardia does |
|---|---|---|
| [APNIC: How to properly interpret a traceroute or MTR][apnic] | Loss at a middle hop is a problem only if it continues to the destination | Judges each hop by what happens behind it |
| [PingPlotter edition comparison][pp] | A capable product; the free edition covers 1 target, 10 minutes of history, and no alerts | Many targets, up to 30 days, and notifications, all free |
| [PingPlotter manual: TCP packets][pptcp] | TCP tracing on Windows needs a helper service or Npcap | Measures the target with ordinary TCP connections, nothing to install |
| [SmokePing: reading the graphs][smoke] | Show the spread of latency, not just one line | Draws the median inside its minimum-to-P95 band |
| [WinMTR on SourceForge][winmtr] | Useful live table; the project page was last updated in 2013 | Keeps the per-hop table and adds history |
| [Microsoft: IcmpSendEcho2][icmp] | One thread can handle many pings asynchronously | Is the basis of the probe engine |
| [Team Cymru: IP to ASN mapping][cymru] | Network owners can be looked up over DNS | Shows which company runs each public hop |

Edition limits were checked in December 2026 and may change. Pingcardia is not affiliated with any of these projects.
Product names belong to their owners.

## Limitations

- Windows 10 version 2004 or later, and Windows 11. No macOS or Linux version yet.
- The interface is in English and Indonesian. [More languages are welcome](CONTRIBUTING.md).
- In TCP mode the target is measured over TCP, but the hops in between are still traced with ICMP.
- Not yet tested in real use: Wi-Fi signal reading, IPv6 beyond the local machine, and Windows notifications.
- For ranges over 3 hours, median and P95 are estimated from per-minute summaries.
- Per-ping detail is kept for 14 days, then per-minute summaries (90 days by default).
- A verdict is a rule-based conclusion from measurements, not proof. Attach the report to formal complaints.

## Privacy

- No account, telemetry, or cloud. History stays in `%LOCALAPPDATA%\Pingcardia`.
- **Reports and history contain your network details**: targets, router addresses, device names, and your ISP. Check them
  before sharing.
- **Check for updates** reads the version number from GitHub, only when you click it. Pingcardia never checks on its own.
- **Speed test** exchanges random data with Cloudflare's test servers, only when you click it. As with any website, Cloudflare
  sees your public IP address.
- Device names are looked up through your PC's own DNS server, including for local addresses.
- Owners of public addresses are looked up through Team Cymru's DNS. You can turn this off in the settings.

## Build

Only needed if you want to change the code. You need [Rust](https://rustup.rs) and GCC from WinLibs. Visual Studio is not required.

```powershell
winget install Rustlang.Rustup BrechtSanders.WinLibs.POSIX.UCRT
```

```powershell
rustup default stable-x86_64-pc-windows-gnu
```

```powershell
powershell -ExecutionPolicy Bypass -File build.ps1
```

The script runs all tests and writes `dist\Pingcardia.exe`. It also hides your folder paths, which Rust would otherwise
store inside the executable, including your Windows user name.

## Contributing

Pingcardia is open source so that anyone can learn from it and help improve it. Bug reports, translations, ideas, and code
are all welcome, and first-timers too. Start with the [contributing guide](CONTRIBUTING.md).

## License

[MIT](LICENSE). Use it, study it, change it, share it.

[icmp]: https://learn.microsoft.com/en-us/windows/win32/api/icmpapi/nf-icmpapi-icmpsendecho2
[wilson]: https://en.wikipedia.org/wiki/Binomial_proportion_confidence_interval
[apnic]: https://blog.apnic.net/2022/03/28/how-to-properly-interpret-a-traceroute-or-mtr
[pp]: https://www.pingman.com/prodcomparison.php
[pptcp]: https://www.pingplotter.com/manual/tcp-packets/
[smoke]: https://oss.oetiker.ch/smokeping/doc/reading.en.html
[winmtr]: https://sourceforge.net/projects/winmtr/
[cymru]: https://www.team-cymru.com/ip-asn-mapping
