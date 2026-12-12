# GTA6启动器 1.1.21

从 [skuza-oss/vodka](https://github.com/skuza-oss/vodka) 的 0.6.0 底座迁入原 LARP 1.1.19 `c491126f45aae38bb1f4c9cc32e1aa9b6bc5dfdb` 中的个人定制，现精选同步 0.6.2 的兼容修复与 0.6.3 `b41937665944205050d39aca516887a53b2796c9` 启动输入、反射热修。启动器继续使用原来的 C# 单文件方案，不采用上游 Web 界面。

发行版本统一为 1.1.21，软件标题固定为「GTA6启动器」，沿用原启动器和游戏窗口各自的图标。保留中文界面、Series S/X 与高级启动设置、F4 中文 Kerosene、Our Radio 站名和音乐目录、两个组件独立开关、用户档案、存档备份恢复、分别清理 shader/pipeline 缓存，以及 NVIDIA shader heap 查询和设置。F9 使用原项目的单行迷你面板与详细图表、颜色和中文对齐；F10 恢复原紫色渐变全屏菜单、字体、透明度、标签页和经典面板切换，使用 Vodka 当前设置和原生键位系统。原 controls.ini 按兼容规则导入；已有原生 bindings.ini 优先。

同一 Windows 用户及会话只运行一个启动器。重复打开会恢复已有的隐藏或最小化窗口，不创建另一个档案；应用标识跨版本、安装路径和自定义标题保持稳定。正常退出或崩溃后锁由系统释放，原游戏运行期间的档案锁继续生效。

数据目录沿用原项目：启动器默认使用 `%LOCALAPPDATA%/LarpLauncher/profile`，模组为 `%LOCALAPPDATA%/larp/mods`，独立 CLI 默认数据和缓存仍在 `%LOCALAPPDATA%/larp/data`、`%LOCALAPPDATA%/larp/cache`。已选择的自定义档案目录继续生效，档案中的 `data`、`cache`、`logs` 和设置文件名称保持原样。

1.1.19 的档案和存档可继续使用。启动器只在文件缺失时播种模板；已有原生键位优先，旧键位导入失败时只临时使用内存默认值，不写出遮蔽旧文件的默认配置，修复旧文件后下次启动会重试。存档保留原 TitleId、XUID、容器名和 manifest 格式，未完成迁移的旧数据仍计入配额；无法完整读取时保留原文件并拒绝覆盖。

新增的五项画面效果、两项预算、迷你性能条和 16:10 输出值写入同一档案的 `startup-extra.ini`，在旧启动选项之后读取。1.1.19 不读取该文件，其原有启动选项仍可解析。旧中间包曾把这些值写入 `startup-options.ini` 时，保存高级设置会先写入扩展文件，再移除旧文件中的不兼容项并保留注释。高级启动设置均在下次启动游戏时生效；游戏正在运行时需关闭并重新启动游戏，无需重启启动器。普通按键重绑立即生效，提示随绑定更新。

F9 迷你条仅背景为约 50% 不透明度，所有文字像素保持不透明。游戏内键帽使用原圆形白底及鼠标左、右、中键轮廓；Backspace 显示 BACK，Tab 使用文字，Enter 使用折返回车图形，较长键名分两行。点火小游戏的双摇杆提示使用 WASD/IJKL，默认 D、J 分别送出左摇杆向右和右摇杆向左。

同步保留纹理解码复用、资源驻留及分配保护；鼠标修复限于迟启动线程取消、注册失败重试和焦点恢复，不更改 Modern PC、自定义键位或驾驶映射。F10 保存的自适应扳机选择在没有明确启动器覆盖时继续生效，大写扩展设置保存时也保留原值。

根据上游 [#816](https://github.com/skuza-oss/vodka/issues/816) 的新版闪烁反馈，排除 0.6.2 非 Native 的像素精确 DLSS 尺寸和 Series S Native 解锁，保留旧 NGX 容量选择和仅 Series X 的 Native 资格。采用 0.6.3 的反射热修：缩放尺寸保持 16 像素对齐，只有 Series X DLAA 使用精确输出尺寸；3440×1440 平衡模式为 2000×832。上游条纹及玩家彩点有复测证据，但完整旅馆闪烁场景仍待确认，本机没有游戏画面验证。

0.6.3 的启动输入修复仅在已验证的渲染阶段等待钩子成功安装后，允许菜单在管线编译期间响应键鼠和手柄。未知游戏构建或钩子安装失败仍保留旧输入屏障，渲染仍等待管线准备完成。

Vodka 已提供 XeSS、XeFG/XeLL、Streamline、超宽屏与 16:10 支持。这里补充 F9 的逐次 Intel SDK 实际呈现计数、未知计数时中断统计窗口，以及 Streamline 活动画面范围和输入尺寸变化时的历史重置。退休的 `ngx` 启动设置迁移为 `streamline`；Vodka 的 DLSS 补帧使用 Streamline。

原 LARP 的 GPU、DirectStorage、音频和着色器回移补丁不整体覆盖 Vodka。Windows PSO blob 继续按显卡设备实例、驱动版本和 PIX 模式隔离，身份不完整时仅在当前进程复用；原来的未隔离 `blobs` / `blobs-pix` 不读写。Wine 保持 Vodka 的原有规则。本次更换运行时和着色器底座，原 LARP 的着色器缓存需要由 Vodka 校验和重新生成，不能把旧 DXIL 复制到新包。

## 重建

使用 Rust 1.98.1、Visual Studio x64 C++ 工具链、Windows SDK/DXC，在 x64 开发者 PowerShell 中执行：

```powershell
scripts/get-runtimes.ps1 -Destination target/runtime -Components D3D12,DLSS,FSR,Streamline,XeSS,SDL3,MFG
scripts/build-custom-launcher.ps1 -RuntimeDirectory target/runtime -OutputPath target/dist/GTA6启动器-v1.1.21.exe -LauncherTitle GTA6启动器
```

`apps/larp/build.rs` 会使用 DXC 编译当前替换着色器及复制元数据到 `target/shader-replace`，随后由打包脚本核对；单独设置 `CARGO_TARGET_DIR` 不改变这个着色器输出目录。

加入个人外观和组件时，再传入 `-LauncherTitle`、`-LauncherIcon`、`-GameWindowIcon`、`-TrainerArchive`、`-TrainerSourceDirectory` 和 `-RadioPlugin`。Kerosene 固定为 v0.10.1-alpha，Our Radio 基于 v0.2.0；补丁、源码版本、DLL 与 ZIP 摘要在打包脚本中核对。所用图标、运行库和组件均为 Git 外部输入。

电台补丁在同曲继续播放和恢复播放前重新应用保存的音量档位。先运行 `tools/portable-launcher/Build-Radio.ps1`，再把输出目录中的 `our-radio.asi` 和 `build-manifest.json` 分别传给 `-RadioPlugin`、`-RadioBuildManifest`。该脚本固定上游源码版本和全部源码摘要，运行 8 项测试（含 2 项 rodio 音量样本回归），生成 x64 release 插件；源码和测试、构建日志保留在清单同目录。打包校验保留原版发行摘要检查，定制插件必须通过完整构建清单校验。

包内 `bin/vodka.exe` 来自本次源码构建，`bin/shader-replace` 来自同一份 Vodka 源码；不使用原 LARP 1.1.12 FULL ZIP。包内 BUILD.txt 记录源码版本、运行时摘要、着色器数量和运行库清单。完整对应源码随交付提供，保留 GPL-3.0-or-later 与各第三方声明。

## 验证

```powershell
cargo test --locked --workspace -- --skip pipeline::host::tests::serialize_mesh_and_shared_sys_srv_root_signature
cargo check --locked --workspace --features diagnostics
cargo build --release --locked -p larp --target x86_64-pc-windows-msvc
```

上面的测试命令明确过滤当前系统 D3D12 运行库已知失败的网格根签名序列化项，不能把该项记作通过；在合适的 D3D12/Agility 运行库下需单独复测。原有忽略的硬件测试也不计为通过。本次同步源码测试为 1011 通过、29 忽略、1 过滤，其中 GPU 为 463 通过，HLE 为 175 通过；隔离子进程的重复结果不重复计数。两项新 RawInput 真实 Windows 注册回归和原 PSO 隔离不变量均通过。优化筛选、独立微测方法和历史实测范围见 [审计记录](optimization-audit-v120.md)。

启动器回归脚本位于 `tools/portable-launcher/tests`，覆盖组件开关、配置兼容、档案与存档、个人电台、图标、窗口布局和完整包内容。单元测试和解包核对不能代替游戏内的画面、补帧延迟、修改器操作或电台播放验证。
