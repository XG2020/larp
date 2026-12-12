# 久玩后武器轮盘图像与地图加载问题：源码对照和并发修复

审计日期：2026-12-12。旧版为 原项目 `c491126f45aae38bb1f4c9cc32e1aa9b6bc5dfdb`，新版为 Vodka `88d765f726927340520885a15d95ec960cc3e2ce` 底座上的 1.1.20 定制源码。本轮对 `crates/larp-gpu/src/pager.rs` 修复了下述竞态。本机没有游戏本体，不宣称武器图像/地图加载时间、长时间游戏或 FPS 已实测。

## 本轮确认并修复的缺口

`pager::elastic_tick` 原先先在锁外读取 `used` / `budget` 并决定回落值，随后才取得游戏的 pager 锁并写预算。另一线程可以在这段间隙通过真正的 `alloc_map` 增加占用。预算回写因此可能低于当前占用，违背现有弹性预算的回落下限，增加后续资源申请被拒绝的可能。

修复保留无变化的免锁路径和原来的 card / room / target / refused / calm 逻辑。仅在预算可能变化时取得 `Locked` 后，重新读取受保护的占用和预算，重新调用 `elastic_next`；没有变化时不写。未改变流送分类比例、上限、缓存键、着色器或平台 gating。

回归 `elastic_repayment_rechecks_a_map_allocated_after_the_snapshot` 实际调用生产 `elastic_tick`，在线程局部测试 hook 标记锁外快照结束后，另一线程通过生产 `alloc_map` 在两页 Windows arena 中分配一个真实 64 KiB map。测试不需要 96 MiB 的真实分配：已有占用模拟为 64 MiB，预算为 96 MiB；那次 map 将占用增加到 64 MiB + 64 KiB。原代码随后错误写入 64 MiB；修复后保持 96 MiB，map 释放后仍能正确回落到 64 MiB。

- 原代码加相同测试 hook / 测试：明确失败，`left: Some(67108864)`、`right: None`。日志 `elastic-race-before.log`。
- 修复后同一测试：1 通过、0 失败。日志 `elastic-race-after.log`。
- 全部 pager 回归：18 通过、0 失败。日志 `elastic-pager-final.log`。
- 完整 GPU supported：406 通过、0 失败、15 项原有忽略、1 项已知系统 D3D12 根签名序列化过滤。日志 `elastic-gpu-final.log`。原生 Windows PSO scope 回归在该全套中通过。

这证明预算下限在该受控并发场景中成立，不能证明它就是用户所有久玩症状的唯一原因。

## 相比 1.1.19 已存在于新底座的对应改善

