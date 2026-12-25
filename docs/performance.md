# 构建、轮询与大列表实测

2026-12-23，Apple M3、16 GB，macOS 27.0.1 arm64，Rust 1.100.0，仓库锁定依赖。除特别注明外，使用工作区 Release（`opt-level = "z"`、fat LTO、单代码生成单元）。表中成对数字为**中位数 / P95**，P95 取升序第 ⌈0.95 × 样本数⌉ 项。不把这台机器的耗时作为 CI 阈值。

## 跨缩放输入和滚动尾延迟

2026-12-25，macOS arm64，工作区 Release。使用 [Monitor](../examples/monitor/src/interaction.rs) 完整模板、GPUI 测试窗口 640×540、1,000 行模拟进程。每阶段预热 10 次，计时从派发事件到队列排空。一次运行，单位 µs；不包含设备输入延迟或 GPU 呈现时间，不据此推断相对旧版提速。

| 场景 | 样本 | P50 | P95 | P99 | 根构建 / 网格构建 / 表数据重建 |
|---|---:|---:|---:|---:|---:|
| 稳定采样 | 100 | 198 | 201 | 208 | 100 / 0 / 0 |
| 新快照 | 100 | 792 | 796 | 802 | 100 / 100 / 100 |
| 排序点击 | 100 | 845 | 861 | 896 | 200 / 200 / 100 |
| 搜索输入与删除 | 100 | 696 | 715 | 716 | 100 / 100 / 100 |
| 每次向下滚动 32 px | 300 | 360 | 363 | 369 | 300 / 300 / 0 |

滚动期间没有重新格式化表数据，结束后点击命中 PID 311。排序按下仍触发 100 次根与网格构建，表数据只在释放时改变。普通容器的无刷新配对不能外推到所有原生控件。

另用 [DataGrid 变高行场景](../crates/rui-kit/tests/grid.rs) 做独立压力检查：十万行、交替行高 32.25 / 32.75，预热 10 次后记录 200 次滚动，P50 / P95 / P99 为 1,037 / 1,820 / 2,076 µs，末次点击选中 `k420`。这是另一套视口和数据，不能与上表直接比较。

单独用 [cache_input](../tests/core/examples/cache_input.rs) 在 Debug 开启 `binding-probe`，64 行、预热 30 次、记录 300 次，只看计数。模板 `div onClick` 与直接发布同为根 300、子树 300、回放 18,900 次；原生 GPUI Div、带按压样式的模板按钮和在两按钮之间切换均为根 600、子树 38,400、回放 0 次。原版 GPUI 的 `press_scope stock` 焦点与激活断言通过，未主动通知的视图也构建了 12 次。跨缩放修复处理的是误激活，不改变这些全窗刷新行为。

32 个保留子树、3 层上下文、100 轮：稳定时 3,200 次回放；单值变化时 3,100 次回放、100 次绕过；主题或高度变化时各 3,200 次绕过。缩放切换由测试单独断言失效和后续复用。挂载表在容量至少 256、使用率至多 1/8 且连续提交 4 次后收缩，保留现有实体和订阅；这是容器容量回收，不是进程 RSS 降幅。

[生命周期探针](../tests/consumer/src/lifecycle.rs) 在独立 Release 测试进程循环开关 200 对窗口，每轮确认根弱引用失效、挂载和销毁各 3 次、已取消和迟到的任务不再回写。第 20 对与第 200 对关闭后 RSS 分别为 13,824 和 14,064 KiB，差 240 KiB。该探针使用 GPUI 测试平台，不能据此推断真实 Metal 窗口的内存占用或排除所有泄漏。

```sh
cargo test --locked --release -p rui-monitor measure_monitor_interactions -- --ignored --nocapture
cargo test --locked --release -p rui-kit --test grid -- --ignored --nocapture --test-threads=1
cargo build --locked --release -p rui-core-probe --features binding-probe --example cache
for mode in stable value theme height; do target/release/examples/cache 32 3 "$mode"; done
cargo build --locked -p rui-core-probe --features binding-probe --example press_scope --example cache_input
target/debug/examples/press_scope stock
for mode in template click button switch publish; do target/debug/examples/cache_input "$mode"; done
cargo test --locked -p rui -p rui-core-probe --lib
cargo test --locked -p rui-kit --test search_field
cargo test --release --locked -p rui-consumer-tests --lib lifecycle::repeated_window_lifetimes -- --ignored --exact --nocapture --test-threads=1
```

## 每帧分配与按压刷新范围

2026-12-25，macOS arm64，Debug 测试平台。先后用同一份探针编译本轮优化前后的程序。分配次数包括 Rust 分配器的分配和重分配；字节是请求量，不是 RSS 或 GPU 内存。预热 10 次，再分别取 100 次的中位数。计数探针不用于计时。

| 场景 | 每帧分配次数，前 → 后 | 每帧请求字节，前 → 后 |
|---|---:|---:|
| 64 行、3 层上下文，稳定 | 366 → 237 | 37,902 → 35,680 |
| 同上，仅首行变化 | 392 → 263 | 62,817 → 60,595 |
| 同上，全部行高变化 | 1,329 → 1,200 | 443,782 → 441,560 |
| 同上，主题变化 | 1,463 → 1,334 | 547,854 → 545,632 |
| 滚动，未读 Store | 43 → 42 | 4,176 → 4,120 |
| 滚动，1 个 Store | 49 → 45 | 4,532 → 4,196 |
| 滚动，2 个 Store | 53 → 50 | 4,672 → 4,488 |
| 滚动，16 个 Store | 115 → 98 | 9,480 → 8,400 |

前四行使用 [cache](../tests/core/examples/cache.rs)。每轮少 129 次：64 个数字键不再分配临时 String，64 个常见保留边界 ID 缩短后能内联，根路径复用省 1 次。用户键仍完整、按字节长度编码，长键仍可能分配。四种情形预热后至结束的存活字节差均为 0。

后四行使用 [store_heap](../tests/core/examples/store_heap.rs)，同一个 400×240 视口、8,000 px 单个内容块，逐次断言 32 px 滚动位移、一次根构建及选值；结束后逐个发布验证订阅。单源快照、订阅表及首个选择器内联，第二个来源转为散列表。另用相同内容拆分：原生 GPUI 11 次 / 1,816 字节，直接挂 Rui Root 16 次 / 1,928 字节，含 gpui-base 应用壳 42 次 / 4,120 字节。三者都保留原生滚动；后两者提供的输入和焦点能力不同，不应据此删除应用壳。此场景不含 Monitor 的表格、搜索和排序。

### Monitor 对照：分配下降不等于滚动提速

同一份 Monitor 测试，两个 Release 程序都使用原版 GPUI；A 为上述行键、根路径及 Store 改动前，B 为改动后。首次与其他编译测试并行的四次中，B 一轮滚动 P99 达 926 µs。等工作区测试结束，按 ABBA 重复 5 组，每次一个新进程，两个版本各 10 轮。下表是**各轮分位数的中位数**，不是把所有样本混合重排。单位 µs。

| 场景 | P50 前 → 后 | P95 前 → 后 | P99 前 → 后 |
|---|---:|---:|---:|
| 稳定采样 | 195.5 → 197 | 207 → 210.5 | 229.5 → 234 |
| 新快照 | 771 → 767.5 | 815 → 821.5 | 865.5 → 869.5 |
| 排序点击 | 821 → 818.5 | 868 → 862.5 | 908 → 897 |
| 筛选 | 686 → 680 | 727 → 716 | 753.5 → 744 |
| 滚动 | 350.5 → 348 | 369.5 → 369.5 | 394 → 390.5 |

每版共 3,000 次稳态滚动，仍是一次滚动一次根与网格构建，表数据重建和格式化均为 0，末次点选均命中 PID 311。单轮滚动 P99 最高值分别为 431 / 515 µs。未复现 926 µs，不能断言尖峰原因或整体速度提升。

### GPUI 按压实验（未接入默认依赖）

仅在 Git 仓库提供的离线脚本 `.github/scripts/press.py` 在 dist 临时工作区复制已锁定的 GPUI 0.3.0，先跑原版，再只改 Div 的五处按压刷新。按压沿视图路径标脏，不发业务通知；焦点切换仍全窗刷新，无障碍开启、拖拽监听、分组按压或视图路径不唯一时保守回退。脚本不修改原工作区的 Cargo.lock、注册表或 SDK，独立编译缓存位于 dist/press-target。

64 行、300 次有效操作。原生 Div 与同一模板按钮的子树构建都是 38,400 → 600，切换两个按钮是 38,400 → 19,500，根均仍构建 600 次。普通模板容器与直接发布在两版都是根 300、子树 300。按压与取消、移出释放、键盘中断、嵌套焦点读取、双窗口共享实体、同一视图挂载两处和辅助功能激活均有断言。这不是默认构建提速，也不是实机输入延迟；仍需验证第三方缓存视图对隐式窗口状态的依赖。

```sh
cargo build --locked -p rui-core-probe --example cache --example store_heap
for mode in stable value height theme; do target/debug/examples/cache 64 3 "$mode"; done
target/debug/examples/store_heap
# 仅限 Git 检出，需预先缓存依赖；SDK 源码包不分发实验性 GPUI 补丁。
python3 -B .github/scripts/press.py
```

### 实窗点击与根构建分段

2026-12-25，macOS arm64，Release，GPUI 0.3.0。隔离探针只向自己的前台窗口发送带标记的 Quartz 左键按下及松开事件，测量从 **mouse down** 的系统事件时间戳到对应 Metal drawable 的 `presentedTime`。不计物理外设延迟，也不代表普通按钮在松开时的业务回调。窗口失焦整批作废，不能补帧或与实体移动样本合并。每个对照在独立进程正反各跑一次，每窗 30 帧去掉前 5 帧，50 个稳态样本/组。每帧带序号和主题检查。机器有并行构建负载，以下仅定位路径，不作为发布速度保证。

| 对照 | 事件至呈现 P50 / P95 (ms) | 进入处理至根函数开始 P50 (ms) | 根函数 P50 (µs) |
|---|---:|---:|---:|
| 普通 Rui | 26.653 / 29.260 | 2.375 | 12.5 |
| 选择器 + 保留视图 | 26.726 / 29.572 | 3.078 | 11.3 |
| 手写 GPUI | 24.995 / 27.358 | 0.099 | 4.9 |

另做一次独立对照，保持选择器、保留视图、Store 发布及窗口不变，`direct` 只在每次发布后额外通知已知的根视图。该批 `both`、`direct`、`native` 的事件至呈现 P50 分别是 26.750、20.545、20.560 ms，处理至开始构建 P50 分别是 5.334、0.080、0.069 ms。每个进程根构建 33 次、子构建 5 次（含初始及预热）。这说明通知时机值得优化，不能把整段等待归因于选择器计算。探针每次都改变可见值；通用 Store 还需要处理等值投影、多窗口和隐藏窗口，不能照搬无条件通知。根函数统计不含后续子视图、布局与 GPU；不同分位数不可相加。

在 Git 检出中使用全新输出目录：

```sh
python3 -B .github/scripts/presentation/build.py dist/metal-input
python3 -B .github/scripts/presentation/run.py quartz-click dist/press --binary dist/metal-input/r6-input
python3 -B .github/scripts/presentation/run.py quartz-dispatch dist/notify --binary dist/metal-input/r6-input
python3 -B .github/scripts/presentation/run.py quartz-dispatch dist/notify --report-only
```

`click` 模式单独采集手动点击，需操作者见证；不覆盖 R6 的 `manual` 移动模式。短测不计入正式门禁。自有进程以外不派发输入。主动切换窗口会中止采样。

### 滚动尾帧与桌面应用

`recovery --scroll-trace` 本次完成 4 × 120 次十万行滚动。480 次绘制的 P50 / P95 / P99 为 298.65 / 492.17 / 668.79 µs。最慢 24 帧的总耗时中，prepaint 占 47.71%，paint 占 29.97%，根构建占 5.84%（已包含在 request 中）。滚动阶段按持续时间加权的进程 CPU 为 12.94%（单核 100%），四段物理占用中位数的中位数为 106.52 MB。每段结束点击首行命中 120 / 240 / 360 / 480，对应兄弟组件值依次为 1 / 2 / 3 / 4。独立的 `--grid-pixels` 横向滚动 400 列后对照直接布局，在 1、1.25、1.5、2 倍缩放共 16 组图像中无像素差异。

独立启动探针从 Rust `main` 入口计至第一个有效的 Metal `presentedTime`，不含进程启动前的工作，未清系统缓存，不能当作冷启动。首帧回调时是否为前台单独记为 `first_key`。再等 1 秒，连续 3 秒要求窗口位于前台、可见、缩放不变且没有窗口内键鼠操作。CPU 来自 `getrusage` 用户态与内核态耗时之和除以实际采样时长，100% 为单核；内存为结束时的 `ri_phys_footprint`，不是峰值或 Rust 堆大小。Monitor 使用默认模拟数据而非系统进程。

分别统计 Rui 根构建、GPUI `Window::draw`、帧请求中跳过构建只重新呈现的分支，以及 Metal 渲染器入口。后两项不是新构建的次数，也不等于屏幕上成功显示的帧数。只在临时拷贝插桩；不修改 Cargo 缓存或 SDK 依赖。输出目录必须全新，失焦或有输入的记录不能补接为完整批次。

