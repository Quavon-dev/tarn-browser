# Benchmarks

How Tarn on macOS compares with Safari, Chrome, Brave, Arc, Dia, Helium, Firefox and Ardia: how
fast it starts and switches tabs, what it costs at rest and under load, and the three standard
browser test suites. Tarn is measured twice, with WebKit and with Chromium as its web engine.

Bold marks the best value in each row. Lower is better except where a row says ↑.

## Setup

- **Mac:** MacBook Pro, Apple M2 Max, 64 GB, macOS 27.0, on power, with the display kept awake.
- **Browsers:**
  - Tarn 0.1.8 with the changes of pull request #150, built locally;
  - Safari 27.0, Chrome 158.0.8127.37, Brave 158.1.100.58, Arc 1.174.3, Dia 1.58.2;
  - Helium 0.22.2.1, Firefox 161.0, Ardia 0.2.49.
- **Rounds:** every test ran in two rounds. Timing tests run three times per round; memory, power
  and the suites once per round. Each value is the median of all runs.
  - The other browsers were measured on 30 November 2026 between 04:10 and 11:10.
  - Tarn was measured the same evening, 18:20 to 19:40, after the changes in #150.
- **Profiles:** Chrome, Brave, Helium, Firefox and Tarn start every test on a new, empty profile
  with their default settings, including their blocking: Tarn blocks ads and trackers at its
  Standard Shield level, and Brave blocks them by default. Safari, Arc, Dia and Ardia could not be
  started on a new profile by the script, so they run on an existing one with its own settings; the
  script opens its test tabs there and closes them again.
- **Tarn's tab switch:** both tests that switch tabs run Tarn with Reduce Motion on. Otherwise Tarn
  cross-fades the page on a tab switch, and that fade costs the window server about 70 ms of GPU
  time a second at two switches a second.
- **Pages:** all test pages come from a local server on the same Mac, so the network plays no
  part.

## How it was measured

- **Times:** from the launch command, or from just before the key press is sent, until the test
  page reports its first frame back to the server.
- **Memory:** the sum of `footprint` over all of a browser's processes, once the tabs have settled.
- **CPU, wakeups and power:** `powermetrics` per process, over 30 seconds. CPU power is the
  browser's share of the CPU's power. GPU power is the whole system's, because macOS reports no GPU
  power per process.
- **Suites:** Speedometer 3.1, JetStream 3.0 and MotionMark 1.3.2, pinned versions served locally.

## Launch, windows and tabs

| | Tarn (WebKit) | Tarn (Chromium) | Safari | Chrome | Brave | Arc | Dia | Helium | Firefox | Ardia |
|---|---|---|---|---|---|---|---|---|---|---|
| Launch to window (ms) | **447** | 449 | 700 | 600 | 577 | 2,566 | 1,772 | 566 | 1,058 | 485 |
| Launch with a page (ms) | 810 | 699 | 897 | **517** | 527 | 2,950 | 4,909 | 531 | 1,113 | 602 |
| Launch restoring the last session (ms) | 657 | 868 | n/a | n/a | **560** | n/a | n/a | n/a | n/a | n/a |
| New window (ms) | 214 | 220 | 308 | 203 | 194 | 418 | 451 | 196 | 270 | **193** |
| Link from another app, new tab (ms) | 232 | 234 | 234 | 165 | **161** | 486 | 199 | 211 | 186 | 245 |
| Tab switch (ms) | 93.3 | **86.0** | 137 | 95.5 | 97.7 | n/a | 130 | 97.5 | 110 | 95.9 |

## Test suites

| | Tarn (WebKit) | Tarn (Chromium) | Safari | Chrome | Brave | Arc | Dia | Helium | Firefox | Ardia |
|---|---|---|---|---|---|---|---|---|---|---|
| Speedometer 3.1 ↑ | 34.7 | 43.9 | 45.1 | **50.0** | 46.5 | 28.7 | 43.7 | 46.8 | 38.3 | 43.5 |
| JetStream 3.0 ↑ | 336 | 326 | **339** | 334 | 332 | 331 | 326 | 335 | 211 | 329 |
| MotionMark 1.3.2 ↑ | 7,926 | 3,523 | **9,404** | 4,295 | 3,609 | 3,177 | 3,476 | 3,995 | 1,138 | 3,605 |

## Memory

