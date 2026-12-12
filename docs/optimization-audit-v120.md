# 原 1.1.19 GPU 与内存优化筛选

对照原项目 `E:\code\larp` 的 `v1.1.12..c491126f45aae38bb1f4c9cc32e1aa9b6bc5dfdb` 实际提交及 `docs/windows-nvidia-backport-plan.md`，检查 Vodka `88d765f726927340520885a15d95ec960cc3e2ce` 和本次 1.1.20 工作树。旧报告中的游戏数据仅作筛选依据；本轮没有可用游戏数据，未测游戏 FPS。

## 本轮合入

| 改动 | 原项目依据 | 当前实现和验证 |
| --- | --- | --- |
| D3D12MA TLSF 搜索失败后跳过较小尺寸档位 | `142d1a0d`，#3700；原项目已经测过同一段分配器的虚拟块与生产纹理块共用算法 | `D3D12MemAlloc.cpp` 的两个搜索起点由 `0` 改为 `m_ListsCount`。固定当前修改前源码，在独立目录用 MSVC x64 `/O2 /DNDEBUG` 编译前后版本，三种分配策略的碎片、拒绝和对齐回归均通过；生产源码另行编译验证通过。 |
| `LARP_CARD_TIMES` 识别关闭值和 cmd 尾部空白 | `728f2e68` 中 #5283，原 upstream 提交 `35b8afa` | `cardzones::times_init` 使用当前已有的 `larp_core::switch::on`，保留原 `OnceLock` 热路径。12 种值在独立测试进程中验证，通过；同一测试装入固定的旧初始化函数时明确失败。 |
| 旧帧不重置新帧的管线等待预算 | `728f2e68` 中 #4283 | 从当前 `wait` 提取 CPU 预算状态机，拒绝旧帧请求；保留原编译/等待动作及诊断统计。三项回归覆盖迟到旧帧、同帧并发预留、旧等待完成时不能退款给新帧；不引入旧版实验编译线程策略。 |
| 读回子资源索引与缓冲大小边界 | `cce224f6`，#5681 | 在现有 `copyback/buffers.rs` 上应用原局部补丁，拒绝越界 mip/array 索引、失败哨兵、溢出的行缓冲大小。 |
| 纹理布局与深度 twin 复制范围 | `e2723a20`、`c3dbc4fa`，#5557/#5576 | 在现有 `resource.rs`/`host.rs` 上适配饱和边界计算和范围回归，保留新 `layout_of` 与队列结构。 |
| 高分辨率间接光照的四段调度 | `c491126f`，#716 | 仅把现有 clamp HLSL 与 CPU 的 SPLIT 改为 4。scratch 按 `SPLIT * 12` 保留 48 字节；现有 draw 消费者按 SPLIT 次、12 字节偏移、65,535 的组基址步进。保留 Vodka 的预算快速路径与 rectangle expansion。 |
| DirectStorage 解码缓存保留磁盘余量 | `c22df184`，#5356 | 保留 10 GiB 余量，在首次正量写入和数据增长超过 256 MiB 时查询；空间不足、未知或端点溢出时停止新增缓存写入并释放积压，已有有效缓存继续可读。保留当前缓存格式、索引和 scratch 复用。两项模拟边界回归及失败查询、晚到缓冲回归通过。 |

TLSF 七组预热后交替测试的默认策略中位数：

| 每次请求 | 修改前 | 修改后 |
| --- | ---: | ---: |
| 8 个 64 KiB 空闲块，拒绝 128 KiB 请求 | 136.76 ns | 9.39 ns |
| 32,768 个 64 KiB 空闲块，拒绝 128 KiB 请求 | 63,441.85 ns | 9.45 ns |
| 成功分配到 256 KiB 对齐位置 | 35.35 ns | 35.45 ns |

原始数据位于 `target/codex-verification/optimization-audit/tlsf-before-after.csv`。正确性测试源码是 `crates/larp-gpu/d3d12ma/allocator_search_test.cpp`，文件顶部提供编译和 `--benchmark` 命令。这些数值说明该分配路径的扫描成本，不能外推游戏 FPS。