| 路径 | 旧版与新版的具体差别/现状 | 可核对证据 |
| --- | --- | --- |
| 地图/手机所需流送资源 | 旧 `pager::lower_budget` 会实际降低总池预算。新 `lower_categories` / `scale_categories` 保留原生总池，仅缩放分类目标；需要完成地图/手机打开的资源可以超过低分类目标继续申请。 | `pager.rs:203`、`:244`；`category_scaling_preserves_the_native_pool_for_required_loads` 用 3977 MiB 总池/2500 MiB 分类目标确认 3799 MiB 必需申请仍被允许。 |
| 场景转换的临时额外占用 | 新底座弹性预算在有预算拒绝且显卡有余量时，每帧增加 32 MiB；无拒绝且安静 300 帧或显卡超过目标时回落，计算下限保留当前使用量。本轮修复使最终写入也遵守这个下限。 | `pager.rs:1506`、`:1531`；纯计算回归和上述并发回归。 |
| 闲置 mip 纹理积累 | 按名字和描述匹配纹理缓存，只有无使用者的纹理进入 LRU。默认上限随目标缩放到 128–512 MiB；每次 keep 都检查上限，无显卡预算时不保留。显存压力下回收最旧的闲置纹理。旧项目已有同类上限，因此不能把这一项宣称为本轮全新修复。 | `mips.rs:1798`、`:1827`、`:1911`；`the_mip_ceiling_scales_with_the_target_and_honours_explicit_limits`。 |
| 纹理堆碎片 | 新底座已有受压力控制的 compaction，先丢弃稀疏堆中的闲置纹理，再考虑仍显示的纹理。可选维护用 `MIPS.try_lock()`，不会等正在发布纹理的工作线程；同一帧只检查一次。 | `mips.rs:1937`、`:2035`；`heap_scans_require_pressure_or_an_explicit_override` 和 texheap 三项 compaction/streaming 回归。 |
| 取消/关闭队列后的 mip 缓冲 | `drop_unrun`、`close_lane` 和被关闭队列拒绝新请求均对 mip destination 调用 `landed(..., false)`；已启动请求完成后再移除 lane，避免把未执行的 mip 读留成永久等待。瞬时缓冲通过 `Arc<Memory>` 最后引用释放。 | `dstorage.rs:842`、`:850`、`:1093`；`mips.rs:431`、`:463`、`:992`。这里只读核对源码，未新增硬件回归。 |
| 读盘队列的优先级/大请求饥饿 | 已有 Low/Normal/High/Realtime 四档和 weighted round robin。一个大请求暂时不能装入 staging 时，有限次数允许其他较小请求先行，之后停止绕行等待大请求，避免小请求无限饥饿大请求。 | `dstorage.rs:640`、`:785`；`start_bypasses_head_of_line_blocking_across_lanes_and_allows_first_large_request`、`start_prevents_hol_starvation_under_sustained_small_requests` 已在原 supported.log 通过。 |
| 长期使用过的 UI 管线 | 新底座有分层预加载和已绘制管线记录。Auto 保留此前 drawn/bake/cull 和 `rts=0` shadow 管线；此前 drawn 的物理内存/commit 下限为 2 GiB，未用 shadow 为 4 GiB。新出现的 `TIER_NO_DEPTH_OTHER` UI 默认仍按需制作，All 才包含它并受 4 GiB 下限保护。 | `pipeline/make.rs:117`、`:246`、`:1336`；`preload_no_depth_mode_parsing_and_ram_floors`。不能写成“所有 UI 管线都预加载”。 |
| 已销毁描述符堆的缓存 | Heap drop 移除 shader-heap 地址登记，并清除 draw / memory 两个按 HostHeap 地址索引的缓存。延迟 slot 队列按 stamp / frame 回收并用 cursor 避免重复扫描已 stamp 条目。 | `descriptor.rs:326`、`slotfree.rs:101`、`:217`；`forgetting_a_heap_drops_only_that_heaps_picks`、`queue_stamp_cursor_matches_full_scan_and_limit_eviction` 已通过。 |

除本轮弹性预算竞态外，对这些指定路径的有限源码审计未发现可直接确定的新增长玩积累错误。原 #5145 的逐帧描述符生命周期适配仍需独立硬件检查，本报告不把它标成已全部覆盖。

## 上游问题记录的界限

父任务已读取上游问题与评论：

- [#2099 武器图像与 UI 失效](https://github.com/larpcity/larp/issues/2099) 的关闭评论称 #1997 后问题解决；#1997 主体是启动管线目录解析及共享 GraphicsState 的内存优化。当前 Vodka `Pending.graphics` 使用 Box，与该 PR 的 Arc 架构不同，不能把评论直接当作对当前版本的实测结论，也不据此整段覆盖目录实现。
- [#2026 地图慢/卡住](https://github.com/larpcity/larp/issues/2026) 的讨论有过小总池导致资源申请风暴的实测线索。新底座已经改变总池策略，不能直接复制未合入的 #2203 pause loan 去覆盖当前弹性机制。
- [#4437 每区域约十分钟流送](https://github.com/larpcity/larp/issues/4437) 的原报告者最后确认换游戏本体到 NVMe 后改善，不能归为本轮代码已修复的同一原因。

最终实测应在相同存档、路线、画质和补帧设置下，比较刚进入世界与久玩后多次打开武器轮盘/地图，保留资源加载前后的日志和 F9 基础帧率/内存。原生总池、预算拒绝、host-copy 进展和首次 UI 管线制作可帮助区分卡住与首次准备成本。最终 EXE 的游戏实测由用户执行。