```sh
python3 -B .github/scripts/presentation/startup.py build dist/app-start monitor tint
python3 -B .github/scripts/presentation/startup.py run dist/app-start monitor tint --rounds 3
python3 -B .github/scripts/presentation/startup.py report dist/app-start monitor tint --rounds 3
```

本次复测未取得可比较的完整启动批次。分段探针的 Monitor 等待首帧超时，Tint 在开始静置采样时窗口既不活跃也不可见。此前单次采样的启动方式和编译负载不同，不拼成对照。探针构建目录独立于常规 `target/release`，避免开发者误启动自动退出的测试程序。

双窗口复测有一次完成前后台各 120 次滚动、关闭动画窗口并在最小化时发布十万次，隐藏期间没有额外绘制或构建；恢复时系统窗口已不再最小化，但 `isKeyWindow=false`，未能验证恢复后的点击。现在恢复操作先请求激活应用再激活窗口，和初次打开一致；复测首窗也有未获焦点的情况。未把本次诊断当作完整生命周期通过，未改变普通应用的激活策略。

## Rui Kit：内置图标体积

2026-12-25，新增离线编辑器预览后，`cargo build --locked --release -p cargo-rui -p rui-monitor` 分别生成 4,736,128 和 6,064,720 字节的 macOS arm64 可执行文件。按 Lucide 许可标记计数，开发工具包含 2,537 个条目；对照原始字节，Monitor 只有 arrow-down、arrow-up、arrow-up-down、chevron-down、chevron-right、search、x 共 7 个 SVG，合计 2,404 字节。文件总长不是新增功能的体积增量。

macOS arm64，客户端使用工作区相同的 Release 配置；不含 SDK、构建缓存或签名应用外壳。开发端的 Lucide 1.96.0 [目录](../crates/rui-kit/src/lucide.rs)为 1,435,454 字节，含别名共 2,537 个键。另有 [3,208 字节许可声明](../crates/rui-kit/LICENSE-Lucide)，分发内置图标时请一并提供。

固定一个独立应用的 20 个 `Icon` 槽位（`size={18.} color={0x123456}`）。基线全部使用同一个应用内的 `path="logo.svg"`；按顺序将前 1 或 20 个替换成不同的 `name="rui:…"`。三个构建都保留自有的 logo。扫描 Mach-O 中的 Lucide 标记和类名，并逐项对照原始 SVG 字节；用 `size -m` 取 `__TEXT,__const`。所有数字单位为字节。

| 命名图标数 | 检出的 Lucide SVG | SVG 字节合计 | Release 常量区 | Release 文件 | Debug 文件 |
|---:|---:|---:|---:|---:|---:|
| 0 | 0 | 0 | 690,176 | 5,115,696 | 53,739,648 |
| 1 | 1 | 352 | 690,496 | 5,115,696 | 53,739,648 |
| 20 | 20 | 8,395 | 699,008 | 5,115,696 | 53,756,160 |

本次 Release 增量落在原有段对齐空间内；文件大小相同不代表图标不占空间。Debug 第三组文件已增大。不同链接布局、平台和图标路径都会影响最终体积。上述按需行为针对 Kit 静态名称；应用自己放在 `src/assets` 的资源仍按整个目录嵌入。

复测使用的键依次为 `search settings house user bell copy check folder file plus minus x arrow-right arrow-left pencil trash calendar star heart upload`（均加 `rui:` 前缀）。[离屏绘制验证](../tests/consumer/examples/kit_icons.rs)另在空应用资源表下检查 1×、2× 结果。

控件迁移后，执行 `cargo build --locked --release -p rui-workbench -p rui-tint`，将两个 macOS arm64 二进制中的 Lucide 标记数和目录 SVG 原始字节逐项核对。工作台含 14 个图标（4,807 字节），色笺含 4 个（1,415 字节）。每个图形各出现一次，包括色笺中多处使用的 `rui:check`。这些数字仅指 SVG 数据，不是整个可执行文件的大小增量。Windows 标题栏未编入这两个 macOS 产物。

## Rui 核心：子节点与插槽

2026-12-25，基线 `5147d28`。用只依赖 Rui、rui-build 和测试用 GPUI 的[普通模板](../tests/core/src/Scene.rui)测量，不引用 Rui Kit、示例应用或虚拟列表。每次通知根组件都完整重建 128 个带键的行，检查每次恰好重建一次。单项是每行一个容器包静态文字，插槽是自定义 Frame 转发含行号的子容器，兄弟节点是每行两个子容器。三者均包括外层循环。

| 每次重建 | 堆请求次数：基线 → 优化 | 减少 | 请求字节：基线 → 优化 |
|---|---:|---:|---:|
| single | 680 → 550 | 19.1% | 143,984 → 137,816 |
| slot | 1,192 → 806 | 32.4% | 233,328 → 221,016 |
| siblings | 1,448 → 1,190 | 17.8% | 354,928 → 345,688 |

原来 `Children` 为每个非空静态子节点集合预分配 Vec，插槽和循环再经迭代搬到父级。现在内联一项，空父级可直接接管整个缓冲区；已有兄弟节点时仍按声明顺序追加。没有缓存视图、跳过渲染或改变重复键检查。内联会增大容器自身的存储，**减少的是分配请求，不是等比例降低 RSS、GPU 内存或绘制时间**。

Release、GPUI 测试窗口 400 × 400。先在同一个独立消费者中依次构建并保留两版二进制，按 ABBA、BAAB 交替执行；每版每场景 4 个进程，每进程预热 10 次、采样 100 次，各进程中位数相同。使用全进程 Rust 分配计数器，含 realloc 的新大小，不用于计时。移入工作区后再次复核候选的三组计数与字节数完全一致。

```sh
cargo tree --locked -p rui-core-probe --prefix none
cargo build --locked --release -p rui-core-probe --example children
for mode in single slot siblings; do target/release/examples/children "$mode"; done
```

跨版本复跑时，把 `tests/core`、`tests/support/heap.rs` 复制到基线，添加 `tests/core` 工作区成员，执行一次不带 `--locked` 的 `cargo tree -p rui-core-probe` 更新基线锁文件。分别使用独立 target 目录，保留基线的编译器和运行时。CI 检查依赖树不含 Rui Kit，不把这台机器的绝对分配次数作为跨平台阈值。

## Rui 核心：上下文共享与点击回放

2026-12-25，Apple M3，基线 `b1967ff`。同一个 [Rui 模板](../tests/core/src/RetainedRows.rui)挂载 64 个带键的[保留子组件](../tests/core/src/RetainedLine.rui)，不依赖 Kit。以前每次挂载边界都要复制当前上下文栈，即便该子组件能回放。现在同一作用域按需创建一份有序快照，由兄弟共享。普通 `provide` 仍要求重建，`provide_eq` 仍逐项比较；不缓存用户比较结果，不跨窗口共享。

### 父级更新

[分配探针](../tests/core/examples/cache.rs)，GPUI 测试窗口 400 × 1400。两份源码在独立 target 目录重编 Rui，使用同一份消费者。Release，ABBA、BAAB，每版每场景四进程，每进程预热 10 次，随后通知根 100 次。列出每次通知的 Rust 堆请求中位数，四轮一致。最后一列为两版每次实际子构建数。

| 条件 | 请求次数：前 → 后 | 请求字节：前 → 后 | 构建数 |
|---|---:|---:|---:|
| 1 行、1 层、输入不变 | 42 → 42 | 3,781 → 3,725 | 0 |
| 64 行、无上下文、输入不变 | 358 → 358 | 37,710 → 37,710 | 0 |
| 64 行、1 层、输入不变 | 423 → 360 | 43,878 → 37,774 | 0 |
| 64 行、3 层、输入不变 | 425 → 362 | 43,926 → 37,870 | 0 |
| 3 层、只改首行值 | 451 → 388 | 68,841 → 62,785 | 1 |
| 3 层、所有行的高度 Props 交替为 20 和 21 | 1,388 → 1,325 | 449,806 → 443,750 | 64 |
| 3 层、主题值变化 | 1,522 → 1,459 | 553,878 → 547,822 | 64 |

3 层稳定组预热后，开窗前后 Rust 存活分配增量从 1,405,224 降至 1,398,720 字节，差 6,504 字节；无上下文组也少 448 字节。各场景后续 100 次的存活字节净变化均为零。包含 GPUI、窗口和探针，不是缓存独占内存，也不是 RSS 或 GPU 内存。

### 输入路径

[输入探针](../tests/core/examples/cache_input.rs)对同一棵树、同一个 Store 做两种操作：直接发布，或在上方 GPUI Div 的 `on_click` 发布。计时从调用开始到新版末尾 canvas 的第一次 paint 回调，核对新值，不计系统输入、GPU 和屏幕呈现。无分配及回放探针的 Release，每进程预热 30 次再测 300 次，四进程的分位数再取中位数。

| 操作 | 基线 P50 / P95 (µs) | 优化 P50 / P95 (µs) | 两版根 / 子构建总数 |
|---|---:|---:|---:|
| Store 发布 | 146.5 / 182 | 146 / 169.5 | 300 / 300 |
| 模拟按下再松开 | 818 / 1,056 | 793 / 873.5 | 600 / 38,400 |

点击 P95 基线为 862–1,443 µs，优化版为 834–907 µs，范围重叠，不能认定有稳定延迟改善。另开 Debug 回放探针：直接发布回放 18,900 次，300 次因输入变化绕过缓存；模拟点击回放 0 次，请求回放后重建 38,100 次，另 300 次因输入变化绕过。GPUI 0.3.0 的 `elements/div.rs` 点击处理在按下和抬起调用 `window.refresh()`，`view.rs` 的回放条件要求 `!window.refreshing`。这不是 38,400 次 Props 变化。未绕过平台刷新，不能用直接发布的命中率代表鼠标交互。

```sh
# 跨版本时将 tests/core 复制到基线。分配、计时和回放分别运行。
cargo build --locked --release -p rui-core-probe --example cache --example cache_input
target/release/examples/cache 1 1 stable
for depth in 0 1 3; do target/release/examples/cache 64 "$depth" stable; done
for mode in value height theme; do target/release/examples/cache 64 3 "$mode"; done
for mode in publish click; do target/release/examples/cache_input "$mode"; done
cargo run --locked -p rui-core-probe --features binding-probe --example cache -- 64 3 value
for mode in publish click; do
  cargo run --locked -p rui-core-probe --features binding-probe --example cache_input -- "$mode"
done
```

## Rui 核心：普通容器点击

2026-12-25，Apple M3，基线 `4c0ad99`。沿用上面的 64 行、3 层上下文、首行值变化场景，为[输入探针](../tests/core/examples/cache_input.rs)增加一个真正由 [ClickTarget.rui](../tests/core/src/ClickTarget.rui) 编译的点击入口。两版都使用同一个探针。GPUI 测试窗口、Release，按 ABBA、BAAB 交替，四进程各预热 30 次再测 300 次，取各进程分位数的中位数。构建数为每进程 300 次操作的总和，逐次检查新值。

| 入口 | 之前 P50 / P95 (µs) | 之后 P50 / P95 (µs) | 根构建 | 保留行构建 |
|---|---:|---:|---:|---:|
| 模板 div onClick | 755 / 764.5 | 138.5 / 139.5 | 600 → 300 | 38,400 → 300 |
| 手写 GPUI Div on_click | 756 / 765 | 754 / 762 | 600 → 600 | 38,400 → 38,400 |
| 直接发布 Store | 136 / 137.5 | 137.5 / 138.5 | 300 → 300 | 300 → 300 |

单独开 Debug 回放计数，模板入口由 0 次回放、38,100 次请求回放后重建变为 18,900 次回放、0 次请求回放后重建。两版另有 300 次因值改变而绕过缓存。**上表是模拟输入到 CPU paint 回调，不是物理输入到显示延迟**。收益取决于可回放子树的数量，并非所有点击都能提速相同比例。

[普通容器](../crates/rui/src/elements/click.rs)沿用 GPUI 的布局、裁剪和命中测试，用原元素 ID 存放按压状态，松开时先在捕获阶段清除按压，再由冒泡阶段调用当前回调。不因记录按压而请求整窗刷新。命令、拖放、原生样式变换、滚动容器、辅助功能激活时仍使用原生交互。按钮保持原生按压、键盘和焦点语义。其他元素或输入模式切换触发的整窗刷新仍然有效。

[回归测试](../tests/core/src/click.rs)覆盖外部释放、右键、嵌套冒泡和阻断、按下期间回调换绑、键重排、卸载重挂、原生交互切换以及 Store 更新。另用[可见窗口](../tests/core/examples/click_window.rs)将 GPUI 事件直接派发给 [State 模板](../tests/core/src/ClickScreen.rui)，检查前台可见性、焦点保持、按压取消、行高变化和子树卸载重挂；不模拟物理设备。

macOS Debug 和 Release 的 11 步检查均通过。按下后移出释放，根和行均未重建。随后 10 次点击各重建一次根：头 6 次各构建 1 行，第 7 次行高 20 → 24 构建 8 行，第 8 次卸载构建 0 行，第 9 次重挂构建 8 行，第 10 次恢复到 1 行。每步按下和松开后检查焦点。

