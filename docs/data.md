# 虚拟列表与表格

[组件索引](kit.md) · [组件状态和回调](components.md) · [无窗交互测试](../crates/rui-kit/tests/data.rs)

`VirtualList` 展示每行的第一个文本单元，`Table` 展示固定表头和多列。需要多选、横向滚动或单元格编辑时用 [DataGrid](#datagrid多选与单元格编辑)。这些控件使用同一份 `Rows` 时，滚动和焦点仍各自独立。下面的 `src/Orders.rui` 让两个单选控件共用选中项：

```jsx
use rui_kit::{Row, Rows, Table, VirtualList};

struct State {
    rows: Rows,
    selected: String,
}

impl Default for State {
    fn default() -> Self {
        let rows = Rows::new((0..10_000).map(|i| {
            Row::new(format!("order/{i}"), [format!("订单 {i}"), format!("仓库 {}", i % 8)])
        }));
        Self { rows, selected: String::new() }
    }
}

impl State {
    fn select(&mut self, id: String) { self.selected = id; }
}

fn Orders() -> View {
    let headers = vec!["订单".into(), "仓库".into()];
    return (
        <div class="flex flex-col gap-4">
            <VirtualList rows={state.rows.clone()} value={state.selected.clone()}
                height={96.0} onChange={State::select}/>
            <Table rows={state.rows.clone()} value={state.selected.clone()}
                headers={headers} onChange={State::select}/>
        </div>
    );
}
```

## 数据与选择

- `Row::new(id, cells)` 接受可转成 `String` 的业务 ID 和文本序列，例如 `Row::new("user/42", ["林川", "运营"])`。显示文本可以相同，ID 必须非空且在快照内唯一。请不要用排序后的位置代替业务 ID。
- `Rows::new` 接受 `Row` 数组、向量或迭代器。构造时建立 ID 到位置的索引；遇到重复或空 ID，快照只保留诊断，控件不挂载可交互行。`Rows::default()` 是有效的空数据。
- 数据和索引通过 `Rc` 共享。增删行、更换 ID 或改变列数时重新构造 `Rows`，改单行用 `replace`，排序用 `sorted_by`；不要在组件函数的 `let` 或模板表达式里每帧重建。虚拟化减少的是行元素的构造和绘制，**不是**按需加载数据。完整文本和索引仍在内存中。
- `Rows` 的 `PartialEq` 和 `Eq` 比较有效快照的数据与排序视图身份，不逐个比较单元格。克隆值相等，分别建表或重新排序得到的快照即使文本完全一样也不相等。无效快照比较诊断文本。可将 `rows.clone()` 放进实现 `PartialEq` 的视图输入。
- `Table` 和 `VirtualList` 自动复用[行内容区](../crates/rui-kit/src/data/viewport.rs)。优先传递 `rows.clone()`，相同视图无需逐行比较。换快照但行数不变时，只检查上次实际绘制的范围（包括部分可见行），不扫描中间的离屏行。共享行先比较引用，否则比较业务键和控件读取的单元格：列表只看第一列，表格看表头对应的全部列（包括被裁剪的列）。例如两个控件共用一份两列数据时，只改第二列会更新两列表格，但列表可以复用行内容。若绘制范围不可用或不可靠，保守重建。
- 选择位置或选中键、主题、高度、列数或列宽变化会使行内容区失效。即使复用，也会保存最新快照和回调，滚动时显示最新数据，点击调用最新处理函数。表头及键盘处理不在缓存内。滚动、布局变化和 GPUI 刷新仍可能重绘。启用辅助功能时跳过缓存，确保每帧都生成可访问节点。见[万行列表回归](../crates/rui-kit/src/data/viewport/tests.rs)。
- 对 `Table` 和 `VirtualList`，`value: String` 是唯一的选中来源。空字符串或未命中的 ID 不选中任何行。点击或键盘导航仅通过 `onChange`（Rust 字段 `on_change: rui::Callback<String>`）请求新 ID，不重复发送当前 ID。父组件可接受或拒绝。数据变化不会自动发事件；原 ID 被删除后不会选中原位置上的另一行。
- 两者可传 `disabled={true}`（默认 `false`）。禁用时仍能滚动浏览，保留选中项、当前排序标识和列宽，父组件更新仍生效；行和表头不再提供激活动作，也不能用键盘或拖动调整列宽。恢复时不会重置滚动位置或补发请求。只需禁止排序时省略 `onSort` 即可，不必禁用整张表。可在[工作台数据页](../examples/workbench/src/DataDesk.rui)选中末行后切换「禁用预览操作」验证。

`rows.sorted_by(|a, b| a.cells[0].cmp(&b.cells[0]))` 返回新视图，不改变原快照。比较器自行处理缺失单元格、数字和语言排序规则。新视图共享行和 ID 索引，只保存展示顺序及其逆映射。等值项保留**调用时的展示顺序**；若切换排序列后要恢复原始顺序，始终从原快照调用。无效快照原样保留错误。参见[三列排序和虚拟滚动实测](performance.md)。

若显示值经过舍入，不要从字符串还原排序键。把原始键和行按相同顺序收集一次：

```rust
let rss = [2049_u64, 2048, 2050];
let rows = Rows::new(rss.iter().enumerate().map(|(i, kb)| {
    Row::new(i.to_string(), [format!("{:.1}", *kb as f64 / 1024.)])
}));
let sorted = rows.sorted_by_source_index(|a, b| rss[a].cmp(&rss[b]));
assert_eq!(sorted.row_at(0).unwrap().id, "1"); // 三行都显示 2.0
```

比较器收到的是 `Rows::new` 的零基输入下标，换序或 `replace` 不改变它；`row_at` 接收的是当前展示下标，越界或快照无效返回 `None`。连续排序时相等项保留上一视图顺序。筛选后重新建表也要同步筛选键，修改排序字段时同步更新外部键并重排。

## 按 ID 更新一行

沿用上面的订单数据，修改仓库时只需取出并替换一行：

```rust
fn move_order(rows: &mut Rows, id: &str, warehouse: String) -> Result<bool, String> {
    let mut row = rows.get(id).ok_or_else(|| format!("找不到订单 {id}"))?.clone();
    let cell = row.cells.get_mut(1).ok_or("订单缺少仓库列")?;
    *cell = warehouse;
    rows.replace(row)
}
```

- `rows.get(id)` 返回 `Option<&Row>`，与当前排序无关。ID 不存在或快照无效时返回 `None`。
- `rows.replace(row)` 按传入行的 ID 定位。内容改变返回 `Ok(true)`；相同返回 `Ok(false)`，保留原快照身份。ID 不存在、单元格数与该行原来不一致或快照无效时返回 `Err(String)`，不修改原数据。这是数据更新接口，不是表格内置编辑器。
- 替换保留当前显示顺序，**不会自动重排**。如果改动影响排序或筛选条件，需重新排序或筛选。之前克隆的快照和从它派生的排序视图仍看到旧内容。若同时保存原始数据和排序视图，先更新原始数据，再同步展示视图，不能期望两者一起改变。

[实现](../crates/rui-kit/src/data/mod.rs)按每页 256 行组织行引用。与旧快照共享数据时，一次修改最多复制 ⌈行数 / 256⌉ 个页引用和 256 个行引用，不复制其他行的字符串、ID 索引或排序索引。代价是建表时每行多一次 `Rc` 分配。只修改离屏行（包括已滚出视口的首行）可以复用行内容区；可见行发生变化仍会重建该区域，不保证 GPUI 只重绘一个单元格。

索引只存源行号，ID 字符串只保留在行里。查找时用哈希定位候选，再对照该行的完整 ID，不把哈希相等当作 ID 相等。排序改变的是展示顺序，不需要重建索引；`replace` 不允许改键，所以旧视图和新视图可以共用索引。代价是随机按键查找需要额外访问行数据，见[内存与查找对照](performance.md#行索引内存对照)。虚拟列表和表格按位置绘制行，不需要逐格按 ID 查找。

### 单行替换实测

2026-12-24，macOS arm64，工作区 Release，三列文本，每种方式预热一次、测量 21 次。表中为中位数 / P95。

| 行数 | 克隆原始向量并重建快照 | 克隆快照并替换一行 |
|---:|---:|---:|
| 10,000 | 2.204 / 2.856 ms | 1.791 / 3.459 µs |
| 100,000 | 13.795 / 14.088 ms | 1.833 / 4.125 µs |

[基准](../crates/rui-kit/src/data/rows_tests.rs)在保留旧数据的情况下，对比克隆 `Vec<Row>`、替换一行再调用 `Rows::new`，与 `rows.clone()` 后调用 `replace`。不计新行构造、结果释放、重新排序、通知和绘制，不代表窗口延迟或内存收益。

```sh
cargo test --locked --release -p rui-kit --lib row_edit_cost -- --ignored --nocapture
```

## 可选的受控列排序

`Table` 不比较单元格，也不调整行序。父组件决定是否接受 `onSort` 请求，并将已生效的排序和按展示顺序构造的 `Rows` 一起传回。下面是[工作台数据页](../examples/workbench/src/DataDesk.rui)的排序绑定（仅展示表格，沿用原文件的导入、状态和 `#[rui::project]` 函数，模板读取 `view`，事件仍绑定 `State` 的方法）：

```jsx
fn DataDesk() -> View {
    return (
        <Table rows={view.rows.clone()} headers={vec!["记录编号".into(), "来源".into(), "批次".into()]}
            sort={view.sort} onSort={State::sort}
            height={256.} value={view.selected.clone()} onChange={State::select}/>
    );
}
```

- `sort: Option<Table::Sort>` 只控制表头指示。`Table::Sort::Ascending(0)` 表示第一列升序，`Descending(1)` 表示第二列降序；`column()` 返回从零开始的列下标。可以直接传 `Table::Sort`。省略、传 `None` 或列下标越界时，没有生效列。
- `onSort`（Rust 字段 `on_sort: Option<rui::Callback<Table::Sort>>`）使各列表头可激活。点击表头，或聚焦后按 Enter / 空格，才发出一次请求。切换列先请求升序；再次激活已生效列则请求相反方向。未排序的可交互列显示 `↕`，生效列显示 `↑` 或 `↓`。不传回调可只读显示排序，不增加焦点位置。
- 父级若忽略请求，指示、行序和选择都不变，下一次激活仍按原状态请求。接受时保留业务 ID；重排行不触发 `onChange`。工作台只在初始化、改变条数时生成记录，接受排序时从原快照生成视图，对等值项保留原始编号顺序。若数据来自服务端，也可等新结果返回再更新 `sort` 和 `rows`。

## 视口与交互

`height: f32` 表示数据区的逻辑像素高度，默认 256，有限值限制在 32–4096，非有限值回退到默认值。行高固定为 32。`Table` 在数据区上方另占 32 像素显示 `headers: Vec<String>`，至少需要一个标题。列默认按标题数量等宽分配；缺少的单元留空，多余的忽略。长文本按单行截断。不支持变高行、横向滚动、单元格编辑或多选。

设置 `resizable={true}` 后，可拖动表头列边界，或用 Tab 聚焦分隔线后按左右键每次调节 8 逻辑像素。只改变相邻两列，不会触发排序。每列优先保留 64 像素，其余空间按调整后的比例分配；空间不足时临时等分。表头和虚拟行共用同一帧的列宽。增删、重排或改名导致标题序列改变时重置列宽偏好。见[分栏和列宽测试](../crates/rui-kit/tests/layout.rs)。

Tab / Shift-Tab 在控件间移动。默认每个数据控件只占一个焦点位置；传入 `onSort` 后，Tab 先进入表格，再依次聚焦各列表头。表格和表头聚焦时均可导航行：上下键移动一行，PageUp / PageDown 移动一页完整行，Home / End 到首行或末行；到达边界不循环。尚未选中时，向下从首行开始，向上从末行开始。滚轮只滚动视口，不改变选择。父组件接受新 ID，或重排使选中 ID 移到新位置时，视口按需滚到该行；普通重绘不会把手动滚动的位置拉回。

两个组件都在当前渲染中读取最近的 `Theme`。定高行用空布局节点向 GPUI `uniform_list` 提供高度，测量不构建业务内容。真正显示首行时仍构建完整的行、交互和无障碍节点。构建可见行时，使用本帧捕获的数据、配色和回调，不保存 `Scope`。运行 `cargo test -p rui-kit --test data` 可复核：一万行、两列、96 像素数据区，初始和滚动 5,000 行后均绘制 3 行；另有表头、键盘、拒绝更新、重排缩减和嵌套主题测试。

## DataGrid：多选与单元格编辑

用 `DataGrid` 时，父组件持有选中键集合和数据快照。下面的 [Stock.rui](../tests/consumer/src/Stock.rui) 接受选择，但拒绝空白编辑；省略 `onEdit` 就是只读多选表。

**只读不等于禁用。** 要同时禁止选择和编辑，传 `disabled={true}`（默认 `false`）。两轴仍可滚动，父级仍可更新数据和选中键。禁用会取消未提交的草稿，不调用 `onEdit`；重新启用后可以 Tab 回到原来的格子，不自动打开编辑栏。行被移除则原光标失效。自定义展示可读取 `cell.disabled`，与 `selected`、`current` 分开判断。见[工作台万行网格](../examples/workbench/src/GridDesk.rui)。

```jsx
use rui_kit::{DataGrid, Row, Rows};
use std::collections::BTreeSet;

struct State {
    rows: Rows,
    selected: BTreeSet<String>,
    heights: DataGrid::RowHeights,
}

impl Default for State {
    fn default() -> Self {
        let rows = Rows::new([
            Row::new("A", ["茶叶", "上海", "上架"]),
            Row::new("B", ["咖啡", "北京", "待检"]),
            Row::new("C", ["牛奶", "杭州", "冷藏"]),
        ]);
        let heights = DataGrid::RowHeights::new([("B", 64.)]);
        Self { rows, selected: BTreeSet::new(), heights }
    }
}

impl State {
    fn select(&mut self, ids: BTreeSet<String>) { self.selected = ids; }

    fn edit(&mut self, edit: DataGrid::Edit) {
        if edit.value.trim().is_empty() { return; }
        let Some(mut row) = self.rows.get(&edit.id).cloned() else { return; };
        let Some(cell) = row.cells.get_mut(edit.column) else { return; };
        *cell = edit.value;
        self.rows.replace(row).expect("原 ID 和列数不变");
    }
}

fn status(cell: DataGrid::Cell<'_>) -> Option<rui::native::View> {
    use rui::native::gpui::{div, prelude::*, px, rgb};
    if cell.column != 2 { return None; }
    Some(div().rounded_sm().px(px(6.)).border_1()
        .border_color(rgb(cell.theme.accent))
        .child(cell.text?.to_owned()).into_any_element())
}

fn Stock() -> View {
    let headers = vec!["品名".into(), "仓库".into(), "状态".into()];
    return (
        <DataGrid label="库存" rows={state.rows.clone()} headers={headers}
            height={96.} column_width={180.} value={state.selected.clone()}
            row_heights={state.heights.clone()} cell_renderer={DataGrid::CellRenderer::new(status)}
            onChange={State::select} onEdit={State::edit}/>
    );
}
```

- **选中行和当前格分开。** 单击或上下键、Home / End、PageUp / PageDown 请求单选；Ctrl / Cmd 单击或空格切换一行。Shift 单击或 Shift 加纵向导航键按当前展示顺序选中连续区间，Ctrl / Cmd + Shift 单击追加区间。锚点是最近一次非范围操作的业务键，移除后下一次范围操作从目标行重新开始。左右键只移动当前格。父组件拒绝请求时，光标和锚点仍移动，选中底色只认 `value`。切换和追加会保留集合中暂时不可见的键。
- **编辑请求不直接写数据。** 双击已有单元格或在当前格按 Enter，表格下方出现 32 像素高的单行编辑栏，显示业务键和列名。Enter 在内容变化时发出 `DataGrid::Edit { id, column, value }`，列下标从 0 开始。Escape 或普通失焦取消，输入法组字期间不提交。编辑栏不随虚拟行卸载；重排保留编辑目标，删除目标、外部改写目标值、改变标题序列或撤销 `onEdit` 会丢弃草稿。缺失单元格不可编辑。
- **单元格展示可以替换。** `cell_renderer` 接收借用的 `Cell`，可读 `row`、从 0 开始的绝对列号 `column`、`header`、`text`、选中状态 `selected`、光标状态 `current` 和当前 `theme`。缺格是 `None`，已有空字符串是 `Some("")`。返回 `None` 继续用原文本。示例只给状态列画边框，使用 Rui 重导出的 GPUI，不需要另装 GPUI。
- **展示与编辑分离。** 渲染函数可能用于缓冲列或重复布局，必须无副作用。返回的原生视图应只做展示，不要嵌入需要独立焦点、点击或持久状态的控件。内容裁剪在单元格内，外层仍用原文本作为辅助名称和编辑值；自定义图形应与原文含义一致。
- **行高按业务键指定。** 默认 32 逻辑像素；`row_heights` 只指定例外，不自动测量内容。有限值限制到 32–4096，非有限值恢复默认，重复键最后一个生效，当前不存在的键忽略。示例把 B 行设为 64，即使排序也随 B 移动。PageUp / PageDown 按正文视口高度移动，至少尝试前进一行；从其他行用键盘进入超高行时对准行中部。
- **避免逐帧重算。** 把 `RowHeights` 保存在状态中并传入克隆。没有匹配的例外时仍用等高虚拟列表；有例外时按当前展示顺序建立稀疏高度索引。相同配置和行序下，`Rows::replace` 修改内容可继续复用；更换配置、重建数据或重排时重新定位。旧模板和 builder 可省略新属性；手写 `DataGrid::Props` 结构体字面量需补 `row_heights: Default::default(), cell_renderer: None, disabled: false`。
- **表头与正文共用横向滚动位置。** `column_width` 为每列最小逻辑像素宽度，默认 160，有限值限制在 64–4096。空间充足时等分，超出时用横向滚轮、触控板或左右键查看。默认行高、`height` 和标题要求同 `Table`。不提供 `Table` 的表头排序、拖动列宽和行区缓存。要调整顺序，传入新的 `Rows` 排序视图。
- **宽表同时虚拟化行和列。** 当前实现对 8 列以内的表直接布局；超过 8 列后，表头和每个可见行只构建可见列及左右各至多一列缓冲。辅助功能树仍报告完整列数和从 1 开始的绝对列号；`Edit.column` 仍从 0 开始，滚动不会把草稿转给新出现的列。虚拟化减少的是界面元素，业务数据和传入的 `headers` 仍是全量的。

运行 `cargo test --locked -p rui-kit --test grid` 可复核[无窗交互测试](../crates/rui-kit/tests/grid.rs)，包括万行滚动后的点击定位、父级拒绝、重排及组字期间的提交保护。组字测试通过 GPUI 编辑器注入预编辑文本，不代替真实输入法验收。

## 进程观察

[界面](../examples/monitor/src/Monitor.rui)只依赖公开 API。运行 `cargo run --locked -p rui-monitor` 可用模拟数据试验：按 CPU 排序、点击一行、搜索名称或 PID，再清空搜索词。排序和筛选不会把选择转交给同一行号的另一个进程。展开「采样方式」不重新生成同一份表格。

- 默认每次发布 1,000 条确定性记录，不读取本机进程。macOS 和 Linux 可主动运行 `cargo run --locked -p rui-monitor -- --system`。使用本机 `ps` 的 CPU 百分数，不是 Rui 计算的一秒差分；RSS 从 KiB 换算为 MiB，不是 macOS 的物理占用指标。短名称受系统工具限制。示例不请求提权。
- [采样线程](../examples/monitor/src/feed.rs)完成一次采集后等待一秒再读，只排除此次启动的 `ps` 自身。成功时在后台比较进程记录，内容及身份相同则复用数据引用；失败沿用最近成功数据并显错。关闭最后一个 Feed 时唤醒等待中的线程，不在 UI 线程等待外部命令。Store 只发布最新快照，不是事件队列。
- 键由 PID 和首次连续观察到该名称的采样序号组成。已观察到的消失或改名会切断身份；两次采样之间同名进程复用 PID 无从区分，不能将此键用于操作系统控制。过滤掉选择只隐藏详情。
- 父组件保留筛选框和采样状态，按不可变数据引用与过滤词缓存[筛选结果](../examples/monitor/src/grid.rs)。[ProcessGrid](../examples/monitor/src/ProcessGrid.rui) 管理排序和选中键，在组件实例内只保留当前匹配结果的一份格式化行和一个排序视图。切换排序只重排源下标，不重复生成单元格或 ID 索引。CPU 和 RSS 用原始数值比较，同值按 PID 升序。无筛选时保留 9 行高度，筛选时按结果为 1–9 行留出空间；高度通过 Props 传入，清空筛选后恢复，排序与选择不重置。只有状态变化时可以跳过整个网格构建；进程数据改变仍需重新生成匹配行。用 `cargo test --release --locked -p rui-monitor table_cost -- --ignored --nocapture` 对比两条路径。计时包括筛选及排序、行格式化与构建快照或读取缓存，不含数据采集、布局和绘制。

## 为虚拟视口提供自己的模板

[可编译的调用者](../tests/consumer/src/VirtualParts.rui)同时提供一维行和二维单元格；[行模板](../tests/consumer/src/TagRow.rui)不接触 GPUI。库只需依赖 Rui 和 Kit 的公开接口。

- `VirtualList` 的普通文本行接口保留。自定义定高行用 `VirtualList::Projected`。`Source::new(order, key)` 取显示顺序和业务键函数，键须在整个快照唯一。只查询当前带内和定位目标的键，不扫描整个数据集排重。行片段接收 `Item`，其中 `position` 是显示位置，`index` 是原数据索引；通过 `select` 和 `action` 请求更新。光标、选中值、禁用和按键策略由调用者提供。
- 默认在父级重新构建时刷新行内容。只有顺序、数据、上下文与片段捕获均不可变时才用 `Source::immutable`；任一变化都必须更换顺序的 Rc，不能原地改值。通过 Item 发出的动作使用最新处理器。参考 [TreeBody](../crates/rui-kit/src/data/TreeBody.rui)。
- `DataGrid` 默认保留多选与编辑。通过 `header_part: Part<DataGrid::Heading>` 和 `cell_part: Part<DataGrid::CellContent>` 定制内容；`header_labels` 可单独表达可访问名称和排序方向。数据列号从 0 开始，单元格身份包含行键和列。`single` 限制为至多一个选中键。`fit_columns` 是定高、单选的紧凑纯文本路径，可带表头片段，不能同时使用编辑、变高行或自定义单元格。仅在该紧凑路径下，`resizable` 开启相邻列调整，`on_resize` 接收列号及两侧宽度。排序仍由上层处理。
- 预览期的 `rui_kit::primitives::{TreeViewport, TableViewport}` 到 0.5 前只转发给以上实现，不再维护独立原生视口。新代码直接使用公开宿主。
