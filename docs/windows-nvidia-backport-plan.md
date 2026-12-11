# Windows NVIDIA 低配置与稳定性回移清单

初次核查以便携版 1.1.14 的 `5c5a9ed` 为基线。1.1.16 继续对照 LarpCity v1.3.0 的 `f2d29fe` 和后续主分支 `26f9a8e`。下文注明本机和上游各自的测试范围。 [v1.3.0 发行说明](https://github.com/larpcity/larp/releases/tag/v1.3.0) · [主分支对照提交](https://github.com/larpcity/larp/commit/26f9a8e2b399cefb8937544d9692dfecd45c3feb)

上游已迁至 Forgejo。本轮以 1.1.18 工作分支的 `40a261ec` 为起点，对照 2026-12-11 查阅的主分支 `cc87ef84` 和 Windows NVIDIA 发布分支 `release/v1.3.1` 的 `072601bb`。该发布分支比 `v1.3.1-rc.4` 多出的 #4870 会在 `larp recommend` 显示 CPU 型号。裸标签 `v1.3.1` 所在分支面向 AMD RDNA 2。此前的实测保留原报告链接。[Forgejo PR 列表](https://git.larpcity.xyz/larpcity/larp/pulls) · [主分支快照](https://git.larpcity.xyz/larpcity/larp/commit/cc87ef841f62ecbb421258c662a156ce0e08e13e) · [NVIDIA 发布分支快照](https://git.larpcity.xyz/larpcity/larp/commit/072601bbce332bbc5fe06e894ff8777d492db07a)

## 1.1.19 屏幕修复版

| 上游补丁 | 本次回移与验证 |
| --- | --- |
| [#716](https://git.larpcity.xyz/larpcity/larp/pulls/716) | 高分辨率间接光照的计算任务最多分四段提交。RTX 3060 读回的调度组数在 3440×1440 从 65,535 恢复到 154,800，在 3840×2160 从 65,535 恢复到 259,200。 |
| [#1117](https://git.larpcity.xyz/larpcity/larp/pulls/1117) | 零售版 1.0.2.1 新增 3840×1200 原生 SDR。便携启动器可选择 3440×1440、3840×1200 和 5120×1440。用成品解出的启动脚本验证了新旧配置在 Series S 和 Series X 下传给子进程的值。 |
| [#2668](https://git.larpcity.xyz/larpcity/larp/pulls/2668) | 原生超宽下，使用居中 HUD 的过场将上下黑边延伸到屏幕两侧。合成器的 10 组 SDR 和 HDR10 像素读回覆盖了两侧黑边、居中内容、单侧暗像素与自定义 HUD。 |
| [#1422](https://git.larpcity.xyz/larpcity/larp/pulls/1422) | 沿用游戏设置时，Alt+Enter 成功切换后会保存窗口模式。已验证 Win32 窗口销毁后恢复到新窗口、重启读取保存值，以及显式启动覆盖的优先级。 |

屏幕修复版 EXE 为 245,660,160 字节，SHA-256 为 `B9B5EE4A686FD1BBA77BB37E3D9873AC6D494E3E9B2CFCB9E7CA5B3D5C080F6E`。从该文件解包，核对了 CLI 版本、243 个着色器及元数据文件、Intel 和 NVIDIA 库签名、XeLL 缺件恢复、两枚图标和修改器／个人电台四种开关组合。中文「使用说明」在两种窗口尺寸下均显示三档超宽和 Alt+Enter 的保存规则。

工作区测试 636 项通过、31 项标记忽略。另用 Microsoft Agility SDK 1.620.2 在 RTX 3060 上跑过 4 项 SM6.6 着色器测试、间接调度和原生 PSO 冷热回读。DRED 下 XeFG 在两个尺寸和两种撕裂设置下，每组 24 次提交中有 23 次由 Intel SDK 报告呈现两帧。诊断构建检查与 Release 编译通过。着色器缓存影响为 `NONE`。本机缺少可用的游戏数据和 D3D12 Debug Layer，实体超宽屏上的游戏内画面和帧时间仍待实测。

## 1.1.19 初版完整便携包

中文 F4 修改器和个人电台随同一个 EXE 分发，可在「模组管理」独立启用。对最终 EXE 分别实测两项都关、只开 F4、只开电台、两项都开。各组合均部署了对应的插件和依赖。测试还核对了中文菜单与 F4 配置、曲库目录绑定、站名，以及切换后原配置、键位与存档的完整性。启动器图标的 10 个尺寸逐帧匹配原 ICO，包内游戏窗口 ICO 匹配独立的去白底版本。内置「使用说明」在两种窗口尺寸下均可滚动至末尾。

XeFG 在 F10 设置。F9 迷你和详细性能面板读取 Intel SDK 最近一次报告的呈现帧数，按有效采样窗口累计实际帧数计算输出 FPS。暂缺报告时显示短横线，收到有效计数后重新采样。使用最终测试二进制在 RTX 3060 上开启 DRED，1280×720 和缩放后的 960×540 分别测试允许与禁止撕裂，开启时四组各有 23/24 次提交报告两帧，关闭时 112/112 次报告单帧。游戏内的修改器操作、电台播放、HUD 画质与输入延迟仍待实玩验证。

启动器 Win32 文件版本、产品版本与程序集版本均为 `1.1.19.0`，从包内解出的 CLI 返回 `larp 1.1.19`。核对了 243 个着色器及元数据文件、Intel 和 NVIDIA 运行库的签名，以及 XeLL 缺件修复。Rust 工作区 625 项通过、30 项忽略。4 项需要 SM6.6 的着色器回归通过 Agility SDK 在同卡单独运行，原生 Windows PSO 作用域与冷热缓存回读均通过。本机缺少 D3D12 Debug Layer。完整 EXE 的 SHA-256 为 `16A718263A9A9134A5632F2BFB09FECE86C7773975DC8FED0E49EDD50DA9C2FD`。

## 当前版本已有的保护

- 小于 10 GiB 显存的自动纹理流送预算、主机可用内存不足时暂停新增显存拷贝、提前回收闲置 mip 和上传内存，以及逐个处理缓存中的管线预热配方，均已随底包带入。 [#1122](https://github.com/larpcity/larp/pull/1122) · [#1162](https://github.com/larpcity/larp/pull/1162) · [#1256](https://github.com/larpcity/larp/pull/1256) · [#1240](https://github.com/larpcity/larp/pull/1240)
- 已回移确认无寻道惩罚时的 DirectStorage 并行读盘。测试低内存优化时，同时记录冷缓存加载时间和读取队列延迟，便于察觉并发降低带来的影响。 [#3951](https://github.com/larpcity/larp/pull/3951)

## 1.1.15 已回移

- 取消 DirectStorage 读取时回收纹理缓冲。回移 `21c1c03`，并适配 `d4ebcd8`，让使用共享资源表的回归测试串行运行。上游三项测试串行化后连续通过 1,500 轮。 [#2231](https://github.com/larpcity/larp/pull/2231) · [#3216](https://github.com/larpcity/larp/pull/3216)
- 销毁描述符堆时清理进程内缓存。回移 `3b064ae`，清理绘制与内存模块按堆地址索引的记录。 [#1836](https://github.com/larpcity/larp/pull/1836)

这两项的着色器缓存影响均为 `NONE`。

## 1.1.16 已回移

- **减少映射视图查找**。本机同一诊断运行时、同档热缓存下，同一帧 35,938 次启动映射累计耗时从 **447.2 ms 降至 46.7 ms**。DLSS 质量和性能档切换后的同量映射批次也更快。端到端停顿在两档的结果不同。 [#1926](https://github.com/larpcity/larp/pull/1926)
- **减少描述符回收扫描**。本机合成测试五轮的中位数为 **3.166 ms 和 0.045 ms**，负载为 2,800 次延迟回收。游戏稳态回收成本为 **0.225 和 0.179 ms/帧**，两组的回收调用量不同，整体帧率收益待同路线确认。 [#1576](https://github.com/larpcity/larp/pull/1576)
- **等待或信号持有 Fence 引用**。补齐等待、队列信号、延迟信号三条路径的引用寿命。 [#3033](https://github.com/larpcity/larp/pull/3033)
- **DirectStorage 缓存启动失败时清空积压**。回收已排队的数据并停止接收晚到的写入。 [#3292](https://github.com/larpcity/larp/pull/3292)
- **文本输入对话框防崩**。处理窗口状态尚未初始化、文本长度查询失败和返回值越界。 [#3307](https://github.com/larpcity/larp/pull/3307)

本批回移的着色器缓存影响为 `NONE`。

## 1.1.16 RC3 回移测试

- 适配车内 Tab+Q 轮盘切页、电影镜头 Ctrl，以及移动方向的多键绑定。车内手机可见时沿用原有 Ctrl 返回处理。绑定用于移动的鼠标键会跳过该键的隐式手柄动作。 [RC 键位实测](https://github.com/larpcity/larp/issues/3449#issuecomment-7562582124) · [移动绑定 #2045](https://github.com/larpcity/larp/pull/2045)
- 每分钟内存日志增加进程提交量、系统提交量和上限。手动流送预算生效后，连续统计窗口内大量预算拒绝会告警一次。 [提交量日志](https://github.com/larpcity/larp/commit/e1f99ec) · [流送告警 #4414](https://github.com/larpcity/larp/pull/4414)
- 回移原生 4K Ultra 启动的别名池预留边界和页数回归测试。 [#4585 上游实测](https://github.com/larpcity/larp/issues/4585#issuecomment-7559425108)
- 高级启动的「低显存驻留（实验）」默认关闭。打开后，原生 Windows NVIDIA 且有效预算低于 10 GiB 时，现有共享渲染堆尝试使用 HIGH 驻留优先级。使用同一存档副本、路线、画质和帧生成设置记录两次长程的基础帧时间、GPU 等待、显存和系统提交量。 [上游对照](https://github.com/larpcity/larp/issues/4650) · [Windows 4060 对照](https://github.com/larpcity/larp/issues/3789#issuecomment-7530269070)

这批改动的着色器缓存影响为 `NONE`。

## 2026-12-10 第二批回移测试

核查时，Windows NVIDIA 正式版为 v1.3.0，测试标签和发布分支均指向 RC3 的 `e142346`，开发主线核对到 `e080d50`。本机验证基于含已选 RC3 回移的 1.1.16 工作树，在临时源码副本进行。以下候选中的 #1557 和 #1321 也在上游 RC3 的历史中。 [主线快照](https://github.com/larpcity/larp/commit/e080d50b869ae5405a2dba860360c7026f6f4dfd) · [Windows RC3](https://github.com/larpcity/larp/releases/tag/v1.3.1-rc.3)

### 第二批独立包已回移

| 候选 | 回移价值及验证范围 |
| --- | --- |
| **#5264 保住上一个完整存档** `aa24b01` | 较新存档的清单恰好在条目边界被截短时，仍可能看似完整并取代上一份好档。新写入的版本附加 4 字节条目数，保留原清单格式，旧版可读取完整新档。已有旧档继续按旧规则读取。本机适配了测试插入位置，31 个截断位置、旧档、空档和中断保存回归均通过。 [#5264 复现与兼容验证](https://github.com/larpcity/larp/pull/5264#pullrequestreview-6272673211) |
| **#1557 减少重复绘图状态调用** `54bf91a` | 跳过重复的视口、裁剪区等 D3D12 设置，命令列表重设时重新发出所需状态。完整补丁可直接应用，本机 4 项回归通过。上游 RTX 4070 SUPER 的 4K 样本少发 21.8% 的相关调用，约 25 FPS 的基础帧率持平。适合先在高绘制量路段测 CPU 准备时间。 [#1557](https://github.com/larpcity/larp/pull/1557) |
| **#5145 清理退役描述符** `3fe1d51` | 持久槽和逐帧槽归还前都要清除旧资源和地址偏移。生产改动可复用，硬件测试需适配旧版对象。在本机 RTX 4070 Laptop、Agility SDK 1.620.2 和 D3D12 Debug Layer 下，记录器检查及空闲槽顺序断言通过。上游 RTX 5060 Laptop 还验证了分别移除两处清理后测试均会失败。 [#5145 硬件复核](https://github.com/larpcity/larp/pull/5145#pullrequestreview-6270652296) |
| **#4014 保留 DirectStorage 实时优先级** `f9d8aee` | 本分支把实时请求和高优先级请求归到了一档。按旧调度器适配为四档后，本机的优先级映射和加权出队顺序两项测试通过。它解决读取顺序问题，流送内存预算拒绝应另外测量。 [#4014](https://github.com/larpcity/larp/pull/4014) |
| **#4659 降低热启动内存峰值** `b7a5de9` | 以 64 KiB 分块核对缓存的可执行映像。本机 Windows 对同一份 120,181,760 字节的缓存映像做 8 对交替独立进程测试，比较过程的峰值工作集中位数从 232.52 降至 117.98 MiB，比对耗时中位数为 27.93 和 29.00 ms。完整补丁可应用，3 项读文件回归通过。 [#4659](https://github.com/larpcity/larp/pull/4659) |
本批集成后通过 552 项工作区测试，覆盖旧存档兼容、31 个清单截断位置、DirectStorage 四档调度、绘图状态恢复、映像比对和 Windows PSO 缓存隔离。RTX 4070 Laptop 的独立 D3D12 Debug Layer 测试验证了最后一个命令列表结束前后的描述符和偏移值。单文件启动器已核对 243 个着色器及元数据文件、共享 `profile` 和 17 项高级启动设置。版本号为 1.1.16，使用单独的「第二批修复」文件名。

### 当时核查的其余候选

#1321 随 1.1.17 回移。其余各项的集成结果见 [1.1.18 XeFG 与稳定性修复](#1118-xefg-与稳定性修复)。

**#5065 存档可写空间，配 #5133 中断回归**。查询磁盘余量失败时报告零可写容量。#5133 增加存档更新中断及硬链接回退测试。两项完整补丁可应用，此前在临时副本的 3 项针对性测试通过。 [#5065](https://github.com/larpcity/larp/pull/5065) · [#5133](https://github.com/larpcity/larp/pull/5133)

另有两项适合按症状选取。**#1321** `c060b23` 在现有长管线等待日志补上帧号、管线键和淡入变体关系，方便确认同一路段反复卡住时是否遇到同一条管线。**#4912** `1cb795d` 修复 XMA 音频解码跨段时丢失精度，独立验证覆盖 20 组样本，适合排查声音接缝处的爆音。 [#1321](https://github.com/larpcity/larp/pull/1321) · [#4912 连续性验证](https://github.com/larpcity/larp/pull/4912#issuecomment-7562207890)

做帧时间对照时可顺带适配 **#5283** `35b8afa`。旧代码会把带空格的 `0 ` 或 `off` 当成开启 GPU 时间戳，使原本打算关闭计时的测试多出开销。常规启动未设置这个变量时，两版都关闭计时。 [#5283](https://github.com/larpcity/larp/pull/5283)

### 针对实玩长帧的单项实验

- **#2694**，开放，核查头为 `54983363`。将纹理精细度切换时的资源分配移出提交线程。上游 Windows 8 GB 笔记本在 2800 MiB、1440p、Series X、DLSS 性能档且关闭帧生成的一对实玩中，p99 从 72.1 降至 65.8 ms，出现百毫秒长帧的采样窗口从 11/49 降至 2/44。 [#2694 对照](https://github.com/larpcity/larp/pull/2694#issuecomment-7564562912)
- **#3740**，开放，核查头为 `80b85a3f`。进场后减少后台管线编译线程。较早补丁的一对 Windows 8 GB 测试中，p99 从 74.7 降至 68.4 ms，进程峰值内存同时增加约 779 MB。现有头已调整线程唤醒及退出清理，旧分支回移时需再测。 [测试反馈](https://github.com/larpcity/larp/pull/3740#issuecomment-7518757265) · [内存及版本说明](https://github.com/larpcity/larp/pull/3740#issuecomment-7521270186) · [当前头](https://github.com/larpcity/larp/pull/3740#issuecomment-7560154260)
- **#4910**，开放。若诊断显示资源突发变化导致不得不重新遍历整张描述符表，可试扩大变更记录容量。额外保留上限约 9.7 MiB，改动后的实玩前后对照仍缺。 [#4910 评审](https://github.com/larpcity/larp/pull/4910#pullrequestreview-6271784704)
- **降低优先级**。#4178 的快照缓存要配 #4726 释放失效快照。RTX 4080 的两对交替实玩均值为 32.9 和 32.5 FPS，长帧表现也不一致。#4477 改 Fence 等待的 RTX 4090 单对实玩平均只多约 0.38 FPS，p99 从 37.77 升至 45.12 ms，其中一轮末尾包含过场。 [#4178 实玩](https://github.com/larpcity/larp/pull/4178#issuecomment-7542978195) · [#4726](https://github.com/larpcity/larp/pull/4726) · [#4477 实玩](https://github.com/larpcity/larp/pull/4477#issuecomment-7548627008)

#### #2694 本机驾驶对照（2026-12-10）

A 为第二批修复版，B 在同一底包上加入纹理实验。两轮均用 RTX 4070 Laptop 8 GB、Series S、2560×1440、DLSS 平衡、2× 帧生成、30 FPS 上限和 2800 MiB 流送预算，使用同一存档的独立副本以及相同的起始热缓存清单。两轮都正常退出。实玩反馈是 B 驾驶时较顺畅，体感帧率稍低。

| 进场后第 15–195 秒 | A | B |
| --- | ---: | ---: |
| DXGI 主交换链 Present 间隔 p50 / p95 / p99（ms，含生成帧） | 33.94 / 55.67 / 61.34 | 36.15 / 55.25 / 58.59 |
| Present 间隔达到 100 / 250 / 500 / 1000 ms 的次数 | 10 / 6 / 4 / 4 | 4 / 1 / 1 / 0 |
| 最长 Present 间隔（ms） | 2700.28 | 610.91 |
| 运行时基础 FPS 中位数（每版 35 个采样窗口） | 18.8 | 19.5 |
| CPU 提交准备耗时中位数（ms） | 8.7 | 5.8 |
| 采样专用 / 共享显存峰值（MiB） | 6665 / 1972 | 6674 / 1178 |

全程世界内统计的跨度为 A 412.1 秒、B 298.5 秒，基础 FPS 中位数为 21.1 和 19.4。含至少一次 100 ms 长帧的运行时采样窗口为 15/80 和 7/58，其中含至少一次 1 秒长帧的窗口为 7/80 和 1/58。两轮各自最慢的窗口均在入场，峰值分别为 3.076 和 3.785 秒。两轮的驾驶时长、视角和绘制负载不同。180 秒与全程统计都观察到 B 的长帧减少，基础帧率的差异仍需同路线复测。

**刹车短测**。B 版单独复跑，玩家体感卡顿一次。前台记录中，12:30:43.911 和 12:30:48.946 开始的两次 Present 间隔分别为 1.536 和 2.386 秒。第一段与连续的 326、1229 ms 图形管线等待重合，第二段与 2381 ms 图形管线等待重合，监视器同期报告 `PipelineMake`。按键记录只有焦点变化和结束标记，缺少油门 W 与脚刹 S 的时刻，无法区分滑行和刹车。

### 傍晚水面与岸边的红边

玩家在 1.1.16 RC3 回移版拍到两个角度。第一张中红色出现在树丛与水面交界处，第二张中红线沿几段远岸延伸。两张图的开阔水面颜色基本正常。复现时段为傍晚至夜间，转动视角会影响可见度。

上游 RTX 5060 8 GB 在同一码头做过对照。共享堆原先只要两个资源共用一页就允许任意重叠。按每个物理页实际共有的字节计算，再按两个主机分配各自的大小换算，取较小值作为重叠上限后，彩边消失。该机的共享堆从 508 增至 974 MiB，每个资源单独分配则需 1608 MiB。另一台 RTX 5070 Laptop 直接关闭共享后，彩边也消失，同一位置显存用量多约 760 MiB。 [上游重叠上限实验](https://github.com/larpcity/larp/issues/1816#issuecomment-7569160995) · [5070 Laptop 同地点验证](https://github.com/larpcity/larp/issues/1816#issuecomment-7573672766)

本地独立测试包基于 B 版纹理实验，在原生 Windows 的 NVIDIA 独显上，对共享堆布局应用上述上限。同一成员重复映射同一段物理页时只计一次。着色器缓存影响为 `NONE`。559 项工作区测试通过，在 RTX 4070 Laptop 上另跑了共享堆驻留优先级的 D3D12 Debug Layer 测试。

同一台 RTX 4070 Laptop，Series S、1440p、DLSS 平衡、2× 帧生成、2800 MiB 流送预算。原 B 版启动时的共享渲染堆为 599.125 MiB，水边测试版为 1401.188 MiB，增加 802.063 MiB。该数值是 D3D12 堆的分配大小，实际显存驻留量随场景变化。测试版覆盖 644 个成员，运行时估算单独分配每个成员需 2160 MiB。用存档副本验证的 128.1 秒包含启动和 3 个进场后的采样窗口，退出码为 0。2800 MiB 预算仍有流送请求被拒绝。傍晚同视角的红边和长程驾驶表现待实玩确认。

### 1.1.17 水岸与随身望远镜

玩家在 RTX 4070 Laptop 的随身望远镜中复现了限制重叠后仍有的红绿亮块。在 1440p、DLSS 质量、2× 帧生成、2800 MiB 流送预算下改为独立分配，复测岸线正常，短程采到的进程专用显存最高为 6979 MiB。相同设置下关闭景深，Series S 日志记录间接像素合成 `456f02b52910aabc` 已跳过，玩家确认望远镜远景更清楚。两次水岸取景的角度、倍率和光照有所不同。[水岸显存共享对照](https://github.com/larpcity/larp/issues/1816) · [景深合成开关](https://github.com/larpcity/larp/pull/4784)

### 1.1.17 纹理分配与管线等待

D3D12MA 的 TLSF 分配器查不到更大的空闲块时，旧代码会从第一个尺寸档位继续扫描。回移的搜索起点修正让它直接返回。用 MSVC x64 `/O2` 编译前后两个版本，预热后交替测量七组。本机默认分配策略的结果如下。虚拟堆与生产纹理堆共用这段搜索代码。[上游改动](https://github.com/larpcity/larp/pull/3700) · [回归测试](../crates/larp-gpu/d3d12ma/allocator_search_test.cpp)

| 每次申请耗时的中位数 | 1.1.16 测试版算法 | 1.1.17 |
| --- | ---: | ---: |
| 8 个 64 KiB 空闲块，拒绝 128 KiB 请求 | 200.2 ns | 10.0 ns |
| 32,768 个 64 KiB 空闲块，拒绝 128 KiB 请求 | 49,723.7 ns | 9.9 ns |
| 成功分配到 256 KiB 对齐位置 | 38.2 ns | 37.7 ns |

三种分配策略的成功位置与拒绝结果一致。游戏中另有管线编译引起的长帧，上一版望远镜测试记录到五次 395–807 ms 的现场等待。新版在这类采样日志里补充帧号、管线键、是否为四像素掩码变体及其基础管线键，便于复查同一条管线。[等待日志改动](https://github.com/larpcity/larp/pull/1321)

本机的五条绘制记录经回放核对，配方已存在于常用配置的目录。将缺少的五个逻辑键加入这台机器的预热清单后，共有 3,674 条。显卡、驱动和 PIX 模式继续决定原生 PSO 缓存的作用域。

单文件启动器用同一份 128.27 MiB 内置 ZIP 和同一已就绪运行目录做了 12 对交替测试，每次使用独立的 Windows PowerShell 5.1 进程。首次调用 `StandaloneRuntime.Prepare` 的中位数从 94.413 ms 降至 4.788 ms。计时包括方法的首次 JIT，游戏加载和进程启动单独计算。首次安装、损坏修复和旧包兼容由独立回归脚本覆盖。[启动器回归脚本](../tools/portable-launcher/tests/Test-StandaloneRuntime.ps1)

**游戏短测**。1.1.16 水边与望远镜测试版和 1.1.17 以相同可执行文件路径启动，使用同一存档的副本和相同起始管线清单。配备 RTX 4070 Laptop 8 GiB、Ryzen 9 7940HX、32 GiB 内存，驱动 591.86。两版均使用 Series S、1440p、DLSS 质量、2× 帧生成、独立显存分配、景深关闭和 2800 MiB 流送预算。热启动各处理 89,275 条管线，输入解锁时 `created_without_blob=0`。两版均在进场后采样约 65 秒，并正常退出。

| DLSS 初始化后第 15–60 秒的运行时采样 | 1.1.16 测试版 | 1.1.17 |
| --- | ---: | ---: |
| 采样窗口数（每帧至少 1,500 次绘制） | 9 | 8 |
| 每帧绘制调用中位数 | 4,787 | 5,840 |
| 基础帧率中位数（FPS） | 18.5 | 17.7 |
| 各窗口帧间隔 p99 的中位数（ms） | 57.0 | 83.5 |

新版这轮绘制负载较高。一次短测无法判定整段驾驶的帧率或长帧变化。

### 1.1.17 流送重试、显存堆与上传回收

本机 RTX 4070 Laptop 8 GiB，Series S、1440p DLSS 质量（1712×960 → 2560×1440）、2× DLSS 补帧、独立显存分配、景深关闭、2800 MiB 流送预算。五轮使用同一存档的副本、同一镜头转动脚本和相同的起始管线清单，各候选单独对照基线。每轮在进场标记后第 15–90 秒记录游戏本体的 Present 间隔，不计生成帧，均正常退出。1% low 为 1000 除以最慢的 ⌈帧数 × 1%⌉ 个间隔的平均毫秒数。 [流送重试 #3746](https://github.com/larpcity/larp/pull/3746) · [显存堆 #5100](https://github.com/larpcity/larp/pull/5100) · [上传回收 #5399](https://github.com/larpcity/larp/pull/5399)

| 轮次 | 每帧绘制中位数 | 1% low（FPS） | p99（ms） | 最长间隔（ms） | 进程专用显存峰值（MiB） | 进程私有提交峰值（MiB） |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| A2 基线 | 5,272 | 8.28 | 80.01 | 273.5 | 6,751 | 19,184 |
| P1 流送重试退避 | 5,932 | 5.98 | 89.90 | 371.6 | 6,854 | 19,048 |
| H1 64 MiB 显存缓冲堆 | 5,471 | 4.12 | 90.36 | 1,300.3 | 6,803 | 19,202 |
| M1 合并 mip 上传回收和描述符查询 | 8,766 | 4.31 | 102.53 | 1,154.7 | 6,886 | 19,308 |
| A3 基线复跑 | 8,481 | 2.89 | 103.24 | 1,988.4 | 6,871 | 19,839 |

两轮基线的每帧绘制中位数相差约 61%，整轮帧率与内存差异不能单独归因于候选。流送拒绝的单次 60 秒告警在两轮基线分别为 5,023 万和 2,543 万次，退避版为 25,270 次，这些告警窗口均覆盖部分进场前时间。64 MiB 版的专用显存峰值落在两轮基线之间。M1 的 1,155 ms 长帧与一次 883 ms 的普通 mesh 管线首次使用等待重合。H1 和 A3 的最长间隔没有对应的管线等待日志，原因待查。三项均保留为实验候选，正式版默认设置沿用原值。

### 日照下中距离柏油路的颗粒抖动

玩家在 A、B 和上一份 RC3 回移版均观察到逆光柏油路颗粒抖动，靠近后消失。A、B 两轮日志中日照阴影替换着色器 `191ecaed66eea3b1` 的 DXIL 摘要一致。旧 RC3 回移版的录像有 64 个游戏窗口样本，内部渲染 1488×832，输出 2560×1440，DLSS 平衡、2× 帧生成。最后一次转动镜头后约 2.35 秒内，路牌等背景参照点在相邻样本间的位移中位数均低于 0.1 像素。

在没有车辆经过的两个 112×90 像素区域，镜头停住后最初 8 对样本中，灰度变化至少 8 级（0–255）的像素占比，中距离路面平均为 1.19%，近处为 0.19%。最后 8 对样本两处均为 0%。这段录像显示中距离纹理在转动后逐渐稳定，尚待确认抖动起源于哪一道渲染工序。上游另一位测试者在关闭帧生成的情况下，也记录到日照柏油路的细点在镜头停住后减弱。 [上游日照路面录像分析](https://github.com/larpcity/larp/issues/3554#issuecomment-7541090517)

### 同一路口的远景闪烁与路牌支杆

在 1.1.17 的 RTX 4070 Laptop、1440p、2800 MiB 流送预算下，玩家到达逆光路口，指出远处柏油路、树线、路牌和电线都在闪烁，近处的三角牌还会失去支杆。此时已关闭补帧。DLSS 质量档的内部渲染为 1712×960。近五秒的窗口录像共 87 个样本，两根支杆在 18 个样本中同时可见，在其余 69 个样本中同时消失。用作参照的矩形路牌支杆一直可见。

玩家在同一局把超分模式切为原生。运行时确认内部渲染和输出均为 2560×1440，玩家确认支杆恢复、闪烁消失。原生档录像中选取支杆位置完整入镜的 32 个样本，两根支杆均可见。当时记录到约 10–13 基础 FPS。切档会重建 DLSS，复查时光照和视角也有变化，产生缺杆的渲染步骤尚未定位。上游另有关闭补帧时日照柏油路出现细小暗点的复现。 [上游录像说明](https://github.com/larpcity/larp/issues/3554#issuecomment-7541090517)

玩家最终选用 DLSS 平衡、1440p 输出、2× 补帧。运行时确认 1488×832 升至 2560×1440，每个基础帧生成一帧。正式启动器的本机配置已保存。

## 1.1.18 验证记录

Windows 11、Ryzen 9 7940HX、32 GiB 内存、RTX 4070 Laptop 8 GiB，NVIDIA 驱动 591.86。上游筛选截止到 `3ca3bab`。本次回移不改着色器翻译和 PSO 键，缓存影响为 `NONE`。单文件校验核对了 243 个替换着色器和元数据文件，以及启动器 ICO 的 10 个尺寸。 [上游快照](https://github.com/larpcity/larp/commit/3ca3bab39bd03b781ae74f69b780e52f200e5c5e)

| 修复位置 | 1.1.18 回移内容 |
| --- | --- |
| 驾驶轮盘 | 轮盘打开时保留鼠标左右键的原始扳机值，W/S 不再锁住槽位切换。[#5524](https://github.com/larpcity/larp/pull/5524) |
| 异步回调和流送 | 发布完成状态前保留队列和回调。排队的 DirectStorage 读取在完成或取消前保留文件引用。[#5490](https://github.com/larpcity/larp/pull/5490) · [#5461](https://github.com/larpcity/larp/pull/5461) |
| 缓存空间 | 写入解码缓存前检查可用磁盘空间，保留 10 GiB 余量。[#5356](https://github.com/larpcity/larp/pull/5356) |
| D3D12 内存与纹理 | 释放读锁时保留进行中的写锁。纹理子资源状态更新受实际范围约束。显卡上的副本先登记再公开。[#5466](https://github.com/larpcity/larp/pull/5466) · [#5557](https://github.com/larpcity/larp/pull/5557) · [#5561](https://github.com/larpcity/larp/pull/5561) |
| 管线解析 | 着色器字节码描述支持非对齐读取。[#5473](https://github.com/larpcity/larp/pull/5473) |

**超分与补帧。** XeSS-SR 使用 Intel SDK v3.0.2 中的 SR 运行库 2.0.2.68。在本机 D3D12 调试层下完成 1712×960 到 2560×1440 的超分验证。Series S 存档副本另在 1280×720 到 1920×1080 下完成实际游戏调度，30 个世界内采样、22 个非黑画面采样，正常退出。NVIDIA Streamline 使用官方 v2.14.16 生产运行库，按游戏实际使用的 D3D12 设备查询能力。DLSS 平衡和 Streamline 2× 的测试完成了超分初始化、深度与运动矢量提交、帧生成开关和正常退出。切换到 XeSS-SR 时会暂停 DLSS 帧生成，并保留原设置。[Intel XeSS SDK](https://github.com/intel/xess/releases/tag/v3.0.2) · [NVIDIA Streamline](https://github.com/NVIDIA-RTX/Streamline/releases/tag/v2.14.16)

**房屋和屋顶。** 玩家看到黑白交替，稍后画面恢复。对同一段门廊的两次短采样做固定地标配准，2× 补帧和关闭补帧的样本均未复现整块墙面或屋檐黑白翻转。采样时间和显示帧覆盖有限，原因仍未定位。上游正式版 v1.3.0 的标签不含 #2811，v1.3.1-rc.1 至 rc.3 含有该提交。此项保留为候选。[正式版](https://github.com/larpcity/larp/releases/tag/v1.3.0) · [首次包含修复的候选版](https://github.com/larpcity/larp/releases/tag/v1.3.1-rc.1) · [上游修复](https://github.com/larpcity/larp/pull/2811)

**最终包复核。** 从交付的 EXE 单独解包，在 RTX 4070 Laptop 上以 DLSS 平衡、Streamline 2× 进场，SDK 返回开启成功，游戏窗口采到 39 个非黑画面并正常退出。本次没有得到 SDK 关于单次实际呈现两帧的计数，因此不把 2× 设置记录为实测显示帧率翻倍。Rust 工作区测试 579 项通过、29 项忽略。单 EXE、启动器布局、SDK 缺件修复和 Windows 原生 PSO 作用域回归均通过。

**存档管理。** 用存档副本识别出 4 个槽位，完整导出并恢复至独立数据目录，14 个文件的 SHA-256 全部相同。合成用例另外覆盖了损坏备份、旧格式、同一数据目录的使用锁、目录联接，以及清理指定缓存后保留存档和 DirectStorage 缓存。

## 1.1.18 后续回移

以 `b8001d44` 为基线，对照上游主线 `cc87ef84` 和 v1.3.1-rc.4。以下回移的着色器缓存影响为 `NONE`。 [上游主线快照](https://git.larpcity.xyz/larpcity/larp/commit/cc87ef841f62ecbb421258c662a156ce0e08e13e) · [v1.3.1-rc.4 提交](https://git.larpcity.xyz/larpcity/larp/commit/68ab8ca4225e43c7211ad1c96bd2a43694b760ef)

| 路径 | 回移内容 |
| --- | --- |
| Streamline 画面范围 | 把黑边内的画面矩形交给 DLSS-G，使深度和运动矢量与画面区域对齐。无黑边时传整张缓冲区。上游在 RTX 5070 Ti 的 21:9 显示器以 16:9 无边框和 2× 补帧验证过运动轮廓拖影。 [#5190](https://github.com/larpcity/larp/issues/5190) · [#5193](https://github.com/larpcity/larp/pull/5193) |
| Streamline 补帧历史 | 菜单、加载、输入被拒或画面尺寸变化后，以恢复呈现时的游戏相机数据开始新的插帧历史。 [#590](https://github.com/larpcity/larp/pull/590) |
| NGX 与 F10 | NGX 返回功能不支持或找不到功能时，在当次运行停用 DLSS 补帧并在 F10 显示原因。F10 的补帧后端一行显示启动器指定的 NGX 或 Streamline。未锁定帧率时，F10 修改上限立即生效。 [#4418](https://github.com/larpcity/larp/pull/4418) · [#5614](https://github.com/larpcity/larp/pull/5614) · [#3563](https://github.com/larpcity/larp/pull/3563) |
| D3D12 纹理复制 | 限制深度纹理副本的 mip 和数组切片范围。检查纹理读回的子资源索引、D3D12 失败返回值和缓冲区大小。 [#5576](https://github.com/larpcity/larp/pull/5576) · [#5681](https://github.com/larpcity/larp/pull/5681) |

原生呈现路径下，XeSS-SR 会暂停 DLSS 补帧。帧生成器设为「自动」时，若当前显卡和运行库支持 FSR 补帧，会选择 FSR。Streamline 交换链使用 DLSS-G。

此前这一批回移使用 Rust 1.98.1 完成 diagnostics 检查和 Release 构建。工作区中 4 项着色器硬件测试需要 Shader Model 6.6，本机系统 D3D12 只报告 6.5，原始 `b8001d44` 也出现相同结果。略过这 4 项后，591 项通过，29 项忽略。Windows 原生 PSO 作用域回归以及 RTX 3060 上的冷、热 PSO 计算验证通过。

## 1.1.18 XeFG 与稳定性修复

便携版在「高级启动设置 → NVIDIA 兼容性 → 帧生成后端」选择「Intel XeFG（2×）」，下次启动应用。命令行可在启动前设置 `LARP_FG_BACKEND=xefg`。进入游戏后，在 F10 选择 DLSS、FSR、DittoSR 或 XeSS-SR，再将帧生成设为 2×。原生 Windows 的 NVIDIA 独显在第一帧输入有效时创建 Intel DXGI 交换链，Intel XeLL 提供低延迟时序。F10 可切换关闭和 2×，显示 Intel SDK 报告的帧数。菜单或读档时缺少有效输入、帧生成关闭或 SDK 初始化失败时，继续呈现基础帧。 [环境变量与操作](environment-variables.md#intel-xefg-on-nvidia) · [Intel XeFG 指南](https://github.com/intel/xess/blob/v3.0.2/doc/xess_fg_developer_guide_english.md)

Intel XeSS SDK 3.0.2 的 `libxess_fg.dll` 和 `libxell.dll` 来自官方运行库。XeFG 使用 `UI_MODE_NONE` 对已合成的整张画面插帧，HUD 也会参与。Streamline v2.14.16 的公开帧生成入口为 DLSS-G，Intel 发行说明中的 Streamline 兼容项涉及 XeLL 接收 D3D12 设备代理。 [Intel 发行说明](https://github.com/intel/xess/releases/tag/v3.0.2) · [Streamline 功能列表](https://github.com/NVIDIA-RTX/Streamline/blob/v2.14.16/include/sl_core_types.h#L224-L264)

### Forgejo 上游反馈

- #2422 仍开放，查阅的提交为 `08e5b988edbe7b163872cda103ffd529110bb07f`，启用条件是原生 Windows 的 AMD 显卡。该提交的独立 AMD 测试在 1280×720、缩至 960×540、恢复到 1280×720 后每段均有 23/24 次提交生成一帧。NVIDIA 的报告来自适配版。RTX 2070 的实玩日志确认产生插帧。RTX 3080 上，要求无 HUD 输入的模式拒绝每个游戏帧，改用 `UI_MODE_NONE` 后 SDK 报告 2×。该实测还观察到 DLSS 性能档下移动轮廓有阶梯，改用质量档后现象消失。 [#2422](https://git.larpcity.xyz/larpcity/larp/pulls/2422) · [AMD 独立测试](https://git.larpcity.xyz/larpcity/larp/pulls/2422#issuecomment-16382) · [RTX 2070 实玩](https://git.larpcity.xyz/larpcity/larp/pulls/2422#issuecomment-16375) · [RTX 3080 实玩](https://git.larpcity.xyz/larpcity/larp/pulls/2422#issuecomment-16376)
- #2422 审查要求同步 #5673 的图形队列锁，并建议把原有 16 ms 的交换链 fence 等待提高到 500–2000 ms。本地将呈现和 fence 信号纳入图形队列锁，等 fence 时释放该锁。XeFG 调整或释放交换链前最多等待 2 秒，检测到设备移除立即返回。 [#2422 审查](https://git.larpcity.xyz/larpcity/larp/pulls/2422#issuecomment-54599)
- #4487 仍开放，基于 #2422 在 RX 6800 上试验单独的计算队列，按特定 `libxess_fg.dll` 构建的内部偏移创建命令列表。当前 NVIDIA 接入使用 Intel 公开接口和现有图形队列。 [#4487](https://git.larpcity.xyz/larpcity/larp/pulls/4487)

### 已适配回移的上游修复

从共同基线 `0890fd30` 到本次核查的 Forgejo 主线共有 1,032 个提交。下表列出逐项对照本地实现、适配并验证的 Windows NVIDIA 呈现、资源、存储、音频和驱动配置修复。

| 路径 | 1.1.18 回移内容 |
| --- | --- |
| 图形提交与呈现 | 同一把锁串行化图形队列提交、信号和呈现，覆盖原生补帧线程和代理交换链。CPU 等 fence 时可释放锁。 [#5673](https://git.larpcity.xyz/larpcity/larp/commit/278c8452a463e16efafe3c4f477d018fb8b560f7) |
| GPU 等待与资源生命期 | 等待提交时检查设备移除和 Windows 等待失败，健康设备仍可等到完成。在命令列表上保留别名或 UAV 屏障引用的深度副本和宿主纹理。 [#3372](https://git.larpcity.xyz/larpcity/larp/commit/11d75f2af22e78b61aca7d8ce2446dd59c4c10e8) · [#4011](https://git.larpcity.xyz/larpcity/larp/commit/9b517e6d3654e22483677646d44e8948687fa5e0) |
| 稀疏纹理 | 图形队列等待复制写入后再解除映射。回移顺序回归测试。上游 RTX 5080 有解除映射的硬件对照。后续游戏测试仍记录到创建映射路径的 1047 告警。 [#2378](https://git.larpcity.xyz/larpcity/larp/commit/0cf2a35fb573cf9fec587e3827f52be911403a97) · [#3215](https://git.larpcity.xyz/larpcity/larp/commit/f9fca02bf5d405ba402f23ea88319caf29f418f5) · [RTX 5080 硬件对照](https://git.larpcity.xyz/larpcity/larp/pulls/2378#issuecomment-16312) · [同场景游戏测试](https://git.larpcity.xyz/larpcity/larp/pulls/2378#issuecomment-16313) |
| 窗口与补帧调度 | 旧窗口销毁后，等相关 GPU 工作完成，再为有效窗口重建交换链。原生 NGX 的 4×–6× 调度在 fence 迟到时保留基础帧的呈现截止，跳过过期插帧。 [#1329](https://git.larpcity.xyz/larpcity/larp/commit/95df3387d7b3ff3c98329baa2d278433270ea07f) · [#2577](https://git.larpcity.xyz/larpcity/larp/commit/717046b8e64a8787c97e2ce4a34bb4fec5988767) |
| NVIDIA 驱动配置 | 按运行文件的完整路径查询实际生效的应用配置。普通 CLI 输出保留小数 MiB 和精确字节值，启动器的单行整数接口按最近的 MiB 取整。 [#2314](https://git.larpcity.xyz/larpcity/larp/commit/b0943852437b2657ac2f4051328db44b55b1f2d3) · [#4313 发布分支提交](https://git.larpcity.xyz/larpcity/larp/commit/203218d8eb325f2581f1c0ce3fbc311d591f1626) |
| 管线与诊断 | 较旧的帧不能占用新帧的管线等待预算。`LARP_CARD_TIMES` 识别开关值和 `cmd.exe` 留下的空白，`0 ` 和 `off` 都关闭 GPU 时间戳。 [#4283](https://git.larpcity.xyz/larpcity/larp/commit/c119cc1bd42a5d1290828128a70f0e587580dcd8) · [#5283](https://git.larpcity.xyz/larpcity/larp/commit/35b8afa53ebeedec8d5a4a81c2be7be418b1e81d) |
| 存档与读盘 | 无法查询磁盘余量时报告零可写容量。补齐保存中断及硬链接回退回归。DirectStorage 没有线程成功启动时创建队列直接返回错误。 [#5065](https://git.larpcity.xyz/larpcity/larp/commit/f2f86d229bd87f8bbf197ce9347e23376d26b4d5) · [#5133](https://git.larpcity.xyz/larpcity/larp/commit/9213ef4322cef0fd8856b936b8d96fd8c8b44fa3) · [#4373](https://git.larpcity.xyz/larpcity/larp/commit/3575cd33c24dfd97eb20f9dd1fe0e69d635ff9c2) |
| XMA 音频 | 语音切换解码上下文时完整保留重叠采样的精度。恢复前校验块大小和有限值，输入无效时保留当前解码状态。 [#2319](https://git.larpcity.xyz/larpcity/larp/commit/247b813bc79d08c5320fa282bf6eedcf1bcd175c) · [#4912](https://git.larpcity.xyz/larpcity/larp/commit/1cb795d235951560b33a5bc070ec33c4a27b559d) · [#5577](https://git.larpcity.xyz/larpcity/larp/commit/f4980f31c4e555fd8ae8b3f70d1c34ccaecd6a4d) |

### 本机验证

Windows 10 19045、RTX 3060、驱动 610.88 的独立 D3D12 测试启用了 DRED。开关允许撕裂分别测试了 1280×720 初始尺寸和 `ResizeBuffers` 后的 960×540。开启 XeFG 后，四组各有 23/24 次提交报告呈现两帧。关闭 XeFG 时，112/112 次提交报告呈现一帧。测试覆盖 XeLL、实际插帧、交换链尺寸变化和退出。本机缺少可用的游戏数据和 D3D12 Debug Layer，游戏内 HUD、长程帧时间、延迟和 Debug Layer 检查尚缺。 [硬件测试源码](../crates/larp-gpu/src/xefg/hardware_test.rs)

Rust 1.98.1 的 diagnostics 工作区检查和 Release 构建均通过。工作区测试有 623 项通过、30 项标记忽略。另将 4 项需要 Shader Model 6.6 的着色器测试链接到 Microsoft Agility SDK 1.620.2，在同一块 RTX 3060 上完成 GPU 回读，4 项全部通过。普通系统运行时在该卡上报告 SM6.5。本次单独运行的原生 PSO 硬件测试中，冷、热路径均回读了全部 64 个正确值，热路径首次建立即命中磁盘缓存。Windows 原生 PSO 的显卡、驱动和 PIX 作用域回归通过。本批缓存影响为 `NONE`。

窗口回归实际销毁了一个 Win32 窗口，并验证程序会等待、选用下一个游戏窗口。用最终包解出的 `larp.exe nv-profile --heap-mib` 只读查询当前机器的驱动配置，返回单行 `512`，普通输出列出这份 EXE 的完整路径。

图形 SDK 便携包 `LarpLauncher-v1.1.18-NVIDIA-XeFG.exe` 的 SHA-256 为 `2B7A6FDB50749FC620582EDDDEAB589750EE1F5F1B0D2D052323A6B74492C79F`。从成品解包核对了运行时与 Release 构建的摘要、243 个着色器及元数据文件，以及 Intel 和 NVIDIA 运行库的签名。删除 XeLL 后启动器能自动恢复。两个窗口尺寸下均验证了 XeFG 设置的保存、重新打开和切换。

XeSS-SR 的原生 AA 若返回固定的 1920×1080 输入，就无法满足当前 16 像素对齐。该边界已有单测，当前代码会在本次运行回退到可用的超分。 [输入范围检查](../crates/larp-gpu/src/xess.rs)

## 低内存候选待验证

- 限制 DirectStorage 默认线程数。当前默认自动按可用逻辑处理器启动。在本机 32 GiB 上，`a9a94f5` 的内存限制会把默认线程数从 32 降至 12。可从高级启动设置对照两档。各一轮实测输入解锁为 69.7 和 72.1 秒，进场后镜头和绘制量不同，帧时间仍需同路线对照。 [#1549](https://github.com/larpcity/larp/pull/1549)

## 需要游戏内对照的性能候选

| 候选 | 有据可查的收益与验证重点 |
| --- | --- |
| **延长描述符争用时进入休眠前的自旋** `a9d77b8` | 将重试上限从 32 提高到 2,048 次，保留 1 ms 的休眠退避。AMD Windows 有游戏内卡顿改善记录，Windows NVIDIA 的证据为单测。低端 CPU 需同时比较尖峰次数和自旋开销。 [#1419](https://github.com/larpcity/larp/pull/1419) · [#923 AMD 对照](https://github.com/larpcity/larp/pull/923) |
| **减少空闲主机快照缓冲** `ed3d31d` | 将空闲快照缓冲的保留目标从 512 MiB 降到 64 MiB，并排除超过新上限的单块。建议在 16 GB 机器上比较进程提交量、系统内存峰值和大拷贝反复出现时的帧时间。 [#1434](https://github.com/larpcity/larp/pull/1434) |

## 暂缓项

- **提前发送复制 Fence**。基于 v1.1.12 的 RTX 5090 对照中，接近帧率上限时 p99 从 **24.95 ms 增至 27.41 ms**。这个负结果与当前底包直接相关。 [#1161 对照记录](https://github.com/larpcity/larp/pull/1161#issuecomment-7464851388)
- **描述符增量清理和缩短提交锁范围**。`e33e369` 的提交部分依赖更新的资源回收与提交结构。已有合成测试，缺少这项独立改动的游戏内对照。 [#3986](https://github.com/larpcity/larp/pull/3986)
- **避免重复编译冷缓存着色器**。需要适配 PSO 工作者队列。 [#4434](https://git.larpcity.xyz/larpcity/larp/pulls/4434)
- **按 DXGI 有效预算调整分层驻留优先级**。#4211 草案已经关闭，未合入上游。当前测试包独立提供共享渲染堆的驻留开关。 [#4211](https://github.com/larpcity/larp/pull/4211) · [#1450](https://github.com/larpcity/larp/pull/1450)
- **方块阴影和黑色物体闪烁**。已核对本地翻译器，两项上游修复都缺少等价实现。#4426 已入主线，修正日照阴影 mip 的采样位置，上游 RTX 5080 报告开启软阴影时的 16×16 暗块消失。#2811 已入 NVIDIA 发布分支，修复网格着色器管线读取陈旧用户数据造成的物体变黑或闪烁，并将显卡厂商纳入缓存标识。两项列入 `Cache: FULL` 后续批次，需在相同场景和驱动下分别验证画面及缓存。 [#4426](https://git.larpcity.xyz/larpcity/larp/pulls/4426) · [RTX 5080 反馈](https://git.larpcity.xyz/larpcity/larp/pulls/4426#issuecomment-42704) · [#2811](https://git.larpcity.xyz/larpcity/larp/pulls/2811)

## 低显存验证记录

- RTX 2060 6 GB 的报告中，2,000 MiB 流送预算缓解了约 2–3 FPS 的严重掉帧，仍记录到流送拒绝。RTX 5060 Ti 8 GB 的另一份报告中，预算从 2,000 增到 2,500 MiB 后，复现的流程卡死才消失。保留分硬件和场景的验证。 [#4213](https://github.com/larpcity/larp/issues/4213) · [#2709](https://github.com/larpcity/larp/issues/2709)
- 当前便携包给新配置写入 `stream_budget = 2500`。填写 `default` 会取消启动器传入的固定预算，让运行时按现有设置和自动规则计算。 [便携版默认选项](../tools/portable-launcher/options.ini) · [启动脚本](../tools/portable-launcher/Launch.ps1)

同一候选的前后对照可使用相同存档、路线、驱动、画质和帧率上限，先关闭帧生成，分别记录冷启动与热缓存结果。走动时记录基础帧时间 p95、p99、超过 50 ms 的帧数及内存和显存峰值。加载、进世界和切换 DLSS 渲染比例分别记时，以对应各项优化的实际作用范围。
