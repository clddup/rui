import { reactive } from "rui"
import { Records } from "scroll:fixture"

export default function App() {
  const state = reactive({ selected: "R-00001" })
  return (
    <div class="size-full flex flex-col bg-[#ffffff] text-[#1d1d1d]">
      <div class="h-[40px] flex items-center px-3 text-[14px]">
        <text>{`当前记录   ${state.selected}`}</text>
      </div>
      <Records value={state.selected} onChange={id => state.selected = id} />
    </div>
  )
}
