# Windows NVIDIA 低配置与稳定性回移清单

核查基线为便携版 1.1.14 的 `5c5a9ed`。对照 LarpCity v1.3.0 的 `f2d29fe` 与主分支 `9135afc`。以下是待回移或待验证的候选。性能数字来自各条 PR 或 issue 的记录，本地环境缺少游戏本体，尚未进行游戏内对照。 [v1.3.0 发行说明](https://github.com/larpcity/larp/releases/tag/v1.3.0) · [主分支对照提交](https://github.com/larpcity/larp/commit/9135afc812c1e42a41f1f9ef49b0fd6ad336aa4a)

## 当前版本已有的保护

- 小于 10 GiB 显存的自动纹理流送预算、主机可用内存不足时暂停新增显存拷贝、提前回收闲置 mip 和上传内存，以及逐个处理缓存中的管线预热配方，均已随底包带入。 [#1122](https://github.com/larpcity/larp/pull/1122) · [#1162](https://github.com/larpcity/larp/pull/1162) · [#1256](https://github.com/larpcity/larp/pull/1256) · [#1240](https://github.com/larpcity/larp/pull/1240)
- 已回移确认无寻道惩罚时的 DirectStorage 并行读盘。测试低内存优化时，同时记录冷缓存加载时间和读取队列延迟，便于察觉并发降低带来的影响。 [#3951](https://github.com/larpcity/larp/pull/3951)

## 建议优先回移

| 顺序 | 候选 | 依据与回移范围 |
| --- | --- | --- |
| 1 | 取消 DirectStorage 读取时回收纹理缓冲 | 当前关闭队列或拒绝入队可能留下临时 mip 缓冲和等待计数。回移 `21c1c03`，同时适配 `d4ebcd8` 对共享状态的回归测试串行化。三项测试串行化后重复 1,500 轮未出现此前的偶发失败。 [#2231](https://github.com/larpcity/larp/pull/2231) · [#3216](https://github.com/larpcity/larp/pull/3216) |
| 2 | 销毁描述符堆时清理进程内缓存 | 避免新堆复用地址后继承旧堆的资源及描述符状态。`3b064ae` 可独立应用，相关 D3D12 对象回归测试已在 RTX 3090 上通过。 [#1836](https://github.com/larpcity/larp/pull/1836) |
| 3 | 限制低内存机器的 DirectStorage 默认线程数 | 当前默认按可用逻辑线程数启动工作线程。建议先拆出 `a9a94f5` 的内存限额，16 GiB 档最多 4 个线程，24 GiB 档最多 6 个，并保留现有手动覆盖。队列旁路和暂存释放时机另批验证。已有线程数边界单测，加载速度和内存峰值待本分支对照。 [#1549](https://github.com/larpcity/larp/pull/1549) |

首批三个候选的着色器缓存影响均为 `NONE`。

## 后续正确性修复

- **解除稀疏映射前等待复制队列**。`0cf2a35` 修复解除映射与仍在执行的复制写入之间的顺序，回移时带上 `f9fca02` 的回归测试。RTX 5080 上有解除映射的硬件对照。后续游戏测试仍记录到创建映射路径的 1047 告警，设备移除问题仍需单独验证。 [#2378 硬件对照](https://github.com/larpcity/larp/pull/2378#issuecomment-7480854499) · [后续游戏测试](https://github.com/larpcity/larp/pull/2378#issuecomment-7489888586) · [#3215](https://github.com/larpcity/larp/pull/3215)
- **让延迟等待和信号持有 Fence 引用**。`6e1c82a` 防止命令入队后提前释放 Fence 对象。两项回归测试已有通过记录，回移时需适配当前队列类型。 [#3033](https://github.com/larpcity/larp/pull/3033#issuecomment-7497316814)

## 需要游戏内对照的性能候选

| 候选 | 有据可查的收益与验证重点 |
| --- | --- |
| **减少映射视图查找** `b217c7e` | Windows 11、RTX 5060 8 GB、Series S、热缓存、关闭帧生成，每个构建交替运行 20 次。进入世界的映射调用耗时中位数从 **155 ms 降到 38 ms**，两种 DLSS 内部渲染比例切换触发的重置中也有下降。重置后的端到端停顿结论仍不确定。适合先量进入世界和切换 DLSS 渲染比例的耗时。 [#1926 对照记录](https://github.com/larpcity/larp/pull/1926#issuecomment-7473000901) |
| **减少描述符回收扫描** `419f724` | i5-13420H 和 RTX 4050 Laptop 平台的合成测试中，2,800 次延迟回收从 **2.707 ms 降至 0.046 ms**。下一步是在 CPU 受限的同一路线验证基础帧时间，并确认描述符释放时序。 [#1576](https://github.com/larpcity/larp/pull/1576) |
| **延长描述符争用时进入休眠前的自旋** `a9d77b8` | 将重试上限从 32 提高到 2,048 次，保留 1 ms 的休眠退避。AMD Windows 有游戏内卡顿改善记录，Windows NVIDIA 的证据为单测。低端 CPU 需同时比较尖峰次数和自旋开销。 [#1419](https://github.com/larpcity/larp/pull/1419) · [#923 AMD 对照](https://github.com/larpcity/larp/pull/923) |
| **减少空闲主机快照缓冲** `ed3d31d` | 将空闲快照缓冲的保留目标从 512 MiB 降到 64 MiB，并排除超过新上限的单块。建议在 16 GB 机器上比较进程提交量、系统内存峰值和大拷贝反复出现时的帧时间。 [#1434](https://github.com/larpcity/larp/pull/1434) |

## 暂缓项

- **提前发送复制 Fence**。基于 v1.1.12 的 RTX 5090 对照中，接近帧率上限时 p99 从 **24.95 ms 增至 27.41 ms**。这个负结果与当前底包直接相关。 [#1161 对照记录](https://github.com/larpcity/larp/pull/1161#issuecomment-7464851388)
- **描述符增量清理和缩短提交锁范围**。`e33e369` 的提交部分依赖更新的资源回收与提交结构。已有合成测试，缺少这项独立改动的游戏内对照。 [#3986](https://github.com/larpcity/larp/pull/3986)
- **按 DXGI 有效预算调整驻留优先级**。该方案仍处于草案阶段，基于当前分支尚未引入的分层 WDDM 驻留优先级。 [#4211](https://github.com/larpcity/larp/pull/4211) · [#1450](https://github.com/larpcity/larp/pull/1450)
- **方块阴影和黑色物体闪烁**。两项修复都涉及着色器翻译，适合在独立分支按相同场景和驱动做画面对照，再按仓库规则标注缓存影响。 [#432](https://github.com/larpcity/larp/pull/432) · [#2811](https://github.com/larpcity/larp/pull/2811)

## 低显存验证记录

- RTX 2060 6 GB 的报告中，2,000 MiB 流送预算缓解了约 2–3 FPS 的严重掉帧，仍记录到流送拒绝。RTX 5060 Ti 8 GB 的另一份报告中，预算从 2,000 增到 2,500 MiB 后，复现的流程卡死才消失。保留分硬件和场景的验证。 [#4213](https://github.com/larpcity/larp/issues/4213) · [#2709](https://github.com/larpcity/larp/issues/2709)
- 当前便携包给新配置写入 `stream_budget = 2500`。填写 `default` 会取消启动器传入的固定预算，让运行时按现有设置和自动规则计算。 [便携版默认选项](../tools/portable-launcher/options.ini) · [启动脚本](../tools/portable-launcher/Launch.ps1)

同一候选的前后对照可使用相同存档、路线、驱动、画质和帧率上限，先关闭帧生成，分别记录冷启动与热缓存结果。走动时记录基础帧时间 p95、p99、超过 50 ms 的帧数及内存和显存峰值。加载、进世界和切换 DLSS 渲染比例分别记时，以对应各项优化的实际作用范围。
