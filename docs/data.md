# 虚拟列表与表格

[组件索引](kit.md) · [组件状态和回调](components.md) · [无窗交互测试](../crates/rui-kit/tests/data.rs)

`VirtualList` 展示每行的第一个文本单元，`Table` 展示固定表头和多列。两者使用同一份 `Rows` 时，滚动和焦点仍各自独立。下面的 `.rui` 组件让两个控件共用选中项：

```jsx
<script>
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
</script>

<div class="flex flex-col gap-4">
    <VirtualList rows={state.rows.clone()} value={state.selected.clone()}
        height={96.0} onChange={State::select}/>
    <Table rows={state.rows.clone()} value={state.selected.clone()}
        headers={vec!["订单".into(), "仓库".into()]} onChange={State::select}/>
</div>
```

## 数据与选择

- `Row::new(id, cells)` 接受可转成 `String` 的业务 ID 和文本序列，例如 `Row::new("user/42", ["林川", "运营"])`。显示文本可以相同，ID 必须非空且在快照内唯一。请不要用排序后的位置代替业务 ID。
- `Rows::new` 接受 `Row` 数组、向量或迭代器。构造时建立 ID 到位置的索引；遇到重复或空 ID，快照只保留诊断，控件不挂载可交互行。`Rows::default()` 是有效的空数据。
- 数据和索引通过 `Rc` 共享。只在业务数据改变、排序或筛选时重建 `Rows`，不要在模板表达式里每帧重建。虚拟化减少的是行元素的构造和绘制，**不是**按需加载数据。完整文本和索引仍在内存中。
- `value: String` 是唯一的选中来源。空字符串或未命中的 ID 不选中任何行。点击或键盘导航仅通过 `onChange`（Rust 字段 `on_change: rui::Callback<String>`）请求新 ID，不重复发送当前 ID。父组件可接受或拒绝。数据变化不会自动发事件；原 ID 被删除后不会选中原位置上的另一行。

## 可选的受控列排序

`Table` 不比较单元格，也不调整行序。父组件决定是否接受 `onSort` 请求，并将已生效的排序和按展示顺序构造的 `Rows` 一起传回。下面是[工作台数据页](../examples/workbench/src/DataDesk.rui)的关键绑定：

```jsx
<Table rows={state.rows.clone()} headers={vec!["记录编号".into(), "来源".into(), "批次".into()]}
    sort={state.sort} onSort={State::sort}
    height={256.} value={state.selected.clone()} onChange={State::select}/>
```

- `sort: Option<Table::Sort>` 只控制表头指示。`Table::Sort::Ascending(0)` 表示第一列升序，`Descending(1)` 表示第二列降序；`column()` 返回从零开始的列下标。可以直接传 `Table::Sort`。省略、传 `None` 或列下标越界时，没有生效列。
- `onSort`（Rust 字段 `on_sort: Option<rui::Callback<Table::Sort>>`）使各列表头可激活。点击表头，或聚焦后按 Enter / 空格，才发出一次请求。切换列先请求升序；再次激活已生效列则请求相反方向。未排序的可交互列显示 `↕`，生效列显示 `↑` 或 `↓`。不传回调可只读显示排序，不增加焦点位置。
- 父级若忽略请求，指示、行序和选择都不变，下一次激活仍按原状态请求。接受时保留业务 ID；重排行不触发 `onChange`。工作台只在初始化、改变条数或接受排序时生成快照，对等值项保留原始编号顺序。若数据来自服务端，也可等新结果返回再更新 `sort` 和 `rows`。

## 视口与交互

`height: f32` 表示数据区的逻辑像素高度，默认 256，有限值限制在 32–4096，非有限值回退到默认值。行高固定为 32。`Table` 在数据区上方另占 32 像素显示 `headers: Vec<String>`，至少需要一个标题。列按标题数量等宽分配；缺少的单元留空，多余的忽略。长文本按单行截断。不支持变高行、横向滚动、列宽拖动、单元格编辑或多选。

Tab / Shift-Tab 在控件间移动。默认每个数据控件只占一个焦点位置；传入 `onSort` 后，Tab 先进入表格，再依次聚焦各列表头。表格和表头聚焦时均可导航行：上下键移动一行，PageUp / PageDown 移动一页完整行，Home / End 到首行或末行；到达边界不循环。尚未选中时，向下从首行开始，向上从末行开始。滚轮只滚动视口，不改变选择。父组件接受新 ID，或重排使选中 ID 移到新位置时，视口按需滚到该行；普通重绘不会把手动滚动的位置拉回。

两个组件都在当前渲染中读取最近的 `Theme`。GPUI `uniform_list` 延迟构造可见行和少量测量行时，使用本帧捕获的数据、配色和回调，不保存 `Scope`。运行 `cargo +1.100.0 test -p rui-kit --test data` 可复核：一万行、两列、96 像素数据区，初始和滚动 5,000 行后均绘制 3 行；另有表头、键盘、拒绝更新、重排缩减和嵌套主题测试。
