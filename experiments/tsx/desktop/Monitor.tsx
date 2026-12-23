import { reactive } from "rui"
import { Button } from "rui-kit"
import { system } from "rust:monitor"
import { Records } from "desktop:records"

export default function App() {
  const ui = reactive({ detail: true })
  const status = () => ui.detail ? system.loadLevel() : "已折叠"
  return (
    <div class="size-full flex flex-col bg-[#fafafa] text-[#1e2126] p-4 gap-3 text-[14px]">
      <div class="flex items-center justify-between h-[32px]">
        <text class="text-[17px] font-bold">系统监控</text>
        <Button onClick={() => ui.detail = !ui.detail}>切换详情</Button>
      </div>
      <div class="flex items-center h-[24px] gap-2">
        <text>CPU (%)</text>
        <text class="w-[46px] h-[24px] font-bold">{system.cpu}</text>
        <text>已用内存 (MiB)</text>
        <text class="w-[76px] h-[24px] font-bold">{system.memoryMib}</text>
        <text class="w-[164px] h-[24px] text-[#255f51]">{status()}</text>
      </div>
      <div class="flex items-center h-[24px] gap-2">
        <text>采样序号</text>
        <text class="w-[100px] h-[24px]">{system.sequence}</text>
        <text>运行时间 (秒)</text>
        <text class="w-[70px] h-[24px]">{system.elapsed}</text>
      </div>
      <div class="h-px bg-[#d6d8d9]"/>
      <text class="font-bold">虚拟列表 · 100,000 条测试记录</text>
      <Records />
    </div>
  )
}