GPU crate 最终测试为 **406 通过、0 失败、15 项原有忽略、1 项过滤**。过滤项为当前系统 D3D12 运行库已知无法序列化的 `pipeline::host::tests::serialize_mesh_and_shared_sys_srv_root_signature`；首轮保留了该失败日志。新 clamp HLSL 的 CS5.1 编译与 rectangle expansion 回归通过。高分辨率源代码回归使用旧 SPLIT=2 时明确失败，四段调度覆盖 154,800 和 259,200 组。日志位于 `target/codex-verification/optimization-audit/gpu-tests-final.log`；本轮未运行游戏内画面或 FPS 对照。

## CPU、存储与 XAsync 最终验证

并行审计合入 #4659（原 `b2ef5e73` / `b7a5de9`）：缓存映像改用 64 KiB 分块比对；#3292（原 `1699a9e9` / `be926498`）：DirectStorage 缓存启动失败时停止写入并清空已排队缓冲；以及原 `6ea5952b` 的 XAsync 取消安全性修复。XAsync 工作线程通过 Arc 保留状态，旧调用按上下文身份完成，不能在取消并复用同一 AsyncBlock 地址后完成新调用；保留 Vodka 当前的 Entry、结果领取与回调捕获顺序。

缓存映像的三项回归覆盖长度、首字节/分块边界/末字节、短读、读取失败和 EOF。新 XAsync 的三项回归覆盖取消后的同地址复用、并发 GetResult 排他性、旧上下文和已捕获旧 Call 的拒绝。最终完整 HLE 为 **150 通过、0 失败、4 项原有忽略，无过滤项**，包含最后的 #5356 磁盘余量修复。报告和日志分别为 `target/codex-verification/cpu-backport-audit.md`、`xasync-stability-audit.md`、`dstorage-headroom-final.md` 和 `hle-headroom-final.log`。

CPU 独立对照使用 Rust 1.98.1/MSVC x64、Windows 10 和 i7-12700F：

| 合成对照的中位数或最终状态 | 修改前 | 修改后 |
| --- | ---: | ---: |
| 匹配的 120,181,760 字节热缓存映像：打开/读取/比较/释放 | 42.274 ms | 22.271 ms |
| 同一映像：新进程峰值工作集 | 232.252 MiB | 117.697 MiB |
| 缓存失败后：仍排队的条目 | 65 | 0 |
| 缓存失败后：仍存活的缓冲/PENDING | 72 MiB | 0 |
| 缓存失败后：当前工作集 | 75.230 MiB | 2.973 MiB |

映像对照为八对 AB/BA、16 个独立进程，计时不含进程启动和 prepared bytes 分配；它测量函数和进程峰值工作集，不代表完整启动器耗时、冷读盘或游戏 FPS。缓存失败对照为四对独立进程，模拟 64 个 1 MiB 缓冲及失败后晚到的 8 MiB 缓冲，使用当前清空/拒绝函数和简化队列；这是确定性失败状态注入，未制造真实磁盘或线程启动故障。两版都先分配了缓冲，因此生命周期峰值近似相同，回收证据来自最终状态和当前工作集。原始结果保留于 `cpu-loader-benchmark/results.json` 和 `cpu-dstorage-failure-benchmark/results.json`。

#5356 的磁盘查询是快照，不是对空闲容量的绝对预留；其他进程仍可能在 256 MiB 查询间隔内写盘。本轮没有真实磁盘错误注入或游戏内性能结论。

## 当前已有的对应实现

以下代码已存在于本轮开始时的 Vodka 源码，不覆盖其当前结构：

