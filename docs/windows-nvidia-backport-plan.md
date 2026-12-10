# Windows NVIDIA 低配置与稳定性回移清单

初次核查以便携版 1.1.14 的 `5c5a9ed` 为基线。1.1.16 继续对照 LarpCity v1.3.0 的 `f2d29fe` 和后续主分支 `26f9a8e`。下文注明本机和上游各自的测试范围。 [v1.3.0 发行说明](https://github.com/larpcity/larp/releases/tag/v1.3.0) · [主分支对照提交](https://github.com/larpcity/larp/commit/26f9a8e2b399cefb8937544d9692dfecd45c3feb)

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

### 其余已核查候选

**#5065 存档可写空间，配 #5133 中断回归**。查询磁盘余量失败时报告零可写容量。#5133 增加存档更新中断及硬链接回退测试。两项完整补丁可应用，此前在临时副本的 3 项针对性测试通过。 [#5065](https://github.com/larpcity/larp/pull/5065) · [#5133](https://github.com/larpcity/larp/pull/5133)

另有两项适合按症状选取。**#1321** `c060b23` 在现有长管线等待日志补上帧号、管线键和淡入变体关系，方便确认同一路段反复卡住时是否遇到同一条管线。**#4912** `1cb795d` 修复 XMA 音频解码跨段时丢失精度，独立验证覆盖 20 组样本，适合排查声音接缝处的爆音。 [#1321](https://github.com/larpcity/larp/pull/1321) · [#4912 连续性验证](https://github.com/larpcity/larp/pull/4912#issuecomment-7562207890)

做帧时间对照时可顺带适配 **#5283** `35b8afa`。旧代码会把带空格的 `0 ` 或 `off` 当成开启 GPU 时间戳，使原本打算关闭计时的测试多出开销。常规启动未设置这个变量时，两版都关闭计时。 [#5283](https://github.com/larpcity/larp/pull/5283)

### 针对实玩长帧的单项实验

- **优先观察 #2694**，开放，核查头为 `54983363`。将纹理精细度切换时的资源分配移出提交线程。Windows 8 GB 笔记本、2800 MB、1440p 的一对实玩中，p99 从 72.1 降至 65.8 ms，出现百毫秒长帧的采样窗口从 11/49 降至 2/44。该测试用 Series X、DLSS 性能档并关闭帧生成。本机应先测纹理分配是否占用了慢帧，再固定现用 Series S、DLSS 平衡、2× 补帧和 2800 MB 复跑，并核对显存峰值与贴图。 [#2694 对照](https://github.com/larpcity/larp/pull/2694#issuecomment-7564562912)
- **#3740**，开放，核查头为 `80b85a3f`。进场后减少后台管线编译线程。较早补丁的一对 Windows 8 GB 测试中，p99 从 74.7 降至 68.4 ms，进程峰值内存同时增加约 779 MB。现有头已调整线程唤醒及退出清理，旧分支回移时需再测。 [测试反馈](https://github.com/larpcity/larp/pull/3740#issuecomment-7518757265) · [内存及版本说明](https://github.com/larpcity/larp/pull/3740#issuecomment-7521270186) · [当前头](https://github.com/larpcity/larp/pull/3740#issuecomment-7560154260)
- **#4910**，开放。若诊断显示资源突发变化导致不得不重新遍历整张描述符表，可试扩大变更记录容量。额外保留上限约 9.7 MiB，改动后的实玩前后对照仍缺。 [#4910 评审](https://github.com/larpcity/larp/pull/4910#pullrequestreview-6271784704)
- **降低优先级**。#4178 的快照缓存要配 #4726 释放失效快照。RTX 4080 的两对交替实玩均值为 32.9 和 32.5 FPS，长帧表现也不一致。#4477 改 Fence 等待的 RTX 4090 单对实玩平均只多约 0.38 FPS，p99 从 37.77 升至 45.12 ms，其中一轮末尾包含过场。 [#4178 实玩](https://github.com/larpcity/larp/pull/4178#issuecomment-7542978195) · [#4726](https://github.com/larpcity/larp/pull/4726) · [#4477 实玩](https://github.com/larpcity/larp/pull/4477#issuecomment-7548627008)

## 低内存候选待验证

- 限制 DirectStorage 默认线程数。当前默认自动按可用逻辑处理器启动。在本机 32 GiB 上，`a9a94f5` 的内存限制会把默认线程数从 32 降至 12。可从高级启动设置对照两档。各一轮实测输入解锁为 69.7 和 72.1 秒，进场后镜头和绘制量不同，帧时间仍需同路线对照。 [#1549](https://github.com/larpcity/larp/pull/1549)

## 后续正确性修复

- **解除稀疏映射前等待复制队列**。`0cf2a35` 修复解除映射与仍在执行的复制写入之间的顺序，回移时带上 `f9fca02` 的回归测试。RTX 5080 上有解除映射的硬件对照。后续游戏测试仍记录到创建映射路径的 1047 告警，设备移除问题仍需单独验证。 [#2378 硬件对照](https://github.com/larpcity/larp/pull/2378#issuecomment-7480854499) · [后续游戏测试](https://github.com/larpcity/larp/pull/2378#issuecomment-7489888586) · [#3215](https://github.com/larpcity/larp/pull/3215)

## 需要游戏内对照的性能候选

| 候选 | 有据可查的收益与验证重点 |
| --- | --- |
| **延长描述符争用时进入休眠前的自旋** `a9d77b8` | 将重试上限从 32 提高到 2,048 次，保留 1 ms 的休眠退避。AMD Windows 有游戏内卡顿改善记录，Windows NVIDIA 的证据为单测。低端 CPU 需同时比较尖峰次数和自旋开销。 [#1419](https://github.com/larpcity/larp/pull/1419) · [#923 AMD 对照](https://github.com/larpcity/larp/pull/923) |
| **减少空闲主机快照缓冲** `ed3d31d` | 将空闲快照缓冲的保留目标从 512 MiB 降到 64 MiB，并排除超过新上限的单块。建议在 16 GB 机器上比较进程提交量、系统内存峰值和大拷贝反复出现时的帧时间。 [#1434](https://github.com/larpcity/larp/pull/1434) |

## 暂缓项

- **提前发送复制 Fence**。基于 v1.1.12 的 RTX 5090 对照中，接近帧率上限时 p99 从 **24.95 ms 增至 27.41 ms**。这个负结果与当前底包直接相关。 [#1161 对照记录](https://github.com/larpcity/larp/pull/1161#issuecomment-7464851388)
- **描述符增量清理和缩短提交锁范围**。`e33e369` 的提交部分依赖更新的资源回收与提交结构。已有合成测试，缺少这项独立改动的游戏内对照。 [#3986](https://github.com/larpcity/larp/pull/3986)
- **按程序路径查询 NVIDIA 配置、避免重复编译冷缓存着色器**。分别需要适配启动器的查询接口和 PSO 工作者队列。 [#4313](https://github.com/larpcity/larp/pull/4313) · [#4434](https://github.com/larpcity/larp/pull/4434)
- **按 DXGI 有效预算调整分层驻留优先级**。#4211 草案已经关闭，未合入上游。当前测试包独立提供共享渲染堆的驻留开关。 [#4211](https://github.com/larpcity/larp/pull/4211) · [#1450](https://github.com/larpcity/larp/pull/1450)
- **方块阴影和黑色物体闪烁**。两项修复都涉及着色器翻译，适合在独立分支按相同场景和驱动做画面对照，再按仓库规则标注缓存影响。 [#432](https://github.com/larpcity/larp/pull/432) · [#2811](https://github.com/larpcity/larp/pull/2811)

## 低显存验证记录

- RTX 2060 6 GB 的报告中，2,000 MiB 流送预算缓解了约 2–3 FPS 的严重掉帧，仍记录到流送拒绝。RTX 5060 Ti 8 GB 的另一份报告中，预算从 2,000 增到 2,500 MiB 后，复现的流程卡死才消失。保留分硬件和场景的验证。 [#4213](https://github.com/larpcity/larp/issues/4213) · [#2709](https://github.com/larpcity/larp/issues/2709)
- 当前便携包给新配置写入 `stream_budget = 2500`。填写 `default` 会取消启动器传入的固定预算，让运行时按现有设置和自动规则计算。 [便携版默认选项](../tools/portable-launcher/options.ini) · [启动脚本](../tools/portable-launcher/Launch.ps1)

同一候选的前后对照可使用相同存档、路线、驱动、画质和帧率上限，先关闭帧生成，分别记录冷启动与热缓存结果。走动时记录基础帧时间 p95、p99、超过 50 ms 的帧数及内存和显存峰值。加载、进世界和切换 DLSS 渲染比例分别记时，以对应各项优化的实际作用范围。