```sh
# 跨版本复跑：将本次的 src/ClickTarget.rui 和 examples/cache_input.rs 放到基线 tests/core 对应位置。
cargo build --locked --release -p rui-core-probe --example cache_input
for mode in template click publish; do target/release/examples/cache_input "$mode"; done
cargo run --locked -p rui-core-probe --features binding-probe --example cache_input -- template
cargo test --locked -p rui-core-probe --lib
# 需要可见的交互桌面，确保测试窗口在前台且未激活辅助功能。
cargo run --locked --release -p rui-core-probe --example click_window
```

## R6：选择器、原生回放与手写 GPUI

2026-12-24，Apple M3，macOS arm64，Release。[五组可见窗口](../tests/consumer/examples/epochs.rs)共用同一布局、十二行内容、动态序号和主题切换。plain 订阅完整 Store，select 仅订阅序号与主题，retain 仅增加保留边界，both 同时开启两项。native 用手写 GPUI Entity、显式 notify 和原生缓存，实现相同的可见输入判断。它不经过 Store；这不是五种相同数据层的微基准。

每进程一个新窗口，启动后预热 20 次。随后发布 120 次，其中 30 次只改不可见字段；再连续改变可见值 90 次。验证本次构建使用的序号、主题及可见性，未比对像素。每阶段用 GPUI 直方图相减排除前一阶段。首次矩阵有部分窗口不可见，系统锁屏后也有补测失败；整批排除。恢复可见后重新完整跑两正两反四轮，共 20 个新进程，全部通过。每个数取四次单进程结果的中位数，P50 / P95 是各进程分位数的中位数，并非混合所有帧重新计算。每组事件阶段至少 360 次有效绘制，可见变化阶段均为 360 次绘制。

| 模式 | 120 次发布：根构建 / 子构建 | 90 次可见更新：子构建 | 可见更新 draw P50 / P95 (µs) | 活跃 / 空闲 MB |
|---|---:|---:|---:|---:|
| plain | 120 / 120 | 90 | 217.5 / 389 | 95.13 / 41.07 |
| select | 90 / 90 | 90 | 180 / 303 | 93.72 / 39.87 |
| retain | 120 / 8 | 7 | 173.5 / 273 | 93.68 / 39.82 |
| both | 90 / 8 | 7 | 155.5 / 250 | 93.23 / 39.36 |
| native | 90 / 8 | 7 | 134 / 206.5 | 93.38 / 39.35 |

连续可见变化阶段，both 每轮都实测到 83 次已绘制边界回放，重建 7 次，与手写 GPUI 的子构建次数一致。换主题会强制重建，下一次尝试缓存也可能需要重新填充。没有人为固定通知次数，普通模式事件阶段 480 次发布合计绘制 451 次；GPUI 仍可能合并。取可见阶段定期采样的进程物理占用中位数，结束 2.3 秒后再看空闲值。短测没有证据支持稳定降低常驻内存或比手写原生更快：both 的四轮绘制 P95 分别为 219、281、213、535 µs，native 为 239、298、172、174 µs。编译任务和系统负载并未隔离。这里是窗口绘制而非[物理输入到 Metal 呈现延迟](r6-acceptance.md)；不会由这组结果扩大默认优化。

[滚动及恢复探针](../tests/consumer/examples/recovery.rs)另开一个真实窗口，10 万行中向下滚动 320 个行高。前后点同一位置，业务键从 0 变为 320。实测 316 次绘制，P50 / P95 为 522 / 1098 µs。隐藏本测试应用后发布一万次，隐藏期构建为 0，恢复后无需额外写入就显示 10000。双窗口 12 秒复测收到最终值 3000、12，构建 361、18 次；投影场景另跑两组正反对照，四次均通过。脚本只向测试窗口分发事件，未向系统注入输入。

复跑（在 Git 仓库根目录，保持桌面可见，输出目录须不存在）：

```sh
cargo build --release --locked -p rui-consumer-tests --features binding-probe,profile-updates --example epochs --example recovery
target/release/examples/recovery
python3 .github/scripts/epochs.py dist/epochs-new
python3 .github/scripts/epochs.py dist/epochs-new --report-only
```

脚本按两正两反执行，复算阶段检查文件、模式、阶段次序、样本数和可见性。启动记录的是启动期绘制次数而非首屏延迟；构建数与选择器调用数均不是框架通知数。隐藏恢复探针在工作线程发布后同步 join，验证快照与恢复语义而非 UI 等待时延。不要求强制重绘，不将未绘制的声明算作缓存命中。单独测某组可直接运行 `target/release/examples/epochs both`。同站点主题、重排事件、回放时恰有写入、同一效果周期 100 次 draw、旧快照回收由[运行时断言](../crates/rui/src/store/tests.rs)、[转发用例](../tests/consumer/tests/forward.rs)和[状态与焦点用例](../tests/consumer/src/projection/tests.rs)另测；这些测试不计入实窗样本。

## 自动文字绑定

2026-12-24，macOS arm64，Release。[可见窗口驱动](../tests/consumer/examples/bindings.rs)从同一份 [AutoReadout.rui](../tests/consumer/src/AutoReadout.rui) 生成默认与关闭优化两版。每个进程打开一个窗口，初始化等待一秒，每隔 50 ms 调用生成的事件回调，每阶段另等 160 ms。没有模拟物理点击。探针仅在测试构建中启用，对照版记录内联文字构造，默认版记录文字实体的 Render 与通知目标。显示值来自构建时的字符串，不是屏幕像素比对。

最后一次完整对照，三列构建数依次为计数、分支读数、异步状态：

| 阶段 | 关闭优化 | 默认 | 默认版文字实体通知 |
|---|---|---|---:|
| 无关写入 20 次 | 21、21、21 | 0、0、0 | 0 |
| 等值切换 1 次，再写旧分支 8 次 | 9、9、9 | 0、0、0 | 0 |
| 写当前分支 4 次 | 4、4、4 | 0、4、0 | 4 |
| 计数 30 次 | 30、30、30 | 30、0、0 | 30 |
| 回调内修改后撤回 10 次 | 10、10、10 | 0、0、0 | 0 |
| 切回左侧，再写右侧 4 次 | 5、5、5 | 0、1、0 | 1 |
| 两次异步返回同一文案 | 2、2、2 | 0、0、1 | 1 |

共 80 次操作，默认版 36 次文字通知。两版计数阶段均记录到 30 次 GPUI 绘制，最终值均为 `30 / 8 / 完成`。前两轮完整对照中，默认版计数阶段分别构建了 31、1、1 和 30、0、0 次，但这两轮都只通知了计数实体 30 次。窗口还可能因其他原因刷新，不能用通知数保证实际绘制数。另一次普通版在无关写入阶段未通过有效性检查，中止并排除该对，补上可见性、值和通知分项诊断后整对复跑通过。这里没有测内存、延迟或与手写原生实现的速度差。

```sh
cargo test --locked -p rui-consumer-tests --features binding-probe --test bindings
cargo run --release --locked -p rui-consumer-tests --features binding-probe,profile-updates --example bindings -- --plain
cargo run --release --locked -p rui-consumer-tests --features binding-probe,profile-updates --example bindings
```