| | Tarn (WebKit) | Tarn (Chromium) | Safari | Chrome | Brave | Arc | Dia | Helium | Firefox | Ardia |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 tab (MB) | 199 | 302 | **150** | 240 | 219 | 632 | 1,012 | 413 | 822 | 554 |
| 10 tabs (MB) | 573 | 786 | **296** | 546 | 583 | 1,933 | 1,456 | 763 | 948 | 916 |
| 20 tabs (MB) | 575 | 803 | **444** | 773 | 811 | 3,071 | 1,884 | 989 | 978 | 1,165 |
| Back to 1 tab (MB) | 213 | 340 | **184** | 320 | 260 | 887 | 1,048 | 448 | 881 | 601 |

## CPU and wakeups at rest

| | Tarn (WebKit) | Tarn (Chromium) | Safari | Chrome | Brave | Arc | Dia | Helium | Firefox | Ardia |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 tab, first 30 s after loading: CPU (%) | **0.2** | 0.9 | 0.6 | 1.2 | 8.7 | 8.2 | 11.1 | 1.5 | 4.4 | 3.9 |
| 1 tab, first 30 s: wakeups per second | 12.7 | 9.1 | 10.9 | **7.8** | 8.1 | 56.0 | 53.2 | 66.2 | 10.5 | 18.4 |
| 1 tab, first 30 s: CPU power (mW) | **1.1** | 4.4 | 2.2 | 3.5 | 164 | 53.6 | 102 | 7.7 | 93.6 | 22.9 |
| 1 tab settled: CPU (%) | **0.0** | 0.2 | 0.1 | 0.3 | 3.7 | 0.8 | 2.0 | 0.2 | 0.2 | 0.6 |
| 1 tab settled: wakeups per second | **1.2** | 8.6 | 1.4 | 5.2 | 11.3 | 28.6 | 25.7 | 10.0 | 2.0 | 8.5 |
| 1 tab settled: CPU power (mW) | **0.1** | 0.8 | 0.2 | 0.9 | 14.7 | 3.2 | 6.6 | 1.0 | 1.2 | 2.7 |
| 20 tabs, first 30 s: CPU (%) | **0.4** | 1.3 | 1.0 | 1.2 | 0.7 | 8.4 | 2.4 | 2.0 | 0.8 | 1.3 |
| 20 tabs, first 30 s: wakeups per second | 29.5 | 12.5 | 31.9 | 17.4 | 11.5 | 109 | 35.3 | 31.5 | **7.0** | 12.9 |
| 20 tabs, first 30 s: CPU power (mW) | **1.6** | 5.1 | 3.0 | 4.7 | 2.6 | 49.0 | 13.1 | 9.4 | 3.8 | 6.0 |
| 20 tabs settled: CPU (%) | **0.1** | 0.4 | 0.2 | 0.4 | 0.5 | 2.0 | 1.4 | 0.5 | 0.2 | 1.0 |
| 20 tabs settled: wakeups per second | 9.9 | 12.4 | 11.4 | 7.8 | 9.6 | 85.0 | 27.5 | 12.7 | **1.6** | 10.5 |
| 20 tabs settled: CPU power (mW) | **0.5** | 1.6 | 0.6 | 1.1 | 2.2 | 7.2 | 7.1 | 2.1 | 0.9 | 5.4 |

## Power

| | Tarn (WebKit) | Tarn (Chromium) | Safari | Chrome | Brave | Arc | Dia | Helium | Firefox | Ardia |
|---|---|---|---|---|---|---|---|---|---|---|
| 11 tabs at rest, window in view: CPU (mW) | **0.8** | 4.0 | 1.2 | 20.6 | 17.3 | 37.8 | 15.8 | 4.9 | 4.2 | 4.0 |
| 11 tabs at rest, window in view: GPU, whole system (mW) | 1.9 | **1.2** | 3.2 | **1.2** | **1.2** | 3.9 | 4.7 | 1.6 | 1.5 | 5.3 |
| 11 tabs at rest, window hidden: CPU (mW) | 1.5 | 2.0 | 3.0 | 3.0 | 3.7 | 4.8 | 13.3 | 3.1 | **0.9** | 3.7 |
| 11 tabs at rest, window hidden: GPU, whole system (mW) | 19.8 | **18.5** | 19.5 | 19.6 | 19.7 | 19.5 | 20.1 | 19.8 | 20.9 | 20.5 |
| Scrolling a long article: CPU (mW) | **68.0** | 87.4 | 121 | 87.0 | 110 | 221 | 254 | 189 | 224 | 151 |
| Scrolling: GPU, whole system (mW) | 172 | **112** | 223 | 147 | 147 | 306 | 535 | 456 | 211 | 544 |
| Playing a 720p VP9 video: CPU (mW) | **18.3** | 35.1 | 30.0 | 40.2 | 68.1 | 58.6 | 76.2 | 74.1 | 62.1 | 127 |
| Playing video: GPU, whole system (mW) | **40.6** | 52.6 | 103 | 84.7 | 85.6 | 193 | 310 | 379 | 89.7 | 279 |
| Switching tabs twice a second: CPU (mW) | **66.6** | 140 | 221 | 106 | 98.3 | n/a | 278 | 109 | 125 | 197 |
| Switching tabs: GPU, whole system (mW) | **52.7** | 53.8 | 81.8 | 56.3 | 67.9 | n/a | 141 | 217 | 68.4 | 179 |

