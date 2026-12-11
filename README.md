# larp (Community Enhanced Fork)

## 1.1.19 便携版

本项目以 LarpCity v1.1.12 为底包，面向 Windows NVIDIA，包含现代 PC 键位、飞行控制、键盘提示、中文启动器，以及此前回移植的水面和块状阴影修复。上游开发和补丁评审已迁至 Forgejo。 [上游补丁](https://git.larpcity.xyz/larpcity/larp/pulls) · [底包源码](https://git.larpcity.xyz/larpcity/larp/commit/0890fd3009923a129944a3ae8eff21adc47c72c7)

- 游戏版本 1.0.2.1 可在「设置 → 高级启动设置… → 显示 → 输出分辨率」选择 **3440×1440、3840×1200、5120×1440** 原生 SDR，重启游戏生效。使用居中 HUD 时，超宽屏过场的上下黑边会延伸到两侧。修复了高内部分辨率下间接光照未覆盖整幅画面的问题。[原生 32:10](https://git.larpcity.xyz/larpcity/larp/pulls/1117) · [过场黑边](https://git.larpcity.xyz/larpcity/larp/pulls/2668) · [间接光照](https://git.larpcity.xyz/larpcity/larp/pulls/716)
- 在高级启动设置里让「显示模式」沿用游戏设置后，按 **Alt+Enter** 在窗口和无边框全屏之间切换，下一次启动会记住切换后的模式。[上游修复](https://git.larpcity.xyz/larpcity/larp/pulls/1422)
- 完整版附带 Intel XeSS-SR。通过游戏 F10 的「超分辨率」选择 XeSS，使用 Intel D3D12 SDK 直接渲染。DLSS 和 XeSS 共用一个超分选项。[Intel XeSS SDK](https://github.com/intel/xess/releases/tag/v3.0.2)
- 在「设置 → 高级启动设置… → NVIDIA 兼容性 → 帧生成后端」选择「Intel XeFG（2×）」并保存。下次启动游戏后，在 F10 选择 DLSS、FSR、DittoSR 或 XeSS-SR，再把「帧生成」设为 2×。按 **F9** 查看基础帧率、根据 Intel SDK 呈现计数计算的 XeFG 输出帧率，以及最近一次呈现帧数。`2` 表示含一帧插帧，`1` 表示基础帧，`-` 表示暂无 SDK 报告。XeFG 使用 XeLL 处理低延迟，HUD 随整帧一起插值。启动器也可选择 NVIDIA Streamline、NGX 或自动。[Intel XeSS SDK](https://github.com/intel/xess/releases/tag/v3.0.2) · [NVIDIA Streamline](https://github.com/NVIDIA-RTX/Streamline/releases/tag/v2.14.16)
- 「存档管理」按当前数据目录显示槽位及其版本，支持导出和校验恢复。恢复时保留原存档副本。「设置 → 缓存管理」分别显示着色器和管线缓存的位置和大小，可单独清理。
- 同一个完整 EXE 内置中文 F4 修改器和个人电台。「模组管理」可分别启用两项，也可同时启用。在「电台设置」选择本地歌曲文件夹、填写电台名称，再点「保存电台设置」。启动器和游戏窗口分别使用各自的图标。
- 回移了驾驶轮盘输入、异步完成回调、DirectStorage 请求和磁盘空间保护，以及 D3D12 子资源范围、资源发布顺序和管线描述读取修复。[回移和本机验证记录](docs/windows-nvidia-backport-plan.md)

### 1.1.17 已有改动

- 「高级启动设置 → NVIDIA 兼容性 → 渲染缓冲共享」可以选择「独立分配」，保存后重启游戏生效。本机 RTX 4070 Laptop 用随身望远镜观察傍晚岸线时，树枝上的红绿亮块在这一模式下消失。独立分配会增加显存用量。[水边问题对照](https://github.com/larpcity/larp/issues/1816)
- F10 的「景深」可以在游戏中切换。关闭后，用户在 Series S 模式实测望远镜里的远景更清楚。默认沿用游戏景深。[景深合成开关](https://github.com/larpcity/larp/pull/4784)
- 纹理切换精细度时可在后台预先创建显存资源。本机同一存档的两轮驾驶中，加入这项改动后，180 秒内达到 250 ms 的呈现间隔从 6 次减到 1 次。两轮驾驶的视角和负载有差异。[纹理实验与实测方法](docs/windows-nvidia-backport-plan.md)
- 纹理显存堆放不下新资源时，分配器跳过已知过小的空闲块。本机在有 32,768 个空闲块的虚拟堆上测试，单次拒绝的耗时中位数从 49.7 微秒降到约 0.01 微秒。[分配器改动](https://github.com/larpcity/larp/pull/3700)
- 单文件启动器重复使用已安装的运行文件时，直接读取打包时生成的 SHA-256 摘要。首次解包或修复安装时会校验完整内置包。

### 1.1.16 已有改动

- 关闭 F10 菜单后恢复键鼠和手柄输入，修复 Windows 窗口属性注册失败时卡在启动首帧的问题。 [#1254](https://github.com/larpcity/larp/issues/1254) · [#2155](https://github.com/larpcity/larp/issues/2155)
- 旧存档遇到无法读取的文件时，暂缓迁移该槽位并保留源文件，其他槽位可继续使用。 [#1760](https://github.com/larpcity/larp/pull/1760)
- 描述符表的缓存记录数量异常时重新构建该表，防止数组越界。矩形绘制会检查顶点范围与展开后的缓冲区尺寸。 [#3844](https://github.com/larpcity/larp/issues/3844) · [#3546](https://github.com/larpcity/larp/pull/3546) · [#2251](https://github.com/larpcity/larp/pull/2251)
- DirectStorage 在确认无寻道惩罚的存储设备上并发读取资源。LarpCity 的 NVMe 冷文件缓存对照测试各运行四轮，按四轮取中位数，每请求平均读取耗时从 0.541 ms 降至 0.122 ms，加载高峰中最慢窗口的请求完成延迟 p99 从 329 ms 降至 89 ms。 [#3951](https://github.com/larpcity/larp/pull/3951)
- DirectStorage 取消尚未执行的读取时回收纹理暂存缓冲，并更新等待计数。 [#2231](https://github.com/larpcity/larp/pull/2231) · [#3216](https://github.com/larpcity/larp/pull/3216)
- 销毁描述符堆时清理以堆地址索引的状态，避免新堆复用地址后沿用旧描述符。 [#1836](https://github.com/larpcity/larp/pull/1836)
- 映射视图的别名按范围查询，描述符回收队列跳过已经标记的记录。本机对照确认两项都减少了各自路径的开销。 [#1926](https://github.com/larpcity/larp/pull/1926) · [#1576](https://github.com/larpcity/larp/pull/1576)
- 延迟等待和信号保留 Fence 引用。DirectStorage 缓存打开失败时回收积压。文本输入框按 Win32 返回值检查状态和文本长度。 [#3033](https://github.com/larpcity/larp/pull/3033) · [#3292](https://github.com/larpcity/larp/pull/3292) · [#3307](https://github.com/larpcity/larp/pull/3307)
- 可在「高级启动设置」控制 DirectStorage 读盘与解码线程数，选自动或 1–64，下次启动生效。
- 「启动」页可选择沿用 NVIDIA 驱动当前的着色器堆，或在启动前应用 1024、2048 MiB。「使用说明」列出了各项设置的实际入口。

### 构建便携启动器

各项回移的缓存影响、测试条件与结果见[本机验证记录](docs/windows-nvidia-backport-plan.md)。

在 Windows x64 上安装 Rust、MSVC 和包含 DXC 的 Windows SDK，从仓库根目录编译运行时。将两个内置组件、两套图形 SDK 和两个图标打进同一个 EXE 时，将下面的输入路径替换为本机文件。

```powershell
cargo build --locked --release -p larp
$inputs = 'C:\path\to\release-inputs'
$package = @{
    OfficialArchive = Join-Path $inputs 'larp-v1.1.12-windows-nvidia-FULL.zip'
    TrainerArchive = Join-Path $inputs 'Kerosene-0.10.1-alpha-larp.zip'
    RadioPlugin = Join-Path $inputs 'our-radio.asi'
    StreamlineSdkArchive = Join-Path $inputs 'streamline-sdk-v2.14.16.zip'
    XeSSRuntimeDirectory = Join-Path $inputs 'intel-xess-3.0.2'
    LauncherIcon = Join-Path $inputs 'launcher.ico'
    GameWindowIcon = Join-Path $inputs 'window.ico'
}
.\tools\portable-launcher\Pack.ps1 @package
```

打包脚本从 LarpCity v1.1.12 Windows NVIDIA FULL 包读取运行库，并将本地编译的 `larp.exe` 和替换着色器打入 `target\dist`。可用 `-LauncherTitle` 指定标题。`-LauncherIcon` 指向启动器的多尺寸 ICO，`-GameWindowIcon` 指向游戏窗口的 ICO。两者的 SHA-256 分别记入打包结果。 [打包脚本](tools/portable-launcher/Pack.ps1)

构建包含两种图形 SDK 的版本时，传入 `-StreamlineSdkArchive <Streamline v2.14.16 SDK ZIP>` 和 `-XeSSRuntimeDirectory <解压后的 XeSS SDK v3.0.2 目录>`。Intel 目录需包含 `LICENSE.txt` 和 `third-party-programs.txt`。`libxess.dll` 提供 XeSS-SR，同时提供 `libxess_fg.dll` 和 `libxell.dll` 时才会打包 XeFG。DLL 可放在目录根层或保留在 SDK 的 `bin` 子目录。打包脚本核对发行文件摘要与 DLL 签名，将运行库及许可说明嵌入 EXE。

启动时选择你自己的游戏目录。数据目录留空时，存档、设置和键位使用 `%LOCALAPPDATA%\LarpLauncher\profile`。

**中文修改器版。** 在「模组管理」勾选「启用内置修改器（F4）」，进入故事模式后按 F4 打开或收起 Kerosene。取消勾选后，下次启动将停用修改器。两种模式共用已选的数据目录。[操作说明与第三方署名](docs/controls-and-input.md#4-native-mods-loader--trainers-worldsmith--z-rox--kerosene)

**个人电台。** 内置 Our Radio 的启动包可在「模组管理」启用个人电台。在「电台设置」选择本地音乐文件夹、填写电台名称并保存。下次启动时应用设置。[个人电台和模组操作](docs/controls-and-input.md#4-native-mods-loader--trainers-worldsmith--z-rox--kerosene)

`TrainerArchive` 提供 ViceHook 和修改器数据。打包脚本核对官方发行包，用 Git 和 MSVC x64 从固定版本源码编译精简菜单。已有对应提交的本地检出时，可通过 `TrainerSourceDirectory` 指定目录。`RadioPlugin` 使用 Our Radio v0.2.0 的 `our-radio.asi`，并与修改器共用 ViceHook。只开启电台时，启动器会部署电台和 ViceHook。[Kerosene 0.10.1-alpha](https://github.com/ACDevkit/Kerosene/releases/tag/v0.10.1-alpha) · [Our Radio v0.2.0](https://github.com/Salutatorian/our-radio/releases/tag/v0.2.0)

## 上游项目与 ZIP 版资料

下方英文资料记录上游 ZIP 版的下载、启动脚本与历史支持渠道。当前单文件便携版的构建和两项内置组件见本页上方的 1.1.19 说明。 [本分支源码](https://github.com/XG2020/larp/tree/main) · [上游开发仓库](https://git.larpcity.xyz/larpcity/larp)

[![CI](https://github.com/gamingwithhomie/larp/actions/workflows/ci.yml/badge.svg)](https://github.com/gamingwithhomie/larp/actions/workflows/ci.yml)
[![Latest Release](https://img.shields.io/github/v/release/gamingwithhomie/larp?label=latest%20stable)](https://github.com/gamingwithhomie/larp/releases/latest)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

A modified version of [VIctory](https://github.com/Marvisak/VIctory), a
compatibility layer that runs an Xbox Series title natively on Windows from
files the user supplies.

**This repository contains no game files, code or assets.** You need your own
copy of the game. It is not affiliated with or endorsed by the game's
developer or publisher.

> **Questions, Saves & Setup Help:** Use **[GitHub Discussions (Q&A)](https://github.com/gamingwithhomie/larp/discussions)** or join **[Fluxer](https://fluxer.gg/AIsq2bg7)** (keep **GitHub Issues** for bug reports with `zip-logs`).
>
> **Want to Help Review or Contribute?** Read **[CONTRIBUTING.md](CONTRIBUTING.md)** and check the **[Maintainer & Triage Call (#909)](https://github.com/gamingwithhomie/larp/discussions/909)**.
>
> **Codeberg Mirror (backup if GitHub is unavailable):** **[https://codeberg.org/gamingwithhomie/larp](https://codeberg.org/gamingwithhomie/larp)** — mirror of code, branches, tags, and release ZIPs.

---

## Documentation Hub

| Guide | What It Covers |
|---|---|
| **[Releases — Which One Do I Download?](docs/releases.md)** | Stable vs AMD channels, FULL vs UPDATE zips, updating without recompiling shaders, verifying SHA-256 |
| **[Setup, Quick Start & Save Migration](docs/setup-and-quickstart.md)** | Required `Larp\` folder structure, `nv-profile`, VRAM presets (`series-s` vs `series-x`), laptop iGPU fix, save transfers, AmericasLauncher |
| **[Troubleshooting, Exit Codes & Crash Offsets](docs/troubleshooting-and-crashes.md)** | Instant fixes for `-2005270523`, `-1073741819` (AMD), `-1073740791` (`WaterTarget`), `-2147483645` (`+0x3e42541`, `+0x247af2d`, etc.) |
| **[Controls, Mouse & Keyboard, DualSense & Mods](docs/controls-and-input.md)** | Raw Input mouse capture, default PC action-game keys, custom [`controls.example.ini`](docs/controls.example.ini), native DualSense USB/BT, `mods\` loader |
| **[Community FAQ (Q&A)](docs/faq.md)** | Why RAM/FPS is better (UMA), Ray Tracing & resolution defaults, 5–10 min 8 GB crash fix, Profile Inspector `victory.exe` mistake, building from source |
| **[CLI & Environment Variables Reference](docs/environment-variables.md)** | Every `larp.exe` command and `LARP_*` environment switch |

---

## Original Stock Source vs. Enhanced Fork

Both the **untouched original `larp` release (`1c2a608`)** and our **Community Enhanced Fork** are preserved in this repository:

| Version | Branch / Release | Direct Source ZIP |
|---|---|---|
| **Enhanced Fork (Recommended)** | [`main`](https://github.com/gamingwithhomie/larp/tree/main) / [**Latest Release**](https://github.com/gamingwithhomie/larp/releases/latest) | [Download Enhanced Source (.zip)](https://github.com/gamingwithhomie/larp/archive/refs/heads/main.zip) |
| **Original Stock `larp` (`1c2a608`)** | [`stock-original`](https://github.com/gamingwithhomie/larp/tree/stock-original) branch / `v1c2a608-stock-original` git tag (archive — not on the Releases page) | [Download Stock Source (.zip)](https://github.com/gamingwithhomie/larp/archive/refs/tags/v1c2a608-stock-original.zip) |

---

## 5-Step Quick Start

> **Easiest:** Download the **FULL** zip from [**Releases**](https://github.com/gamingwithhomie/larp/releases/latest) (e.g. `larp-v1.1.11-windows-nvidia-FULL.zip`, or `-linux-proton-FULL.zip`; AMD Radeon users use the latest **`-amd`** pre-release such as `v1.1.11-amd`) — it is the complete ready-to-run `Larp\` folder (`configure.cmd`, `series-s.cmd`, `series-x.cmd`, `bin\larp.exe`, `bin\dlss\`, `bin\fsr\`, `bin\D3D12\`, `bin\shader-replace\`). No separate base/CNF package needed. Extract it, run `configure.cmd` once (point it at your own game folder), then `series-x.cmd` / `series-s.cmd`. The smaller **UPDATE** zip (`~15.7 MB`) is only for people who already have a working `Larp\` folder (it replaces `bin\larp.exe` and keeps saves, settings, and shader cache intact).

1. **Extract the FULL release zip** (or, if updating, extract the UPDATE zip over your existing `Larp\` folder).
2. **Run `configure.cmd`** and select your unpacked game folder (containing `game_scarlett_master.exe` and `.rpf` files).
3. **NVIDIA GPUs — Set Shader Heap once** (open **Windows PowerShell as Administrator** and paste one line):
   ```powershell
   & "C:\path\to\Larp\bin\larp.exe" nv-profile --mb 2048
   ```
   *(Use `--mb 1024` for 8 GB VRAM cards; no NVIDIA Profile Inspector needed!)*
4. **Laptops / CPUs with Integrated Graphics:** Go to **Windows Settings > System > Display > Graphics**, add `Larp\bin\larp.exe`, and set it to **High Performance** (your dedicated GPU).
5. **Launch via `series-s.cmd`** (recommended for 8–12 GB VRAM) or **`series-x.cmd`** (16 GB+ VRAM). **Wait for the shader compilation counter at the top of the window to reach 100%** — keyboard, mouse, and controller input are intentionally held until compilation finishes!

---

## Fast Self-Diagnosis (Most Common Issues)

*(Full details and register/offset tables in **[docs/troubleshooting-and-crashes.md](docs/troubleshooting-and-crashes.md)**.)*

| Symptom / Error | Cause & Fix |
|---|---|
| **`exit -2005270523`** (`0x887A0005` after loading screen) | **GPU Device Removed.** On NVIDIA, run `& "C:\path\to\Larp\bin\larp.exe" nv-profile --mb 2048` (or `1024`) from **Admin PowerShell**. On 8–12 GB cards, use `series-s.cmd` and set `stream_budget = 2500` in `options.ini`. |
| **`exit -1073741819`** (`0xC0000005` on **AMD RX 9060 XT / 9070 / 9070 XT**) | **AMD `amdxc64` shader compiler crash.** Replace `Larp\bin\larp.exe` with [**v2+**](https://github.com/gamingwithhomie/larp/releases/latest) AND **delete the entire `Larp\cache` folder** before launching so broken cached DXIL is rebuilt. |
| **`exit -1073740791`** (`WaterTarget: no host copy`) | **Wrong GPU or out of VRAM.** Force `Larp\bin\larp.exe` to **High Performance** in Windows Graphics Settings (fixes laptops/iGPUs), launch `series-s.cmd`, and set `stream_budget = 2000` in `options.ini`. |
| **`exit -2147483645`** (`+0x3e42541` in `crashes.log` after title screen) | **Missing texture DB file.** Verify `<game_dir>\data\ttdb\graphics\ttdb_graphics.ttpf` (`34,411,776` bytes) exists — incomplete game dumps sometimes omit the `graphics\` subfolder. |
| **`exit -2147483645`** (`+0x247af2d` at `System Init`, Frame 0) | **Custom output resolution assert.** **Fixed in [v4+](https://github.com/gamingwithhomie/larp/releases/latest)** (`2560x1440`, `1920x1080`, `1664x936`, `1280x720` now launch cleanly via legacy UI layout + 2 MiB-aligned UI pool sizing). On older builds, delete `resolution = ...` from `settings.ini`. |
| **`Error: no replacement shaders: none of these folders exists`** | You ran `larp.exe` outside the full Larp package. Place `larp.exe` inside **`Larp\bin\`** next to `shader-replace\`, `dlss\`, and `fsr\`, and launch via `series-s.cmd` / `series-x.cmd`. |
| **Keyboard / Mouse / Controller doesn't respond at startup** | Wait for the pipeline compilation bar at the top of the screen to finish! For DualSense/controllers, also **close Steam and DS4Windows** so they don't hijack the controller. |
| **Where is `controls.ini`? / How to transfer Darner saves?** | `controls.ini` is optional — copy [`docs/controls.example.ini`](docs/controls.example.ini) to `Larp\controls.ini` to customize keys. For saves, copy **both** `saves\` and `storage\` into `Larp\data\7952987A\` ([guide](docs/setup-and-quickstart.md#4-migrating-game-saves-darner--victory--foxhound--larp)). |
| **Missing voice audio on phone calls** | **Fixed in [v5+](https://github.com/gamingwithhomie/larp/releases/latest)** — ported `DECODE_CONVERT_OPUS` + `CONVERT_PCM` sample-rate conversion (`xapu.dll`) and XMA2 overlap carry/resume (`acphal.dll`). Update `Larp\bin\larp.exe` to the latest release. |

---

## Reporting Bugs (`larp zip-logs`)

If you hit an issue not covered above, generate a sanitized log archive (your **Windows username is automatically stripped**):

```powershell
& "C:\path\to\Larp\bin\larp.exe" zip-logs
```

Attach the generated `Larp\logs\larp-logs-*.zip` along with your GPU, driver version, CPU, RAM, and launcher (`series-s` / `series-x`) in **[GitHub Issues](https://github.com/gamingwithhomie/larp/issues)** or our **[Fluxer Community Channel](https://fluxer.gg/AIsq2bg7)**.

---

## What's Added in This Fork (Up to v1.1.11 / v1.1.11-amd)

### Recent Release Highlights
- **v1.1.11 (Current Stable — Windows NVIDIA + Linux/Proton, Cache: NONE from `v1.1.7`–`v1.1.10`):**
  - **Hot Drawn-Pipeline Residency (`drawn-pipelines.txt`):** Records only the graphics pipelines actual draws use (zero hot-path lock contention, saved every 20 s and on exit) and keeps that hot subset resident from your 2nd launch onward — eliminating first-use driving hitches on 16–32 GB PCs without needing 64 GB RAM. Includes a built-in 4 GiB Windows commit-headroom OOM guard, `LARP_PRELOAD=1` skip, and `LARP_KEEP_DRAWN_PIPELINES=0` opt-out.
- **v1.1.11-amd (AMD Radeon [Pre-release Test]):**
  - Includes everything from `v1.1.9` + `v1.1.10` + `v1.1.11` (`#819` float null UAV, `drawn-pipelines.txt`, +12% FPS speedups, direct mouse camera, Series S 4K UI cap, auto TAA bypass with FSR) **plus**:
  - **Pixel-shader `WaveReadLaneFirst` heap-index scalarization (#906, `LARP_HEAP_FIRST_LANE=1` on Windows AMD):** targets remaining `0x887A0006` low-VA view-heap page faults on RDNA 2/3/4 (`#151`, `#636`, `#430`) without touching compute shaders.
  - **AMD `amdxc64.dll` compiler-crash survival (#669, `LARP_COMPILER_GUARD=1`):** catches parallel compiler access violations (`#208`) on worker threads, records bad keys to `warm-bad.txt`, replaces the worker, and caps default AMD workers at 8.
  - **Opt-in AMD Radeon Anti-Lag 2 (#671, `F10 -> antilag2` or `LARP_ANTILAG2=1`)** and **Windows-only `LARP_NO_LIVE_QUADS` gate (#1039)** fixing `#1087` rainbow glass/glow on RDNA 4 under Linux/Proton.
- **v1.1.10 (Cache: NONE):**
  - **Direct 1:1 mouse camera ON by default** for KBM (`LARP_MOUSE_CAMERA=stick` or `0`/`off` to restore right-stick emulation).
  - **Series S 4K UI overlay swapchain cap (#1071)**, **Series X shorthand sub-4K presets & virtual-HUD UI pool fix (#1024)**, **automatic game TAA bypass with DLSS/FSR/DittoSR (#518, `LARP_KEEP_GAME_TAA=1` opt-out)**, **Series S mode 7→6 TAA2 fallback & auto-detected `dlss\`/`fsr\` folders (#444)**, **built-in RTX 40/50 MFG Unlocker `2x`–`6x` (#640)**, **F10 Streamline/larp FG pacing switch (#503)**, **opt-in warmed graphics pipeline residency (#915, `LARP_KEEP_GRAPHICS_PIPELINES=1`, 64 GB+ RAM)**, **bounded parallel DXC builds (#531)**, and 14 maintainer-merged CPU/memory/stability fixes (`#768`, `#778`, `#805`, `#809`, `#911`, `#914`, `#934`, `#939`, `#940`, `#1095`, `#1096`, `#1106`, `#1111`, `#1127`).
- **v1.1.9 (Cache: NONE):**
  - **Measured RTX 3070 Ti A/B speedup:** **+12% median FPS** (`20.9 → 23.4`), **-20% p95** (`60.3 → 48.0 ms`), **-21% p99** (`66.6 → 52.7 ms`), **-41% longest spike** (`714.5 → 420.6 ms`) via once-per-submission buffer uploads, AVX2 shadow diffing, lock-free `RangeSet`, and DirectStorage scratch reuse (`#926`, `#899`, `#820`, `#811`, `#827`, `#868`, `#866`).
  - **RTX 5090 / Blackwell world-entry crash fix (#819)** (typed null UAVs match float channel formats), **8–12 GB VRAM pressure relief (#887, #641 `LARP_KEPT_MIPS_MB=512`)**, stale DLSS history reset (`#590`), and opt-in `LARP_REFLEX_SLEEP=0` (`#871`, `#770`).
- **v1.1.8 (Cache: NONE):**
  - Progressive host RAM leak fixed (`#795`, `#826`), 5-second periodic stutters removed (`#464`, `#497`), audio stutter/crackle fixed (`#515`, `#860` `LARP_AUDIO_LOCK=1`), hybrid-GPU laptop auto-selection (`#852`), DualSense R2 stuck-trigger fix (`#875`), 240Hz+ DSC borderless fix (`#804`), native `5120×1440` (`#508`), reversible F10 performance preset (`#824`), Linux/SteamOS/Proton `#755`/`#738`/`#720`/`#498`, and `v1.1.8-amd` live-quads breakthrough (`#353`/`#430`).
- **v1.1.7:** driver/adapter/PIX-scoped Windows PSO blobs (`#376`), NVIDIA 616.x 40–139 GB `ptxas` OOM leak fix (`#249`/`#452`), RAM-aware 9/12 pipeline workers (~8% faster cold compile) + blob-writer exit flush, configurable `LARP_PIPELINE_CACHE_DIR` / `pipeline_cache_dir` (`#512`), MFG Unlocker auto-Streamline backend (`#492`/`#438`/`#473`), per-minute `memory:` diagnostics (`#468`), Agility SDK loader (`#139`), crash stack-dump/watchdog switches (`#140`), full mouse button mapping, and optional Defender cache exclusion `.bat`.
- **v1.1.3 – v1.1.6:** `#335` BRDF/LUT drop fix, `#240` d16 integer view fix, `#227` dual-heap (1M + 2M) replacement shaders across all channels, `#153` vehicle auto-center & handbrake, `#296` live ultrawide HUD placement/scale, `#247` AMD loop register reduction, `#320`/`#301`/`#306` cross-page shader/readback/hot-path perf, `#309` `LARP_SKIP_INTRO`/`LARP_SKIP_BINK`, `#211` frame-82 audio lock fix, BC7 texture decode fix, native `3440×1440`, tabbed `F10` menu + live Controls editor, black ground tiles & save safety fixes.
- **v1.0.6 – v1.1.2:** FULL ready-to-run zips, FG UI/HUD exclusion, MVFG any-GPU frame gen, Streamline FG, DittoSR, direct 1:1 mouse camera & world-map mouse, first-person view (`F7`), wave64 stall-guard retry, Wine/Proton fixes, phone-call Opus/XMA2 audio fix, custom resolutions (`1440p`/`1080p`/`936p`/`720p`), water mosaic fix, aspect-ratio pillarbox, and 9-language UI localisation.

### Core Built-in Features
- **9-Language UI Localisation (`--lang` / `LARP_LANGUAGE` / `F10` Language Menu):** English, Deutsch, Français, Español, Polski, Português (Brasil), Türkçe, 简体中文, and 繁體中文.
- **Full Mouse & Keyboard + Live `F10 → Controls` Editor (`LARP_CONTROLS=auto|mnk|pad`):** Raw Input mouse look, direct 1:1 camera, world-map mouse, full mouse-button bindings, keyboard driving toggle, and custom `controls.ini`.
- **Native DualSense / DualSense Edge / DualShock 4 HID** (USB & Bluetooth) with rumble, lightbar (`LARP_DS_LIGHTBAR`), adaptive triggers (`LARP_DS_TRIGGERS=1`), and PlayStation / PC keycap prompts (`LARP_PROMPTS=auto|playstation|keys|xbox`).
- **Upscaling and frame generation** include DLSS, FSR, DittoSR, XeSS-SR, MVFG, NVIDIA Streamline DLSS-G (`LARP_FG_BACKEND=streamline`) and Intel XeFG 2× with XeLL on Windows NVIDIA (`LARP_FG_BACKEND=xefg`). The display settings also support Reflex, HDR10 (`LARP_HDR=1`), live exposure and `LARP_MFG_UNLOCKER=1`.
- **Built-in Tools:** `larp nv-profile` (auto NVIDIA shader heap without Profile Inspector), `larp zip-logs` (sanitized log packager), startup hardware/driver advisor, `mods\` DLL/ASI loader, and `LARP_TRAINER=1`.

---

## Building from Source

Requirements: Windows 10/11 x64, Rust (`stable`), Visual Studio 2022 C++ Build Tools, and Windows 10/11 SDK (`dxc.exe`).

```powershell
$env:RUSTUP_TOOLCHAIN = 'stable'
cargo test --workspace
cargo build --release -p larp
# Then copy target\release\larp.exe into your Larp\bin\ folder!
```

See **[CONTRIBUTING.md](CONTRIBUTING.md)** for PR rules, CI checks, and how to join our triage/reviewer team.

---

## Credits, Contributors & License

### Upstream Foundations
- **CNF (`larp` commit `1c2a608`, `GPL-3.0-or-later`)** — original `larp` base preserved untouched on the [`stock-original`](https://github.com/gamingwithhomie/larp/tree/stock-original) branch.
- **[VIctory](https://github.com/Marvisak/VIctory)** by Marvisak and contributors (`GPL-3.0-or-later`).
- **[Darner](https://github.com/tyr0nsur/Darner)** and contributors (`GPL-3.0-or-later`) for DualSense HID, button prompts, `nv-profile`, HDR10, exposure, AMD `amdxc64` fixes, phone audio, direct mouse camera, and Z-ROX controller hold.
- **[XCL](https://github.com/ivall/xcl)** by ivall and contributors (`GPL-2.0-only`) as behavioral reference.

### Community Contributors & Maintainers
Huge thanks to everyone whose PRs, debugging, DRED/RGD captures, and hardware testing made this fork possible:
- **Core Reviewers, GPU, Shaders, Memory & Stability:** `@vanya890`, `@ZerefDragnee1l`, `@Kal0s-design`, `@weidana678-star`, `@snakeed`, `@erdtreefaithful`, `@yyc160`, `@kadiratesdev`, `@ambrosia-works`, `@Lakanya`, `@smacket-dev`, `@prikhi`, `@SteamEngineAmur`, `@ExzoTikStyle`, `@unluckiestly`, `@mikakod`, `@az1111mb`, `@HolyRoses`, `@DriifterSelf`, `@Logan1h`, `@iws322112`, `@rtho782`, `@kirksw`, `@talfour`, `@Sans0001010`, `@owsware`, `@Bud-Open`, **Mitto** (`drawn-pipelines.txt` hot-PSO residency design).
- **AMD RDNA Debugging, Live-Quads Breakthrough & Community Forks:** `@Dyll-Dot`, `@Skilletz-ttv`, `@Spo7ty`, `@iceboerg00` (`larp-amd`), `@Bov3rs` (`larp-amd`), `@Zelbrad` (`VIda-LARP`), `@StormicK` (`larp-amd-linux`), `@MrStuffnStuff` ([`MrStuffnStuff/larp-amd-linux`](https://github.com/MrStuffnStuff/larp-amd-linux)).
- **Linux / SteamOS / Proton:** `@cadae`, `@r32601366`.
- **Controls, Input, Ultrawide, UI & Localisation:** `@greedtv92`, `@IndianStalker`, `@Kassadd`, `@860776819`, `@Logard0`, `@Lynat1k`, `@Wraithstalker90`, `@H-Bole`, `@Magn-coder`, `@SheppardX`, `@Omnicrash`, `@compl3xity1337`.
- **Fluxer Community Moderators:** **Xinsys** (`Xinsys#6772`) and **NotPecunia** (`9soqko#7988`).

Licensed under **GPL-3.0-or-later**. See [LICENSE](LICENSE).