保持测试窗口可见。辅助功能激活时框架避开视图缓存，此驱动不接受该状态作为缓存对照。适用范围见[自动局部文字更新](components.md#自动局部文字更新)。

## 复杂组件与增量更新

2026-12-24，macOS arm64、Release。[同一可见窗口驱动](../tests/consumer/examples/projections.rs)顺序运行八个独立进程，顺序为 A B B A / B A A B，全部通过可见性、回调目标、异步结果和数据检查。A 是[普通组件](../tests/consumer/src/ProjectionPlain.rui)，B 是[投影组件](../tests/consumer/src/Projection.rui)加 Memo、固定高子树复用和单行替换。两者都使用持久 Store、动态宽度、插槽、5/6 行带键循环、10,000 行虚拟列表和同样的初始数据。这是组合对照，不能把全部差异归给其中一个 API。

```sh
cargo build --release --locked -p rui-consumer-tests --features profile-updates,binding-probe --example projections
target/release/examples/projections --plain  # A
target/release/examples/projections          # B
```

各进程预热 900 ms，调用生成的事件回调 47 次，间隔 65 ms，另有两次异步完成。每阶段再等待 120 ms，检查构建时观测到的值，不做像素比较。下表是每种模式四个进程的范围，不是合并分位数。

| 指标 | 普通 A | 组合 B |
|---|---:|---:|
| 内容组件构建 / 插槽求值（每项） | 47–48 | 24 |
| 被 Memo 包裹的示例函数求值 | 47–48 | 9 |
| 带键循环行表达式求值 | 241–246 | 71 |
| 无关写入 12 次时的内容构建 | 12–13 | 0 |
| 非活动分支写入 8 次时的内容构建 | 8 | 0 |
| 活动分支写入 8 次时的无关行求值 | 40 | 5 |
| 万行列表编辑一次的同步派发 | 2.086–6.751 ms | 0.040–0.062 ms |
| 47 次同步派发的 P95 | 54.8–119.3 µs | 59.0–75.0 µs |
| GPUI 绘制次数（含启动） | 50–51 | 27 |
| GPUI 绘制 P95 | 0.953–1.129 ms | 1.242–2.320 ms |
| GPUI 失效到呈现 P95 | 8.986–9.322 ms | 9.011–9.609 ms |
| 停止操作 3.5 秒后的物理占用 | 45.12–46.37 MB | 42.96–43.52 MB |

B 仍执行 49 次投影比较，发出 24 次实例通知。等值切换后写旧分支不触发通知；同文案更换事件目标仍更新捕获。12 次动态尺寸与行数变化两版都执行 66 次循环行表达式；切回稳定输入时 B 仍构建了一组 5 行。初测若让根组件每次生成新的默认 Store，活动分支写入会执行 40 次行表达式，因为数据来源真的变了。复用来源后两版才可比较。

**少画不等于每帧更快。** B 的绘制 P95 反而更高。样本数和启动绘制占比不同，不能证明延迟改善。探针没有注入鼠标事件，不是点击到屏幕的耗时。Memo 函数是计数用恒等函数，不代表业务计算加速。编辑对照包含 A 重新生成全部记录与 B 按键替换，不含后续绘制；另见[数据层单行替换实测](data.md#单行替换实测)。内存来自 `ri_phys_footprint` 的末次采样，不代表持续运行或所有应用都节省内存。

## 双窗口字段订阅

2026-12-23，使用本页所列设备和 Release 配置。保持两个窗口可见，不操作鼠标或切换桌面。下列命令分别启动独立进程，完成后自动退出，默认推送 15 秒，这里设为 30 秒。

```sh
export RUI_SAMPLE_SECONDS=30
cargo run --locked --release -p rui-consumer-tests --example updates --features profile-updates -- --broad
cargo run --locked --release -p rui-consumer-tests --example updates --features profile-updates
```

[基准程序](../tests/consumer/examples/updates.rs) 用相同的 [Readout.rui](../tests/consumer/src/Readout.rui) 与 [Rust 投影](../tests/consumer/src/subscription.rs)；两个窗口各有自己的树视口，共用同一份 100,000 个叶节点的不可变快照。两个模式都用新运行时和相同的 GPUI 缓存机制。唯一变量是选择整个三元素数组（`--broad`）还是各自选择一个显示字段。每种模式各运行一次。计数是两窗口分别执行模板的次数，不是刷新率。

| 阶段 | 整模型：高频 / 低频 | 按字段：高频 / 低频 |
|---|---:|---:|
| 初始构建与预热 | 2 / 2 | 2 / 2 |
| 只变第三个字段，100 次，间隔约 10 ms | 33 / 100 | 0 / 0 |
| UI 线程连续发布 10,000 次，只有高频显示值变化 | 1 / 1 | 1 / 0 |
| 后台 250 Hz × 30 秒，高频值逐次变化，低频值每秒变化一次 | 900 / 4,934 | 901 / 30 |
| 停止发布，静置 3.2 秒 | 0 / 0 | 0 / 0 |

两组最终显示用值均为 7,500 / 30；`passed=true` 校验可见性和突发、持续推送后的最终值，不作为跨机器性能阈值。没有测试真实键盘或鼠标输入（`inputs=0`），不是滚动测试。两个窗口的激活状态和系统调度可能不同，应对照同一位置的窗口，而非用两个窗口互相比帧率。

| 指标 | 整模型 | 按字段 |
|---|---:|---:|
| 高频窗累计 GPUI draw 次数；耗时中位数 / P95 | 936；520 / 900 µs | 904；464 / 712 µs |
| 低频窗累计 GPUI draw 次数；耗时中位数 / P95 | 5,037；178 / 303 µs | 32；490 / 1,074 µs |
| 仅无关字段变化结束时的进程物理占用 | 128.81 MB | 66.82 MB |
| 持续推送期间占用中位数（每组 29 个约秒级样本） | 132.32 MB | 123.78 MB |
| 停止后静置 3.2 秒的占用 | 74.35 MB | 70.68 MB |

GPUI profiler 的直方图、draw 次数和输入计数为**该窗口启动以来的累计值**，只有 builds 按阶段清零。低频窗少做了大量工作，但剩余单次 draw 的 P95 并未变快。macOS 进程占用按 `ri_phys_footprint` 十进制 MB 统计，包含两个窗口、图形资源、数据和分析工具；其他系统不输出该内存指标。活跃渲染仍有成本，本次短测不能证明长期内存无增长。分析器仅由该消费者的可选 feature 开启。

## 模板生成

```sh
cargo test --locked --release -p rui-build --lib template_build_cost -- --ignored --nocapture
```

[构建基准](../crates/rui-build/src/pipeline_tests.rs)计时从发现目录到写完生成物，不含 Cargo 启动、依赖构建、rustc、最终链接。工作台取当时的 5 个模板（约 27 KiB），每次只给 History 增加一个空格；千模板组每次只改 Item0 的文字。每组首次输出单独测一次，接着未改和改动各测 21 次。以下单位均为毫秒。

| 负载 | 仅跳过相同写入 | 逐组件复用 |
| --- | ---: | ---: |
| 工作台，未改 | 34.08 / 34.25 | 2.16 / 2.24 |
| 工作台，改一项 | 34.40 / 34.55 | 4.02 / 4.18 |
| 1,000 个小模板，未改 | 302.36 / 305.73 | 41.41 / 42.42 |
| 1,000 个小模板，改一项 | 303.96 / 305.17 | 41.73 / 42.74 |

首次输出：工作台 61.93 → 38.63 ms，千模板 401.66 → 396.11 ms。首次无缓存，单样本不用于推断加速。未改和单改仍需遍历目录、读源码、校验已有 Rust 与映射；并非常数时间。这里测的是优化后的**测试程序**，不能把这些比例套用到默认 Cargo 构建脚本。

摘要和缓存初始化单测：Release 测试程序 1,870,128 字节，2.40 / 3.94 ms；开发时的 Debug 测试程序 9,695,824 字节，48.87 / 49.35 ms。Debug 下 Starter 整体重跑中位数仅约 22 ms，故[小工程跳过指纹计算](architecture.md#批量构建与写入)。Starter 单模板在当前 Release 路径未改 6.39 / 7.33 ms、修改 6.44 / 6.47 ms，均未启用缓存。自定义 `build_with` 也不复用组件。

## 开发轮询

```sh
cargo test --locked --release -p cargo-rui --bin cargo-rui poll_cost -- --ignored --nocapture
```

[轮询基准](../crates/cargo-rui/src/dev/live/polling.rs)对稳定目录读取并比较，预热 5 次、采样 100 次。普通 dev 检查源文件时间和长度、读取 SVG 字节；live 还读取模板和其他受监控源码内容。单位为微秒。

| 目录 | dev | live |
| --- | ---: | ---: |
| 工作台 | 75.5 / 80.1 | 172.7 / 182.1 |
| 1,000 模板 + 100 SVG | 3,034.3 / 3,635.4 | 13,670.8 / 13,909.4 |

大目录 live P95 占 300 ms 轮询间隔的 4.64%。这是一次读取及比较的墙钟耗时占比，不是 CPU 利用率或保存到显示的延迟。当前保留轮询，未引入文件事件依赖。

## 普通列表与虚拟列表

```sh
for n in 100 10000 100000; do
  for mode in data virtual each; do
    if [ "$n:$mode" = 100000:each ]; then continue; fi
    RUI_ROWS=$n RUI_LIST=$mode cargo test --locked --release -p rui-consumer-tests --lib list_cost::list_cost -- --ignored --exact --test-threads=1 --nocapture || exit 1
  done
done
```

**十万行普通列表单独运行**，本机测试进程峰值约 1.1 GiB；内存紧张时不要执行。每个组合使用独立测试进程。若要测峰值，先用 `cargo test --release --locked -p rui-consumer-tests --lib --no-run` 得到测试二进制路径，将环境变量传给 `/usr/bin/time -l` 和该二进制（不用 Cargo 包裹），参数为 `--ignored --exact list_cost::list_cost --test-threads=1 --nocapture`。macOS 的 maximum resident set size 以字节计，含整个测试进程，不是增量内存或泄漏量。

```sh
RUI_ROWS=100000 RUI_LIST=each cargo test --locked --release -p rui-consumer-tests --lib list_cost::list_cost -- --ignored --exact --test-threads=1 --nocapture
```

[消费模板](../tests/consumer/src/ListBench.rui)用相同的确定性乱序业务 ID 和单列文字，排序后传入 `Rc<Vec<Row>>` 或 `Rows`，根参数克隆不复制数据。先单独计时生成、按 ID 稳定排序和 `Rows::new`（含收集、校验、建立索引），每项预热一次、采样 21 次，单位毫秒。

| 行数 | 生成 | 排序 | 创建快照 |
| ---: | ---: | ---: | ---: |
| 100 | 0.0095 / 0.0099 | 0.0046 / 0.0049 | 0.0082 / 0.0102 |
| 10,000 | 0.9032 / 0.9337 | 0.9285 / 0.9532 | 0.9047 / 0.9409 |
| 100,000 | 8.5910 / 8.6373 | 11.0796 / 11.2106 | 8.5142 / 8.9951 |

[交互基准](../tests/consumer/src/list_cost.rs)使用 GPUI 测试平台，400×256 逻辑像素、32 像素行高。开窗含挂载和一次初绘，单样本。之后交替强制重绘、派发滚轮事件下移一行，丢弃首轮后各计 21 次；每次断言根只渲染一次，计时外点击验证从第 1 行移到第 23 行。两种列表的样式、可访问性和事件绑定并非完全相同。结果只描述这两个实际模板的 CPU 构树、布局和场景生成，使用测试文字系统，**不是原生文字排版、Metal 提交、屏幕帧率或端到端输入延迟**。

| 行数 / 模式 | 开窗 ms | 强制重绘 ms | 滚动一行 ms | 峰值 RSS 字节 |
| --- | ---: | ---: | ---: | ---: |
| 100 / each | 0.731 | 0.3267 / 0.3294 | 0.3387 / 0.3400 | 14,483,456 |
| 100 / virtual | 0.525 | 0.0633 / 0.0670 | 0.0700 / 0.0748 | 13,434,880 |
| 10,000 / each | 85.914 | 35.9947 / 43.5558 | 36.1044 / 41.4687 | 135,823,360 |
| 10,000 / virtual | 0.281 | 0.0643 / 0.0678 | 0.0716 / 0.0746 | 16,318,464 |
| 100,000 / each | 617.514 | 400.0700 / 415.1581 | 409.8043 / 418.3568 | 1,181,777,920 |
| 100,000 / virtual | 0.258 | 0.0623 / 0.0651 | 0.0695 / 0.0772 | 37,289,984 |

对于大量等高文本行，使用 [VirtualList 或 Table](data.md)，不要在渲染函数里反复生成数据。虚拟化省掉屏幕外行元素的构造，不省掉数据本身。上表测于共享排序视图引入之前，使用未排序索引的普通快照。

## 工作台三列排序

```sh
cargo test --locked --release -p rui-workbench sort_cost -- --ignored --nocapture
```

[排序基准](../examples/workbench/src/sort_cost.rs)使用工作台实际 10,000 条记录。每种方案预热一次后测 21 次，从收到请求到得到新快照，不计旧视图释放及重绘。重新生成和深拷贝都需排序并重建 ID 索引；共享方案从原始快照调用 `Rows::sorted_by`，只重排位置并生成反向位置表。单位毫秒。

| 列 | 重新生成 | 深拷贝 | 共享原始行 |
| --- | ---: | ---: | ---: |
| 编号降序 | 2.5624 / 3.8967 | 1.6271 / 1.6732 | 0.1611 / 0.1740 |
| 来源升序 | 2.5037 / 2.5293 | 1.9407 / 1.9571 | 0.5139 / 0.5202 |
| 批次升序 | 2.1886 / 2.2004 | 1.6273 / 1.6403 | 0.1497 / 0.1500 |

[工作台](../examples/workbench/src/DataDesk.rui)现只在初始化和条数变化时生成数据。切换列从原始视图稳定排序，不沿用前一次排序作为等值项顺序。当前负载未显示需要后台排序；更大的数据或昂贵比较器应单独测量。

## 多窗口与状态回收

```sh
cargo test --release --locked -p rui-consumer-tests --lib lifecycle::repeated_window_lifetimes -- --ignored --exact --nocapture --test-threads=1
```

[生命周期专项](../tests/consumer/src/lifecycle.rs)在一个 GPUI 测试应用里保留一个基准窗口，每轮同时打开列表与任务窗口，重排、删除并恢复行，正常完成一次任务，显式取消一次，再在任务未完成时关闭窗口并投递迟到的结果。每轮核对只剩最初窗口、两个弱根句柄都已失效、三次挂载与三次释放配平，只有正常结果写回。200 轮共关闭 400 个测试窗口，所有断言通过。

macOS 每 20 轮通过 `ps` 读取测试进程 RSS（KiB）：12,992、13,040、13,056、13,104、13,120、13,152、13,168、13,184、13,184、13,184。首末测点相差 192 KiB，最后三个测点持平。本次没有观察到持续增长，不能据此排除实际系统窗口、字体缓存或 GPU 资源泄漏。

## 新增进程表格与多源订阅回归

2026-12-24，Apple M3，Release。[进程观察](data.md#进程观察)的 1,000 行模拟记录按 CPU 降序，每轮先给变化的数据生成新表，再只改采样序号、沿用同一不可变数据引用。预热 10 轮，随后 100 对。新数据准备的 P50/P95 为 0.518/0.882 ms；仅状态变化读取 Memo 为 42/125 ns。后者只测缓存查找与快照句柄复制，不能与完整排序视为同一工作，也不是输入或绘制延迟。

[Store 回归](../crates/rui/src/store/tests.rs)中 A 更新一次不改变投影，B 再连续更新八次且投影也相等。修复前两者选择器分别被检查 9、8 次，修复后为 1、8 次。仅在所有选择器相等时推进本次读到的版本；比较期间发布的下一版仍需检查。这是 GPUI 测试平台上的精确计数，不代表真实窗口帧率。

## 可见行与进程表格复用

相对 `682e11c`，在 GPUI 测试平台预热后逐次刷新父级，分别统计以下两个位置的构建次数：

- [万行虚拟列表](../crates/rui-kit/src/data/viewport/tests.rs)显示前三行，只修改索引 5000 共 100 次，列表体构建从 100 次降到 0。相同断言也覆盖 Table。滚动到该行后检查内容是第 100 版，点击由最新回调处理。可见内容或业务键改变不能沿用旧画面；定高测量优化后，已滚出视口的第 0 行不再单独触发重建。
- [进程观察](../examples/monitor/src/interaction.rs)依次发布 10 次相同数据和 10 次采样错误，状态序号逐次更新，网格构建从 20 次降到 0。筛选后再发布 5 次相同数据仍为 0，随后点击 PID 列能切换排序。这里使用显式固定高度边界，不是编译器自动推断。每次数据都变化时不能据此推断有相同收益。

拆分后的 `table_cost` 用同样的 1,000 行模拟数据复测两次。生成新表 P50/P95 分别为 0.536/0.889 ms 和 0.426/0.444 ms；两次复用均为 42/84 ns。这里不含后台比较、布局和绘制，不能用来推算整窗 CPU 或内存节省。

另在 macOS Metal 离屏窗口用 640×540 逻辑尺寸依次检查 100%、125%、150%、200%、100% 缩放和键盘导航。筛选框放在网格之外后，Tab、Shift-Tab、Enter 可打开底部说明。与拆分前相比，125% 和 200% 下状态与说明区垂直位置有 1 个物理像素差异。离屏缩放不代替真实跨屏验证。

```sh
cargo test --locked -p rui-kit --lib data::viewport::tests
cargo test --locked -p rui-monitor interaction::
cargo test --locked -p rui --lib reverse_tab_leaves_retained_editor
```

## 行索引内存对照

2026-12-24，Apple M3，macOS arm64，Release。A 用 `664645e` 的 `HashMap<String, usize>`，B 的索引只保留源行号，复用行里的 ID，并根据迭代器长度下界限量预分配。两边使用同一版[分段探针](../tests/consumer/examples/recovery.rs)。这里测的是两项合并后的净效果，不把差值全归给字符串。

**无窗口。** 每组按 AB、BA 交替，两个版本各 8 个独立进程，取进程间中位数。100,000 行，每行一列。短 ID 为十进制序号，长 ID 加 `workspace/project/collection/records/` 前缀。数据增量为建表后减建表前的 `ri_phys_footprint`（十进制 MB），含分配器和可能尚未回收的临时内存，并非精确堆大小。建表含数据生成。采样后才生成查询串，每轮以步长 7919 取模访问全部键各一次，预热 1 轮、计时 11 轮取中位数。

| 场景 | 数据增量 A → B（MB） | 含生成建表 A → B（ms） | 十万次命中 A → B（ms） |
|---|---:|---:|---:|
| 短 ID | 24.30 → 14.96 | 15.00 → 10.13 | 3.85 → 5.13 |
| 长 ID | 34.07 → 21.50 | 24.27 → 17.21 | 6.39 → 8.32 |

短 ID 数据增量减少约 38%，**不是整个窗口减少 38%**。按键查找多访问行页以验证完整 ID，批量命中变慢。表格按 ID 定位选中项，绘制按位置访问；大量随机查询的业务应另测。没有测未命中的吞吐量。

**可见窗口。** 同下节滚动负载，开窗前采样建表增量；现版另在开窗约 2.3 秒和隐藏约 2.3 秒各采一个点。只取连续 ABBA 四次完整运行，滚动和停滚取各自阶段中位数。未锁定焦点，不做 CPU 或绘制速度排名。

| 版本 | 滚动前台采样 | 建表增量 MB | 滚动 MB | 停滚 MB | 隐藏 MB |
|---|---:|---:|---:|---:|---:|
| A | 289/320 | 24.20 | 114.43 | 60.83 | 61.08 |
| B | 0/320 | 14.94 | 103.94 | 50.84 | 51.20 |
| B | 0/320 | 14.97 | 106.79 | 53.33 | 53.69 |
| A | 320/320 | 24.15 | 112.12 | 58.66 | 58.98 |

四次停滚观测期均为零绘制，点击命中键 320。隐藏后发布 10,000 次均未构建，恢复读到最新值。开窗单点在 48.38–110.82 MB 间波动，不能当作稳态基线。

**图形分类。** 另取每版一次完整运行，在进程启动约 5 秒（滚动）及 11.8 秒（停滚）使用 `footprint -f bytes -w -p <探针PID>`。只加总 Dirty 列的 `Owned physical footprint (unmapped) (graphics)`、`IOAccelerator (graphics)` 和 `IOSurface`。两版该合计均为 59.16 → 6.49 MB；总占用分别为 A 112.36 → 58.61 MB、B 104.07 → 50.99 MB。分类已包含在总量中，不能再次相加，其他类别也不能都归为 Rust 堆。该样本表明停滚后的主要回落来自图形相关类别，不是行数据被释放；不证明所有设备的 Metal 固有成本相同。

复跑时在两套独立工作树使用同一版探针，先各自编译，再交替启动二进制。窗口必须检查日志的 `restored=true value=10000 passed=true`，不以退出码代替。

```sh
cargo build --release --locked -p rui-consumer-tests --features profile-updates --example recovery
target/release/examples/recovery --rows-only
target/release/examples/recovery --long-ids
target/release/examples/recovery
```

### 连续开窗、最小化和关闭

在 B 上追加 `target/release/examples/recovery --cycles`，同一进程连续五轮。每次重新生成十万行，核对窗口可见且已构建，再请求系统最小化。2.3 秒后同步发布一万次，之后每 100 ms 采样一次，共十次。五轮均保持不可见，发布至观测结束没有新增根构建或窗口绘制。观测期 CPU 依次为 0.17%、0.16%、0.20%、1.95%、0.98%（不含发布循环）。零绘制不代表进程完全不使用 CPU。

关闭 2.2 秒后，五次 GPUI 窗口列表均为空，根 Props 中的独占标记均已释放。进程占用依次为 45.22、46.06、46.12、47.19、48.28 MB。后四次建表增量为 0、0、0、0.92 MB，说明该进程的高水位不能用于估计每份数据的实际大小。未观察到每次增加一整份表的占用，但末次比首次高 3.06 MB；这不是长期无泄漏证明，也不能据此判定泄漏。复跑须检查五轮记录和末行 `cycles_passed=true`。

### 空窗口与十万行的释放对照

2026-12-24，在 `7cd88c9` 上增加[离屏探针](../tests/consumer/examples/support/churn.rs)，Apple M3、macOS、Release。六个独立进程，每个进程从头创建、更新、关闭 1,000 个 400×320 的 1× 测试窗口。空白组保留同样的 Rui 根和 Store，单文本组只显示更新序号，列表组另建十万行。均使用 Apple 文本系统；`text` 没有 GPU 渲染器，`metal` 还用 Metal 离屏绘制并校验回读尺寸，列表额外检查首行非空。每轮都验证更新值、关闭后根参数的弱引用失效和窗口集合为空。

| 模式 | 内容 | 每轮关闭后在用堆减少中位数 MB | 关闭态在用堆变化 MB | 关闭态进程物理占用变化 MB |
|---|---|---:|---:|---:|
| text | 空白 | 0.268 | +0.082 | +0.082 |
| text | 单文本 | 0.313 | +0.297 | +0.295 |
| text | 十万行 | 15.398 | +0.033 | −0.033 |
| metal | 空白 | 0.835 | +0.383 | −1.442 |
| metal | 单文本 | 0.889 | +0.372 | +0.885 |
| metal | 十万行 | 15.970 | +0.198 | −0.115 |

前一列是每轮打开减关闭，后两列是第 1,000 轮关闭后减第 10 轮关闭后，十进制 MB。在用堆来自 Darwin `malloc_zone_statistics` 汇总所有区的 `size_in_use`，含系统库，不是分配器保留容量或单独的 Rust 堆。关闭后测量在该轮的 autorelease pool 释放之后。进程物理占用是 `ri_phys_footprint`，两种指标不可相加。

列表组没有逐轮累积整份行数据。另有[双窗口回归](../crates/rui-kit/src/data/rows_tests.rs)直接检查共享同一批行的原序和排序视图：关闭排序窗口只释放排序映射，关闭最后窗口后索引、存储和全部 769 个行对象的弱引用均无法升级。上述结果不代表进程长期零增长。离屏不包含真实 AppKit 窗口、最小化动画或显示缓冲队列，不能解释上节实窗首尾的全部差额。

```sh
cargo build --release --locked -p rui-consumer-tests --features metal-probe --example recovery
for backend in text metal; do
  for data in empty label rows; do
    target/release/examples/recovery --offscreen "$backend" "$data" 1000 || exit 1
  done
done
```

2026-12-24 同机补测：空窗口和十万行窗口各自一个 Release 可见进程，各五轮。每轮先确认可见，再最小化并发布一万次；十轮均无新增根构建和绘制，关闭后窗口列表为空且独占标记释放。取每轮十次最小化采样的中位数，再取五轮中位数：

| 窗口 | 最小化期间 CPU（不含发布循环） | 最小化占用 | 关闭后 2.2 秒 | 首次 → 第五次关闭 |
| --- | ---: | ---: | ---: | ---: |
| 空 | 0.18% | 31.54 MB | 29.95 MB | 29.23 → 30.28 MB |
| 十万行 | 0.24% | 51.30 MB | 48.40 MB | 47.65 → 50.55 MB |

同进程关闭后仍有约 18 MB 的中位差。窗口和业务所有者释放不等于进程把页还给系统。未发现每轮叠加一整份表的现象，也未证明长期无泄漏。此处测的是最小化而非持续滚动，不和活动监视器单张截图比较。

在可见桌面分别启动 `recovery --empty-cycles` 和 `recovery --cycles` 才是原生对照。失败或不可见时探针显式返回非零，仍须核对输出完整性。

## 十万行窗口的滚动与停滚

在 `a09d88c` 的[恢复探针](../tests/consumer/examples/recovery.rs)上增加分阶段采样。macOS、Release、400×320 逻辑像素、1×。每轮新进程，100,000 行一次建表，在自有窗口派发 320 次滚动，每次 32 逻辑像素，间隔至少 18 ms。滚动每 8 步采一次物理占用；等待约 2.15 秒后，点击前再每 100 ms 采一次，共 20 次。仅统计完整且可见的轮次。

| 轮次 | 滚动前台采样 | 滚动绘制次数 | draw P50 / P95 (µs) | 滚动 / 停滚 CPU | 滚动 / 停滚 MB | 停滚绘制 |
|---|---:|---:|---:|---:|---:|---:|
| 1 | 0/320 | 314 | 266 / 401 | 9.04% / 0.11% | 108.22 / 54.71 | 0 |
| 2 | 0/320 | 316 | 281 / 462 | 9.64% / 0.12% | 107.97 / 54.71 | 0 |
| 3 | 232/320 | 321 | 269 / 377 | 9.95% / 0.10% | 111.93 / 58.36 | 0 |

CPU 是进程用户态和内核态时间增量除以实际墙钟时长，含探针本身，不含 GPU 和 WindowServer。内存取进程 `ri_phys_footprint` 的阶段中位数，十进制 MB。停滚采样全部不在前台；这是可见窗口的数据，不能据此推断持续前台的成本或与别的应用排名。三次点击都从键 0 移到 320，隐藏时发布 10,000 次均未构建，恢复显示 10,000。停滚回落不是相对于旧版本的优化收益。

```sh
cargo build --release --locked -p rui-consumer-tests --features profile-updates --example recovery
target/release/examples/recovery
```

## 按输入改变高度和嵌套回放

[进程表格](../examples/monitor/src/ProcessGrid.rui)由父层提供外高，筛选为一行或空结果时从 351 缩到 95，清空后恢复。用 Metal 离屏测试键盘筛选及清空，四种状态（完整、单行、空、还原）各跑 100% → 125% → 150% → 200% → 100%，检查截图尺寸、正文和下方展开说明的位置。首次筛选暴露了嵌套回放的旧索引问题；[最小测试](../crates/rui/src/runtime.rs)在边界前插入一个绘制矩形，修复前 Debug 报 `unbalanced scene layers`，修复后校验外层复用、重新构建时内层重新绘制。这里没有替换 GPUI 依赖。

[编辑器回归](../crates/rui/src/input.rs)在单行和多行编辑器中验证含 emoji 前缀的 UTF-16 预编辑范围、缩放时的选区、中文提交、外部连续赋值后取消组字及失焦提交。使用 GPUI 输入协议和模拟缩放，未验证系统候选窗、硬件键盘和物理跨屏。

## DataGrid 宽表横向滚动

2026-12-24，M3，macOS 27.0.1，Release。对照为 `623570d` 加入相同的 [grid.rs 测试](../crates/rui-kit/tests/grid.rs)，新实现按当帧裁剪范围构建表头和各行。两版分别编译，按旧、新、新、旧顺序跑两遍，每版 4 个独立进程。每个进程在 GPUI 测试窗口中分别关闭和打开辅助功能（AX），按 4、32、512 列顺序测量。40 行，视口宽 240、列宽 120、正文高 96 逻辑像素，能看到 3 行和 2 列。每次左右交替滚动一列，预热 10 次，再计时 60 次，取各进程 P50、P95 的中位数。

| AX | 列数 | 原 P50 / P95（µs） | 现 P50 / P95（µs） |
| --- | ---: | ---: | ---: |
| 关 | 4 | 126 / 139.5 | 128.5 / 144.5 |
| 关 | 32 | 718 / 757.5 | 147.5 / 175.5 |
| 关 | 512 | 13086 / 13822 | 148.5 / 182 |
| 开 | 4 | 132 / 143 | 139 / 154.5 |
| 开 | 32 | 756.5 / 791 | 150.5 / 185 |
| 开 | 512 | 14115 / 15124 | 161 / 190 |

512 列时，起始位置的 AX 树由 512 个列头、1536 个正文格降为 3 个列头、9 个正文格，表的总列数仍为 512。4 列保留直接布局，耗时小幅上升；这组对照也包含焦点容器修复，未单独归因。计时从派发滚轮事件到测试队列排空，不含初始数据准备、Metal 呈现和实机输入，不推算帧率或内存。复跑时请分别使用独立的构建目录：

```sh
cargo test --locked --release -p rui-kit --test grid -- --ignored wide_grid_cost --nocapture
```

增加自定义单元格和按键设置行高后，用相同协议复核**不设置新属性**时的开销。以上一版宽表实现（`c003b88`）为对照，4 / 32 / 512 列的 P95（µs）在 AX 关闭时分别从 146 / 174 / 180.5 变为 139.5 / 175 / 181.5，开启时从 150 / 182 / 188.5 变为 147.5 / 183.5 / 189。未见持续的大幅退化，不代表用户自定义渲染函数没有成本。

另用 [Metal 离屏对照](../tests/consumer/examples/support/grid_pixels.rs)（仅 macOS）验证布局：让 512 列表格滚到下标 400，再横移半列，与直接布局的 400..404 四列表格逐像素比较。第三张表先纵向滚过一条 64 像素高的行，再用自定义渲染器把不同原值显示为相同文本。三张表都将鼠标移至同一位置，避免悬停底色干扰。100%、125%、150%、200% 四档各两个位置，Debug 和 Release 各 8 组输出均一致。另有 [32.4 像素行高点击测试](../crates/rui-kit/tests/grid.rs)覆盖连续分数行的边界。这是模拟缩放，不是物理跨屏测试。

```sh
cargo run --locked --release -p rui-consumer-tests --features metal-probe --example recovery -- --grid-pixels
```

## DataGrid 变高行纵向滚动

2026-12-25，Apple M3、macOS、Rust 1.100.0。基线 `f397f3e` 添加相同的滚动、分配和像素探针。**变高行的边界计算加快了，完整滚动测量基本持平。** 不改变固定行高的 `uniform_list` 路径。

[行高索引](../crates/rui-kit/src/data/grid/heights.rs) 先定位裁剪范围两端，再沿展示顺序向前读取累计高度。仍对绝对坐标做像素对齐，再相减得到行高，不累加取整误差。迭代器提前提供准确行数，避免 GPUI 在添加子元素时因长度未知而反复扩容。对照旧算法核验了 41,040 组范围和高度，包括连续变高、部分可见、4096 像素超高行、空区间和不同缩放下的临界点。

**仅计算范围及行边界**。Release，十万行，默认 32，指定行高 32.4，模拟 125% 对齐。每个进程每组按旧、新、新、旧各遍历 10,000 个位置，消费全部可见行的下标和高度，校验两版校验和相等。取三个进程每版六次单轮平均值的中位数，单位为 ns/次。这里不创建单元格、不绘制。

| 覆盖密度 | 视口高 96 | 视口高 1040 | 视口高 4096 |
|---|---:|---:|---:|
| 每行指定 | 507.5 → 457 | 2,180 → 665 | 7,415 → 1,344.5 |
| 每百行指定一行 | 271 → 203 | 1,172 → 413 | 3,963 → 1,106 |

**从滚轮派发到 GPUI 测试队列排空**。Release，关闭 AX，四列、十万行，行高交替 32.25 和 32.75，正文 480 × 1040。每步 65 逻辑像素，预热 10 步后测 200 步，最后点击首行命中 `k420`。旧、新、新、旧重复三轮，每版 6 个独立进程。各进程 P50 的中位数 759 → 757.5 µs，P95 的中位数 767 → 764.5 µs。P95 范围分别是 766–771、764–786 µs，没有稳定的整帧收益；不是实体输入到呈现的延迟。

**单独测分配与像素**。Release 分配探针用一列、十万行、32.5 行高和 325 高正文；每版两个进程，预热 10 步后再滚动 1,000 步，最后 100 步下中位数均为 364 次 Rust 堆请求、76,462 字节。Debug 离屏 Metal 在 5 种缩放、3 种视口高度和 8 个滚动位置采集 120 张 RGBA，跨版本逐字节相同；滚到末尾再回顶后也与初始画面一致。两版每次采集前都把悬停位置固定在同一单元格区域。宽表及自定义格原有 16 组对照均一致。

复跑时将候选的 `crates/rui-kit/tests/grid.rs`、`tests/support/heap.rs`、`tests/consumer/examples/frame_cost.rs`、`recovery.rs` 和 `support/grid_pixels.rs` 复制给基线，**两份源码使用不同的 Cargo target 目录**，复核各自重编了对应的 rui-kit。最初共享构建缓存得到的同版像素对照已剔除，最终以重编日志、独立二进制摘要和新迭代器符号确认版本。以下命令中最后一条仅在候选运行；像素输出目录需尚不存在。

```sh
cargo test --locked --release -p rui-kit --test grid -- --ignored variable_grid_cost --nocapture
cargo run --locked --release -p rui-consumer-tests --example frame_cost -- grid
cargo run --locked -p rui-consumer-tests --features metal-probe --example recovery -- --grid-pixels grid-frames
cargo test --locked --release -p rui-kit --lib visible_rows_cost -- --ignored --nocapture
```

## 真实应用模板压力回归

2026-12-24，M3，Release。运行真实 Monitor、Notes 模板，但使用 GPUI 测试窗口、模拟进程和临时文档。每阶段先预热 10 次，再连续执行 100 次，计时到测试队列排空，包含状态与测试平台布局，不是呈现延迟。三个独立进程，交替先运行哪个应用，取每进程 P50 / P95 的中位数。构建计数按每轮 100 次操作列出。

| 场景 | P50 / P95（μs） | 根构建 | 表体构建或搜索扫描 |
| --- | ---: | ---: | ---: |
| Monitor 相同的 1,000 行，仅推进采样 | 196 / 208 | 100 | 0 |
| Monitor 生成并推送变化快照 | 873 / 931 | 100 | 100 |
| Monitor 点击 PID 表头切换顺序 | 1278 / 1349 | 200 | 200 |
| Monitor 交替键入 1 和退格 | 773 / 829 | 100 | 100 |
| Notes 在 200 条记录中交替键入 1 和退格 | 895 / 1439 | 100 | 0 |
| Notes 无筛选编辑正文 | 981 / 1037 | 100 | 0 |

Notes 原先将完整列表也当成普通搜索；现在无过滤时只按长度复用位置，读取的内容仍来自当前草稿。交替同一查询与空查询时，预热后两组均从每 100 次操作扫描 100 次降为 0。修改草稿会清理非空查询缓存，新词或带过滤编辑仍需扫描。前后两批连未改动的 Monitor 耗时也变化较大，不用两批耗时差宣称加速。表头每次模拟点击有两个构建，保留这个基线，不假定其中一次可安全跳过。

用 `/usr/bin/time -l` 测同组测试二进制（不含 Cargo），含预热和启动的 CPU 时间中位数分别约 0.35 / 0.24 秒，峰值物理占用约 7.36 / 9.60 MB。这是连续派发下近满一个核心的压力负载，不能当作日常占用或 Metal 内存。复跑：

```sh
cargo test --locked --release -p rui-monitor -p rui-notes measure_ -- --ignored --nocapture
```

### 模板覆盖与排序事件拆分

2026-12-24，工作台新增 GridDesk 后，按实际构建入口复核：

```sh
RUI_EXPLAIN=1 cargo check --locked -p rui-kit -p rui-starter -p rui-tint -p rui-monitor -p rui-workbench -p rui-notes
```

5 个应用共 11 个有状态模板，自动文字子视图 0/11。编译计划报告的首个原因是显式 Props 4、渲染局部变量 3、根不是 div 3、显式投影 1。DataDesk 用投影，ProcessGrid 用显式保留视图；FileDesk 和 Workbench 各有 1 处字符串值缓存，仍走普通通知路径。Kit 另有 6 个无状态模板，不计入分母。这里统计的是生成策略，不是运行时命中次数，也不包含原生组件内部的行缓存。

用本节相同的 Release 方法复跑，在 [Monitor 测试](../examples/monitor/src/interaction.rs) 中把表头点击按原有事件顺序拆成按下、松开，在当时的 `Query::table` 入口直接计数。每轮预热后 100 次点击，三轮计数一致：

| PID 表头事件 | 根构建 | ProcessGrid 构建 | 排序并生成 Rows |
| --- | ---: | ---: | ---: |
| 按下 | 100 | 100 | 0 |
| 松开至队列排空 | 100 | 100 | 100 |

单次完整点击 P50/P95 中位数为 1283/1366 μs。换序前后的两次构建并没有做两次排序。相同数据只推进采样号时 100 次根构建、0 次网格构建、0 次建表；数据快照变化时三项均为 100。Notes 两种交互各 100 次，搜索扫描仍为 0。两程序用户与系统 CPU 时间之和的中位数分别为 0.35/0.24 秒，峰值物理占用中位数为 7.42/9.63 MB，均为测试进程数据。下一步需分别检查按下时的焦点反馈与布局开销，不应仅因有两次构建就合并鼠标事件。

### 排序视图和列布局复用

2026-12-24，Apple M3，macOS，Rust 1.100.0，工作区 Release。用同一份 Monitor 模板和 1,000 行模拟输入，在 GPUI 测试窗口（640×540）里比较四个版本。按 ABCD、BDAC、DCBA、CADB 顺序跑两遍，每个版本 8 个独立进程，每阶段预热 10 次再测 100 次。下表是各进程 P50/P95 的中位数，单位 μs。按下只计第一次事件派发，松开段包括中间计数、第二次派发和排空测试队列；两段分位数不能直接相加。这不是物理输入到屏幕呈现延迟。

| 场景 | A 计时基线 f7471d5 | B 行复用 d849d75 | C 加列布局优化 81437cb | D 加 RSS 格式化 a4f1f34 |
| --- | ---: | ---: | ---: | ---: |
| 点击 PID 表头 | 1277.5 / 1355 | 974.5 / 1030 | 900.5 / 959.5 | 899 / 959 |
| 其中：按下 | 411.5 / 437.5 | 413 / 438 | 382 / 410 | 382 / 410 |
| 其中：松开段 | 867 / 919 | 560 / 599 | 517 / 555 | 516.5 / 554 |
| 仅推进采样号 | 197 / 222.5 | 194 / 214 | 195.5 / 224 | 193 / 213.5 |
| 生成并发布变化快照 | 883.5 / 946 | 868.5 / 931.5 | 846.5 / 905 | 815 / 872 |
| 交替输入 1 和退格 | 780 / 829.5 | 768.5 / 824.5 | 733 / 787.5 | 707.5 / 759 |

- **构建与缓存**：100 次表头点击仍有 200 次根构建、200 次网格构建和 100 次有序视图请求。A 的整表格式化有 100 批，B–D 为 0。D 在数据变化、过滤变化时各重新格式化 100 批，稳定采样为 0。保留按下反馈和焦点处理，不吞掉中间事件。每个网格只缓存当前匹配行和一种顺序，旧视图持有者仍可读旧快照。详见[数据 API](data.md#进程观察)。
- **时间和内存**：对独立测试二进制用 `/usr/bin/time -l`。四阶段合计用户与系统 CPU 中位数依次为 0.35、0.31、0.30、0.29 秒；峰值物理占用 7.43、7.47、7.22、7.20 MB（十进制）。不能推断 Metal 可见窗口的内存下降，也不能把 B 的收益解释成减少绘制次数。
- **新数据按 CPU 降序**：另用 `table_cost`，A/C/D 各 8 个进程，单测 100 次新快照的筛选、排序和建表，不含采样和布局。P50/P95 分别是 368.6/396.9、386.7/413.6、357.6/380.7 μs。只加置换视图会多遍历数据并维护逆映射；D 的 RSS 改为整数按最近十分位、正好一半时取偶数舍入，抵消了本例的额外成本。所有 1024 种余数、进位与 u64 极值均有回归。超过 2^53 KiB 时，以整数精度为准，可能与旧浮点转换不同。
- **列布局**：同列名、同实宽、同分配比例复用宽度数组。已测量、每列能容纳 64 个逻辑像素且缩放为整数时，非选中行的每个非末列少一个装饰节点。首次测量、压缩宽度和分数倍缩放仍用覆盖线；全用边框的试验在 3 像素宽、1.75× 时有两张图不同，未采用。最终 12 种宽度 × 5 种缩放（1、1.25、1.5、1.75、2）× 启用/禁用共 120 张离屏 Metal 图与旧布局字节一致。24 组测试窗口辅助树去除时间和源码位置后相同，包含部分拖动后的状态；不验证系统读屏或 AX 坐标。另有 21 张 Workbench 截图不变。[布局回归](../crates/rui-kit/tests/layout.rs)覆盖列宽拖动、键盘调整、选中、滚动和极窄窗口再恢复。

在对应版本运行（计时不要包含 Cargo 编译）：

```sh
cargo test --release --locked -p rui-monitor measure_monitor_interactions -- --ignored --nocapture
cargo test --release --locked -p rui-monitor table_cost -- --ignored --nocapture
cargo test --locked -p rui-kit --test layout
```

### Store 突发发布

2026-12-24，Apple M3，macOS，Release，Rust 1.100.0。基线 `04ad83c` 与优化版 `5b678b0` 按 ABBA 顺序运行两遍。每进程每场景预热 1 批，取随后 10 批的中位数；表内是各版本 4 个进程的中位数，每批 100,000 次 `Store<usize>::set`，单位 ms。用真实订阅和有界唤醒通道，不挂载窗口、不消费队列；测的是连续发布时的 CPU 路径，不是逐次渲染延迟。

| 条件 | 基线 | 优化 |
| --- | ---: | ---: |
| 无订阅 | 5.53 | 4.58 |
| 单个订阅，已有待处理唤醒 | 7.81 | 5.64 |
| 单个订阅，不可见 | 7.73 | 5.58 |
| 每次先读取并持有上一份快照 | 9.52 | 9.40 |
| 四个独立订阅 | 10.38 | 9.89 |
| 单订阅，四线程各写 25,000 次，含线程启动 | 27.59 | 14.15 |

小值（当前不超过 128 字节）在无人持有强弱引用时复用存储；读者持有快照时仍须分配，第四行不作显著加速解读。版本标记与数据分别判断独占，跨组件构建中的旧版本不会被覆盖。单订阅无需为唤醒列表分配堆空间。锁内更新并取出本次要通知的订阅，锁外发送、析构。对照[源码与测试](../crates/rui/src/store/tests.rs)：

```sh
cargo test --release --locked -p rui --lib publication_cost -- --ignored --nocapture
cargo test --locked -p rui --lib store::
```

### 双窗滚动、动画与最小化恢复

2026-12-24，Apple M3，macOS，Release，1×，三个独立进程。运行[可见窗口探针](../tests/consumer/examples/support/lifecycle.rs)，使用实际 ListBench 和 Motion 组件。主窗口一次装入十万行，第二窗口播放有限动画。所有输入都是向自己窗口派发的 GPUI 事件，不是物理输入延迟。拒绝辅助功能激活、减少动态效果、焦点意外切换和窗口不可见的批次。两次滚动时检查两个窗口互不相交、列表窗口位置和尺寸、显示器与缩放不变。可见表示 GPUI 报告可见，不代表每个像素都无遮挡。

下表取三次结果的中位数。每轮 CPU 是进程用户态和内核态时间增量除以观测时长，内存是阶段内进程物理占用中位数（十进制 MB），都包括探针自身和当时打开的全部窗口。绘制耗时是 GPUI 的 draw 直方图差值，不是系统呈现延迟。

| 阶段 | 进程 CPU | 物理占用 MB | 每轮绘制 | draw P50/P95 μs |
| --- | ---: | ---: | ---: | ---: |
| 200 ms 变换及尾段，约 0.49 s | 14.10% | 110.99 | 动画窗 41 | — |
| 动画稳定后，两窗静止约 1.56 s | 0.26% | 55.99 | 两窗均 0 | — |
| 列表为活动窗口，约 5 s | 8.00% | 112.48 | 列表 120，另一窗 0 | 908 / 1354 |
| 列表可见但失焦，约 5 s | 6.40% | 112.90 | 列表 120，另一窗 0 | 720 / 1218 |
| 第二窗关闭、列表最小化，发布结束后约 1.04 s | 0.25% | 57.66 | 0 | — |

- 动画必须从 0 经过中间位置到达 100，并静止不再触发构建或绘制；关闭动画窗口后，组件帧计数器弱引用必须失效。内存回落不等于证明所有 GPU 资源都已释放。
- 每段 120 次、每次 32 逻辑像素，至少间隔 40 ms。早期 Debug 探索用 20 ms，失焦时仅有 81 次绘制，未满足 90% 门槛；最终两段都改为 40 ms，未把初测混入结果。这个频率不能证明高频滚动不丢帧。两段顺序固定，不能解释为失焦本身带来提速。
- 关闭动画窗后最小化，macOS 在计时区间外另核对 GPUI 报告的原生 `is_miniaturized`。工作线程发布 100,000 次，含调度分别用时 6.248、10.889、4.833 ms，期间与随后静置均无新增根构建或绘制。恢复后显示值 100000，再点击同一位置仍命中业务键 240，验证的是滚动位置和事件路由，并非受控选中样式。
- 作用边界：三轮两个滚动阶段各发生 120 次 Rui 根构建。GPUI 0.3.0 的 `elements/div.rs` 在滚动偏移变化时通知当前视图；`Window::mark_view_dirty` 沿派发树标脏祖先；`view.rs` 不回放已标脏的视图。这里的每次根构建不代表重建十万条数据。后续应在同一窗口分别计量视口、兄弟视图与行测量，而不是跳过祖先通知或冻结可见失焦窗口。

复跑时不要遮挡或切换窗口。只接受进程成功退出、有完整终态标记的批次。自动运行时为每个进程设置超时：

```sh
cargo build --release --locked -p rui-consumer-tests --features profile-updates --example recovery
python3 - <<'PY'
import subprocess
for _ in range(3):
    result = subprocess.run(["target/release/examples/recovery", "--lifecycle"],
                            stdout=subprocess.PIPE, text=True, timeout=42, check=True)
    print(result.stdout)
    if "initial=0 lifecycle_passed=true" not in result.stdout.splitlines():
        raise SystemExit("incomplete lifecycle run")
PY
```

### 定高行测量与高频滚动

2026-12-24，Apple M3，GPUI 0.3.0。旧版为 `f246093` 加同一组测量代码，新版只改变 Kit 的定高行处理。以下分开报告测试窗口中的构建次数、可见窗口的绘制和实际模板的交互成本。

**测量与可见行**。[定高行助手](../crates/rui-kit/src/data/viewport.rs)显式选择 `Auto + FitList`，不依赖首行的自然宽度。GPUI 仍会为布局和预绘各测量一次首行，但只需空节点的高度。真正可见的区间也可能恰好是 `0..1`，因此不能按回调次数跳过；在这种情况下，预绘阶段按当前坐标展开完整行。这适用于 Table、VirtualList、定高 DataGrid 和 Tree，不改变变高 DataGrid。

- GPUI 测试平台，十万行，400×320 窗口，256 高的内容区，每步滚动 32。VirtualList 与单列 Table 各 120 步、各 120 次视口构建、各 960 行进到绘制。每种控件的完整行构建数都是 1,200 → 960，减少 20%，不是整帧快 20%。另测滚出视口后改第 0 行，当前区域不重建，回滚时显示新值且命中正确。
- Metal 离屏对比：1、1.25、1.5、2 倍缩放，单行和三行视口，整列及半列横移。以直接布局和 512 列宽表、独立变高自绘路径比对，16 组共 32 次成对比较均为零差异像素。这是渲染路径对照，不是两个版本的截图对照。

**可见窗口**。Release，1×，400×320，同样的十万行 VirtualList，下面加一个独立保留的状态栏。ABBA 顺序重复两遍，每版 4 个独立进程，每进程 4 段，每段向本窗口派发 120 次滚动，事件后等待 8 ms。实际段长中位数 1.4055 / 1.415 s，不能按等待参数当作 125 Hz。段间点击首行并更新状态，分别命中索引 120、240、360、480，状态显示 1 到 4。

| 每版 16 段 | 普通测量 | 定高测量 |
|---|---:|---:|
| 根构建 / 兄弟构建 / 绘制（总计） | 1920 / 12 / 1920 | 1920 / 12 / 1920 |
| 绘制 P50 / P95（μs） | 1059.5 / 1464.5 | 1026 / 1502 |
| 进程 CPU（单核百分比） | 31.28 | 30.77 |
| 物理占用（十进制 MB） | 106.68 | 106.39 |

绘制取每段 GPUI 直方图分位数的中位数，不含点击和状态发布；CPU 按滚动段的进程时间差计，物理占用每段抽样 10 次，取段中位数再跨段取中位数。每进程后 3 段各一次兄弟重建，与属性更新后重新填充缓存一致。P50 略降而 P95 略升，不主张实窗稳定提速、节省显著内存或减少根构建。事件为程序派发，不是物理点击或输入至呈现延迟。

**Monitor 模板**。Release，GPUI 测试平台，640×540，1,000 条模拟进程、4 列、9 行视口。ABBA 顺序重复四遍，每版 8 个独立进程，每阶段预热 10 次，计 100 次，取各进程 P50 / P95 的中位数（μs），计时到事件队列排空，不包含 GPU 呈现。

| 操作 | 普通测量 | 定高测量 |
|---|---:|---:|
| 稳定采样 | 189.5 / 191 | 188 / 190.5 |
| 生成并推送变化快照 | 799.5 / 810 | 766 / 778 |
| 点击 PID 表头 | 881 / 889.5 | 803 / 811.5 |
| 交替键入与退格 | 682 / 708 | 660.5 / 693 |
| 逐行滚动 | 375.5 / 377 | 354 / 356.5 |

各版每进程计时期间 100 次滚动均有 100 次根和网格构建，排序请求、整表格式化均为零；含预热共滚动 110 行后，点击首行，在辅助树核验选中 PID 111。滚动 P50 下降 5.7%，点击表头 P50 下降 8.9%。收益来自单次工作的减少，不表示点击少构建了一帧。

复跑时用相同探针、独立构建目录和相同工具链，确认对照二进制不同，避免 Cargo 跨工作树复用旧产物。实窗用 30 秒外层超时，要求退出码为 0 且出现 `initial=0 stress_passed=true`。每段最多允许一次兄弟缓存填充；焦点、可见性、屏幕或窗口几何改变的轮次不计。

```sh
cargo test --locked -p rui-kit --lib fixed_height_scroll -- --nocapture
cargo test --locked --release -p rui-monitor measure_monitor -- --ignored --nocapture
cargo run --locked --release -p rui-consumer-tests --features metal-probe --example recovery -- --grid-pixels
cargo build --locked --release -p rui-consumer-tests --features profile-updates --example recovery
target/release/examples/recovery --scroll-stress
```

### 滚动慢帧与运行时分配

2026-12-24，Apple M3，Release，基线 `c215fc4` 外加相同探针。**不把每次根构建都当成整棵树重建。** GPUI 滚动会使祖先失效，当前方案保留根构建，在稳定边界复用子视图。没有新增跨帧全局缓存，也没有改变模板语法或事件参数。

**可见窗口逐帧关联**。沿用上面的十万行、高频、1× 场景，两个版本按 ABBA 跑两遍。每版 4 个进程、各 1,920 个绘制帧、1,920 次根构建、12 次状态栏构建。每段后点击位置与状态均正确。这里显式启用 GPUI trace，取 `FrameTimingCollector` 的窗口 ID 和绘制起止时间，逐帧匹配应用的根函数调用。计时范围不含 GPU 呈现。**根函数在 request 内**，不另加，也不包含 Rui 外层创建 Props、安装订阅、GPUI 元素布局等工作。按全部帧的总绘制时间排序，取最慢 5%（每版 96 帧），各段按同一批帧求均值；没有相减不相干的 P95。

| 帧内工作 | 基线慢帧平均 μs | 优化后慢帧平均 μs | 优化后占比 |
|---|---:|---:|---:|
| 视图构建与布局请求 | 154.83 | 160.29 | 12.84% |
| ↳ 其中应用根函数 | 70.69 | 70.82 | 5.67% |
| 布局计算与预绘（含可见行） | 723.76 | 661.97 | 53.02% |
| 绘制到场景 | 384.36 | 345.39 | 27.66% |
| draw 其余工作 | 84.67 | 80.87 | 6.48% |

全部帧合并，绘制 P50/P95 为 760.65/1224.21 → 694.69/1144.62 μs；单进程 P95 范围 1141–1246 / 972–1200 μs，有重叠。慢帧仍主要耗在预绘，单靠缩短根函数不能解决；不能把差异全归因于本轮分配优化。跟踪开启和关闭的数字不横比。

**Rust 堆请求**。独立 [frame_cost](../tests/consumer/examples/frame_cost.rs) 使用 GPUI 测试平台，`System` 委托只在该示例启用。从进程启动起计算成功分配请求（含零填充；realloc 计一次，按新大小累计），按原布局大小扣除释放，覆盖全进程 Rust 全局分配器，不是本机 RSS、显存或分配器预留容量。探针不用于计时。各模式各版 4 个独立进程，预热 10 步；取最后 100 步的下中位数，再取进程间中位数。

| 每步 | 请求次数（旧 → 新） | 累计请求字节（旧 → 新） |
|---|---:|---:|
| 16 个普通按钮 | 275 → 243 | 40,528 → 40,144 |
| 16 个保留按钮 | 185 → 121 | 15,232 → 13,504 |
| 十万行列表滚动（1,000 步） | 226 → 203 | 38,671 → 38,468 |
| 受控多行输入，11,776 字节不变 | 236 → 228 | 106,281 → 62,721 |

- 同一父级通知 100 次，普通组构建按钮 1,600 次，保留组 0 次。按新版本测末相对开窗前的净存活量，两组差约 98 KB，包含 GPUI 元素、实体和回放状态，不是缓存独占大小。两组测量期间净增量均为零。缓存有空间代价，不应自动给每个轻量控件加一层。
- 点击转发闭包只保留挂载实例的弱引用。按下后换绑 100 次再释放，命中最后一个处理器；同键卸载重挂不转发旧事件。短键用栈空间格式化，超长或跨 UTF-8 边界的路径完整回退，未截断或改为散列。
- 输入框将原始编辑器 Rope 与模型按块比较，避免在父级刷新时物化整篇文本，仍要处理模板 Props 的字符串、换行规范化和真正的编辑。长文本末尾异值、受控拒绝回滚、选区与组合输入有单独回归。

**长滚动与关窗**。仅优化版，每档独立进程一次，先建十万行数据、预留采样空间，再在开窗前取基准。预热 10 步后分别滚动 100、1,000、10,000、50,000、90,000 步；测末相对基准净存活 225,020 / 239,356 / 255,740 / 255,740 / 255,740 字节。各档均点击命中预期行，释放根、移除窗口、清空可执行任务后，退出应用前均比基准高 7,268 字节，回调捕获的计数器已无其他持有者。这组数据未见随长滚动持续增长，不证明所有路径无泄漏。

复跑（实窗需要可见桌面，每次单独存日志，汇总只传同版同缩放的完整日志）：

```sh
cargo build --release --locked -p rui-consumer-tests --example frame_cost
for mode in plain cached list editor; do target/release/examples/frame_cost "$mode"; done
target/release/examples/frame_cost list 90000
cargo build --release --locked -p rui-consumer-tests --features profile-updates --example recovery
target/release/examples/recovery --scroll-trace > scroll.log
python3 -B .github/scripts/scroll.py scroll.log
python3 -B .github/scripts/test_scroll.py
```

### 未展示列与输入换行的分配对照

2026-12-25，macOS、Apple M3、Rust 1.100.0，基线 `88a9b39` 与候选均使用新版 [frame_cost](../tests/consumer/examples/frame_cost.rs) 和工作区 Release 配置。按 ABBA、BAAB 交替，每个版本每个场景 4 个独立进程。预热 10 步，滚动再跑 1,000 步，其余场景再通知父级 100 次。取各进程最后 100 步的下中位数，四次结果相同。下表是**每步 Rust 全局分配器请求**，含 realloc 的新大小、快照替换、Props 和 GPUI 测试平台工作，不是进程常驻内存、GPU 资源或帧耗时。

| 场景 | 次数（旧 → 新） | 请求字节（旧 → 新） |
|---|---:|---:|
| 十万行，首行第二列变更，列表不展示该列 | 192 → 64 | 38,615 → 11,495 |
| 同一列表，首行展示值变更 | 204 → 204 | 42,695 → 42,695 |
| 十万行，每步滚动 32 逻辑像素 | 203 → 203 | 38,468 → 38,468 |
| 受控多行输入，512 行 CRLF 文本不变 | 240 → 228 | 120,043 → 63,233 |
| 同一文本使用 LF | 228 → 228 | 62,721 → 62,721 |

- 两个修改首行单元格的场景每次都从同一不可变基底执行 `Rows::replace`，经过 `ListBench.rui` 并在末尾核对当前行回调。另在列表、一列表格、两列表格分别连续 100 次修改可见行的未展示列，行内容区重建均为 0，旧存储释放、点击命中最新处理器。表格末个展示列改变、增加表头各重建一次，辅助树包含新值。优化不跳过父级或表头构建。
- [VirtualList 离屏 Metal 探针](../tests/consumer/examples/support/list_pixels.rs) 在每次截图后只改变第二列、通知父级并核对确实重建，再比较像素。沿用下文 420 种尺寸、缩放、样式与滚动组合。两个版本各自 420 对均相同，跨版本同名 RGBA 文件也全部相同。此项为 Debug 正确性检查，不计时。
- 输入值在已有字符串内规范化，保留实际 Rope 比较和组字期间的延迟同步。两种输入模式各用 9,331 个短字符串对照原规则，覆盖单独 CR、CRLF、制表符、中文与 Emoji。CRLF 输入仍需比 LF 多传入 512 字节，未消除应用生成字符串的开销。

复跑时两份源码使用相同的上述探针文件（基线从候选复制这两个文件），分别构建。像素命令见下文，每份选择独立输出目录。

```sh
cargo build --locked --release -p rui-consumer-tests --example frame_cost
for mode in list-hidden list-visible list editor-crlf editor; do
  target/release/examples/frame_cost "$mode"
done
cargo test --locked -p rui -p rui-kit --lib -- input::tests data::viewport::tests
```

### 命名任务的实例开销与释放

基线 `00b93ad` 加相同的 `frame_cost tasks` 探针。Release，Apple M3，GPUI 测试平台，每版 3 个独立进程。每个进程挂载 512 个独立的空 State 子组件，在一次窗口更新内向每个实例派发相同命令。任务都停在 pending；同步分配只统计派发，存活量测到执行器停稳为止。以下是相对开窗前的 Rust 活跃分配字节，三次一致。不是 RSS、任务自身的大小，也不能乘十万条虚拟列表记录（每条记录没有独立的 State）。

| 512 个实例 | 原版 | 按需任务槽 | 折合每实例变化 |
|---|---:|---:|---:|
| 从未启动任务 | 2,037,220 | 2,016,740 | −40 B |
| 第一次启动 a | 2,718,708 | 2,634,740 | −164 B |
| 替换 a | 2,735,092 | 2,651,124 | −164 B |
| a 和 b 并发 | 3,062,772 | 3,066,868 | +8 B |
| 取消 a 后 | 2,735,092 | 2,739,188 | +8 B |
| 全部取消 | 2,407,412 | 2,298,868 | −212 B |
| 重启 a | 2,735,092 | 2,651,124 | −164 B |
| 关窗并释放回调 | 328,388 | 328,388 | 0 B |

只在首个任务启动时分配单槽，同名替换直接复用；异名并发才建立哈希表。在最后一个任务移除前不反复升降级，清空时释放，代次不重置。首次启动和同名替换的分配次数不变；每实例首次双任务并发多一次 172 B 请求，清空后再启动多一次 48 B 请求。选择优先减少无任务和串行使用时的驻留；例如 Notes 使用 pending 串行打开和保存。没有声称并发吞吐改善。

[任务回归](../crates/rui/src/task/tests.rs)独立检查后台 Future 与 UI 回调捕获的释放、过时代次、异名乱序完成、同名完成链、取消和卸载，不以 RSS 代替断言。另各跑一次 200 对窗口的排序、移除、重挂、任务成功、取消与关闭后迟到回写检查，两版均通过；每 20 对采一次 RSS，第 20/200 对为 13,696/13,952 → 13,520/13,712 KiB。单次进程差异不足以证明 RSS 改善。

```sh
cargo run --release --locked -p rui-consumer-tests --example frame_cost -- tasks
cargo test --locked -p rui --lib task::tests
cargo test --release --locked -p rui-consumer-tests --lib repeated_window_lifetimes -- --ignored --nocapture
```

### VirtualList 文本裁剪对照

预绘是慢帧中的最大项，试过将列表项内层 `cell(div(), label)` 的水平内边距和截断移到行上，让 `label` 成为行的直接子项，并在 `interactive` 之后设 `flex_col().items_stretch().justify_center()`。**未采用**：内层还有独立裁剪，不能等同于 32 像素高的整行点击区。

[列表像素探针](../tests/consumer/examples/support/list_pixels.rs)，macOS Debug、GPUI 离屏 Metal，原版、候选、原版各一次。每次 7 种逻辑宽度（3/19/20/21/80/159/320）× 5 种缩放（1/1.25/1.5/1.75/2）× 6 种样式与禁用组合 × 初始和纵向滚动 13 像素后，共 420 张。含短字、长英文、中文、组合附标、Emoji、换行、悬停行和选中行。比较相同文件名的完整 RGBA 字节。

- 原版两次差异 0/420。候选差异 130/420，全部发生在继承 10 像素行高时：右对齐 70/70，默认对齐 60/70；单独右对齐没有差异。
- 例如宽 80、1×、短行高、默认对齐、滚动前，177 个像素不同，原本为底色的 y=10、21 出现字形。无需高 DPI 就能复现。缺乏视觉等价性已足够否决；不以此推断辅助树、键盘行为或 Release 时延。

分别在两份含相同探针的构建中运行，各指定**未存在**的输出目录；确认两次均输出 `list_images=420`，再比较。例如：

```sh
cargo build --locked -p rui-consumer-tests --features metal-probe --example recovery
target/debug/examples/recovery --list-pixels list-before
# 切换布局实现并用相同参数重建后：
target/debug/examples/recovery --list-pixels list-after
diff -rq list-before list-after
```

### 运行时调整后原生窗口回收

Apple M3，macOS，Release，400×320 逻辑像素。复用逐帧实验的基线（`c215fc4` 加探针），对照 `5981f7b`，均用 `profile-updates` 和相同的 [recovery](../tests/consumer/examples/recovery.rs) 关窗路径。基线先空窗后十万行，优化版反序；每个组合各启动 1 个进程，在进程内循环 5 次。5 轮中位数；MB 为进程 `ri_phys_footprint`（十进制），不是单个窗口的分配。最小化 CPU 不含发布循环。部分轮次与编译重叠，不用于速度排名。

| 版本与负载 | 最小化 CPU | 最小化 MB | 关窗 2.2 秒后 MB | 首次 → 末次关闭 MB |
|---|---:|---:|---:|---:|
| 基线空窗 | 0.10% | 30.72 | 29.39 | 28.90 → 29.46 |
| 优化空窗 | 0.23% | 31.21 | 29.25 | 28.80 → 29.25 |
| 基线十万行 | 0.23% | 50.97 | 48.15 | 47.32 → 50.38 |
| 优化十万行 | 0.22% | 52.04 | 49.15 | 47.33 → 50.23 |

20 轮均可见开窗，最小化后发布一万次，再按约 100 ms 间隔采 10 次。期间没有新增根构建或窗口绘制，关闭后根 Props 标记释放、GPUI 窗口列表为空。十万行优化版关窗后中位数比基线**高约 1 MB**，没有证据表明分配次数下降换来了进程常驻内存下降。未逐个追踪驱动和系统合成器的资源释放。

```sh
cargo build --locked --release -p rui-consumer-tests --features profile-updates --example recovery
target/release/examples/recovery --empty-cycles
target/release/examples/recovery --cycles
```

每进程须有按序 5 条 `hidden=true quiet=true released=true`，5 条各 10 个样本的最小化记录，末行 `cycles_passed=true`。

### Metal 资源计数与进程物理占用

前面的系统图形分类与这里的设备计数不是同一个指标。macOS、Apple M3、Release，使用 GPUI 0.3.0 的原生窗口和离屏渲染器。仅测试消费者在 `metal-probe` 下可选启用。GPUI 在 macOS 通过 `MTLCopyAllDevices` 选择设备；本探针仅接受单设备，保留该对象，各轮边界复核 registryID 和对象身份。没有读取 GPUI 的私有字段。计数器本身持有设备，因此这是设备已初始化、进程尚未退出的观测。

- `device_bytes` 是 Metal 设备报告的 `currentAllocatedSize`，非独占显存、驻留页或全部系统图形资源；`footprint_mb` 是本进程 `ri_phys_footprint`，按十进制 MB。两者同一采样点先后读取，**不能相加或相减**。只统计 `gpu_cycle=` 行；离屏另有 `cycle=` 的 malloc 统计，时刻不同。
- 每个场景独立进程。实窗每组 5 轮开关，开窗 1.2 秒后开始 60 步，每步等待 18 ms，每 10 步采一次；空窗更新 Store，十万行窗口滚动 32 逻辑像素。随后停止驱动 2.2 秒再采，系统最小化并核对平台标记、发布一万次，观察后关窗，关窗后等 2.2 秒。每轮要求活动段至少 54 次根构建及绘制，发布期间不重建不绘制、根标记释放且 GPUI 窗口清空。两组驱动不同，不能将组间差异全归因于列表内容。

**实窗**。两组共 10 轮均通过，每轮活动段记录 60 次根构建与 60 次绘制，非物理输入或逐帧呈现测量；只检查可见性，不要求前台独占。每格为「设备资源字节 / 进程物理占用 MB」，每项分别取中位数。活动期每组 30 笔，其他阶段每组 5 笔。

| 实窗 | 连续驱动 | 停止 2.2 秒 | 最小化观察后 | 关闭 2.2 秒后 |
|---|---:|---:|---:|---:|
| 空窗 | 4,407,296 / 81.45 | 4,407,296 / 31.52 | 4,407,296 / 31.56 | 2,572,288 / 29.62 |
| 十万行 | 8,110,080 / 114.23 | 8,110,080 / 57.13 | 8,110,080 / 56.95 | 4,669,440 / 53.10 |

十万行每轮活动期物理占用中位数相对同轮停滚高 55.00–57.88 MB。30 次活动期采样中有 29 次设备资源字节与同轮停滚时完全相同，空窗是 25/30。窗口关闭后设备计数不为零：十万行前三轮 4,669,440 字节、后两轮 5,718,016 字节，共上升 1 MiB。五轮不足以判定累积泄漏或上限。

**离屏**。每组 30 轮，截图后读取 open，关闭并退出自动释放池后读取 closed。首轮 before 均为 81,920 字节；空窗 open 均为 3,358,720，十万行均为 4,440,064；两组所有 closed 及后续 before 均为 1,261,568。另跑 5 轮 text 对照，无设备采样行，不记成零。离屏渲染器与实窗缓冲池生命周期不同，不合并统计。

**结论**：设备资源计数的变化不能解释本次停止刷新后几十 MB 的回落。早期 `footprint` 的图形分类覆盖范围更广，实测结果并不矛盾。不能把这些字节都归到某个 Metal 缓冲、Rust 堆或某个框架缓存，也不能据此宣称更换渲染器能省下固定数值。驱动和系统合成器的具体归属尚未分离。

```sh
cargo build --locked --release -p rui-consumer-tests --features metal-probe --example recovery
bin=target/release/examples/recovery
RUI_SAMPLE_METAL=1 "$bin" --empty-cycles
RUI_SAMPLE_METAL=1 "$bin" --cycles
RUI_SAMPLE_METAL=1 "$bin" --offscreen metal empty 30
RUI_SAMPLE_METAL=1 "$bin" --offscreen metal rows 30
RUI_SAMPLE_METAL=1 "$bin" --offscreen text rows 5
```

分别保存各自完整输出。实窗每轮须有 before、open、6 次 active、idle、hidden、closed 和上节全部关闭检查；离屏 Metal 每轮须有 before、open、closed。缺失完成标记、阶段或设备不唯一时不统计。

**同一实窗进程的系统图形分类**。另跑两次十万行 `--cycles`，各 5 轮，每次只针对本轮探针 PID 执行 `/usr/bin/footprint -f bytes -w -p <PID>`。父进程逐行读探针标准输出，每轮第一次收到 `stage=active` 立即采一次，第六次收到后延时再采。外部采样有成本，与上表独立。读取 Dirty、Reclaimable 列，不把两列相加，也不把分类重复加到总量。

- 第一组延时 1.85 秒，只有 2/5 轮看到 `Owned physical footprint (unmapped) (graphics)` 的 Dirty 降低 48 MiB；另三轮外部读数尚未回落，而程序自身 2.2 秒时已下降。**不能把这两个时间点当成同时取样。**
- 第二组只改延时为 2.06 秒。5 次停滚采集每次耗时小于 0.092 秒。前 4 轮该分类 Dirty 比活动期分别下降 48、48、47.5625、47.5625 MiB，Reclaimable 增加 40、48、48、48 MiB；第 5 轮 Dirty 反而高 0.4375 MiB，2.2 秒时进程物理占用才确认已低于活动期。5 轮 `IOSurface` Dirty 均保持 1.5 MiB，`IOAccelerator (graphics)` Dirty 变化不超过 2.27 MiB。第 2–5 轮设备计数从第一次活动采样到静置时完全相同，第 1 轮增加 2 MiB。
- 两组均为同一构建，但跨进程、非同步采集，不把 2/5 和 4/5 解释成回收概率或固定时限。证据指向系统记账中的未映射图形分类变化，而不是十万条记录重新分配；不能凭分类指定驱动内部缓冲或断定这些页已经物理释放。