| 原优化 | 当前源码证据 |
| --- | --- |
| #1926 减少映射视图重复查找 | `crates/larp-gpu/src/titleviews.rs:71`，`aliases_of_range` 一次持锁并缓存所在视图。 |
| #1576 减少描述符延迟回收扫描 | `crates/larp-gpu/src/slotfree.rs:89`，`stamped` 保存已盖戳前缀，避免每次重新扫描。 |
| #1836 销毁描述符堆时清理按地址索引的缓存 | `crates/larp-gpu/src/descriptor.rs:333` 同时调用 draw/memory 的 `forget_heap`；draw 的边界回归已在当前源码。 |
| #3033 等待与信号保留 Fence 引用 | `crates/larp-gpu/src/queue.rs:48`，`Held::Wait` 和 `Held::Signal` 持有 `FenceRef`。 |
| #1557 避免重复绘图状态调用 | `crates/larp-gpu/src/draw.rs:3328`，视口、裁剪、混合与 stencil 的状态复用及重放路径。 |
| #1434 限制闲置快照缓冲 | `crates/larp-gpu/src/shadow.rs:880`，保留目标为 64 MiB，拒绝超大单块，当前已有上限回归。 |
| #1549 按物理内存限制 DirectStorage 默认线程数 | `crates/larp-hle/src/modules/dstorage.rs:488`，32 GiB 档位上限为 12，仍受可用并行度限制。 |
| #4014 保留四档读取优先级 | `crates/larp-hle/src/modules/dstorage.rs:787`，Low/Normal/High/Realtime 分别映射到四档。 |
| #2231 取消未运行读取时归还 mip 缓冲 | `crates/larp-hle/src/modules/dstorage.rs:841` 和 `close_lane`，运行外释放未提交的 mip 目标，等待已启动读取。 |
| #5466 读锁结束不破坏重叠的写锁 | `crates/larp-gpu/src/wcheap.rs:762`，读锁直接返回。 |
| #5473 非对齐管线字节码读取 | `crates/larp-gpu/src/pipeline.rs:1116`，Bytecode 使用 `read_unaligned`。 |

DirectStorage 已使用线程自己的 `ReOpenFile` 句柄（`dstorage.rs:305`），并行读盘结构与旧 #3951 不同；不再覆盖旧版调度器。当前 GPU 提交有两条宿主队列及独立的资源依赖排序，原项目单队列锁和稀疏映射补丁需要按当前结构单独验证，不能整文件回移。

## 不合入的性能实验

| 候选 | 筛选结果 |
| --- | --- |
| #2694 在 IO 完成线程预建纹理 | 原项目测试中长帧减少，但路线、视角、绘制量和整段基础帧率不一致；当前资源与提交结构已变化。本轮不把旧 `Hosted::try_precreate` 直接接回。 |
| #3740 进场后减少后台编译线程 | 旧报告同时增加约 779 MB 峰值内存，且后续头变更了线程退出/唤醒；不作为默认优化。 |
| #3746 流送重试退避、#5100 64 MiB 缓冲堆、#5399 上传回收合并 | 原项目五轮对照的两次基线负载相差约 61%，候选未给出稳定收益；保留当前值。 |
| #4178/#4726 快照缓存、#4477 Fence 等待 | 原实玩收益很小或不一致，#4477 的 p99 还变差；当前等待实现不同，不合入。 |
| #1161 提前发送复制 Fence | 原基线的 RTX 5090 报告 p99 从 24.95 增至 27.41 ms；不合入。 |
| #4910 扩大描述符变更记录 | 额外保留上限约 9.7 MiB，缺少改动后实玩对照；不默认扩大。 |
| #3986 缩短提交锁、#4434 冷缓存去重 | 依赖较新的提交/资源回收和 PSO 工作者结构，不能作为局部回移。 |
| #4211 分层驻留优先级草案 | 上游已关闭且未合入；保留当前驻留选项和平台判断。 |
| #4426/#2811 翻译器与 shader 缓存修复 | 需要单独的 `Cache: FULL` 审计和 wave32/wave64 画面/缓存验证。本轮不改翻译器、替换着色器或 blob 键。 |

## 另行记录的稳定性缺口

以下仍需独立适配和验证：

- #5145：持久描述符归还前已有 null view 和偏移清理，逐帧 set 使用了不同的释放结构；不把它标为全部等价，需适配实际 D3D12 描述符生命周期测试。

本轮 `legacy_windows_blobs_are_ignored_and_incomplete_identity_reuses_only_memory` 已通过。未修改 Windows 按显卡设备实例、驱动和 PIX 模式隔离的规则；未修改 AMD/Wine gating。缓存影响为 `NONE`。
