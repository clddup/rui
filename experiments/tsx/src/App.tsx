import { reactive } from "rui"
import { Button } from "rui-kit"
import { total } from "rust:cart"

export default function App() {
  const state = reactive({ quantity: 1, gift: false })
  const unitPrice: number = 2500
  const reset = () => {
    state.quantity = 1
    state.gift = false
  }

  return (
    <div class="size-full flex flex-col p-4 gap-3 bg-[#fafafa] text-[#202124] text-[14px]">
      <div class="flex items-center justify-between h-[32px]">
        <text class="font-bold text-[16px]">装订笔记本</text>
        <text class="text-[#686868]">¥25.00 / 本</text>
      </div>
      <div class="flex items-center justify-between h-[32px]">
        <text>数量</text>
        <div class="flex items-center gap-3">
          <Button disabled={state.quantity === 1} onClick={() => state.quantity--}>减少</Button>
          <text class="w-[20px]">{state.quantity}</text>
          <Button disabled={state.quantity === 9} onClick={() => state.quantity++}>增加</Button>
        </div>
      </div>
      <div class="flex items-center justify-between h-[32px]">
        <text>免费礼品包装</text>
        <Button onClick={() => state.gift = !state.gift}>{state.gift ? "已选择" : "未选择"}</Button>
      </div>
      <div class="h-px bg-[#dcdcdc]" />
      <div class="flex items-center justify-between h-[36px]">
        <text class="text-[18px] font-bold">{`合计   ${total(unitPrice, state.quantity)}`}</text>
        <Button disabled={state.quantity === 1 && !state.gift} onClick={reset}>重置</Button>
      </div>
    </div>
  )
}