## Why some numbers are high

### Tarn

- **Speedometer with WebKit (34.7, Safari 45.1):** the difference is Tarn's blocking. Measured
  afterwards, three runs each:
  - A bare app that shows the test in a WebKit view scores 44.4, and Tarn with blocking paused for
    the test's site 43.2.
  - Most of the difference: WebKit checked Tarn's 41,000 element-hiding rules on every image and
    script request, and the test changes images often. Since then the rules are checked only when a
    page or frame loads, which hides the same elements; Tarn then scores 38.8.
  - About 2 points: the 10,000 element-hiding rules that apply to every site, which WebKit sets up
    for every page (37.2 without them).
  - The rest: the network rules, which WebKit checks on every request.
- **Speedometer with Chromium (43.9):** measured without the filter lists' element hiding, which
  Tarn with Chromium on macOS did not apply then.
- **Memory with 10 and 20 tabs on WebKit (573 and 575 MB, Safari 296 and 444):** each Tarn tab has
  a page process of its own. The 10,000 element-hiding rules for every site account for about
  57 MB of it (516 MB without them, measured afterwards); the rest is not measured yet.
- **Launch with a page on WebKit (810 ms):**
  - The window is up about 190 ms after Tarn's own code starts. AppKit's start-up (menu bar,
    Writing Tools) takes about 80 ms of that.
  - WebKit then needs about 250 ms from the request to the page, to start its network and page
    processes for the first time.
  - The remainder was not broken down.
- **Launch with a page on Chromium (699 ms):** Chromium starts when the first page needs it and empties
  its cookie store first, about 120 ms, so cookies cross only through Tarn's cookie bridge. In an
  ad-hoc signed test build, the first start after a session with Chromium also lost about 200 ms
  before Tarn's own code ran; that was not checked on a notarised build.
- **Restoring the last session on Chromium (868 ms):** includes the same Chromium start-up; not
  broken down further.
- **MotionMark with Chromium (3,523, Chrome 4,295):** Tarn's Chromium is the Chromium Embedded
  Framework. Why Chrome scores higher was not measured; Brave, Ardia and Dia score in the same range
  as Tarn.
- **MotionMark with WebKit (7,926):** during Tarn's runs in the evening, a system process (`launchd`)
  used about half a CPU core; the load during the morning's runs was not recorded. Single runs of
  the same build afterwards gave 8,416, 8,572, 8,694 and 9,044; Safari scores 9,404.
- **Wakeups with 20 tabs on WebKit (29.5 a second, 9.9 settled):** not broken down by process.
  Firefox wakes least.

### Other browsers

Measured, not analysed in depth:

- **Arc and Dia (launch 1.8 to 2.9 s, memory up to 3 GB with 20 tabs):** both ran on an existing
  profile with its spaces and settings; why they start slower was not analysed.
- **Dia, launch with a page (4.9 s):** Dia ignores an address passed when it starts, so the page
  arrives through an Apple event once it has opened.
- **Ardia, video (127 mW CPU) and scrolling GPU power:** not analysed.
- **Firefox, JetStream (211) and MotionMark (1,138):** Gecko, the engine Firefox uses, scores lower on
  these two suites.

## Not measured

- **Arc's tab switch:** no key shortcut switched between the two test tabs Arc opened.
- **Restoring the last session:** only Tarn and Brave restored the last session in this test; the
  others did not with the settings they ran with.

The raw numbers and the scripts are not part of this repository.
