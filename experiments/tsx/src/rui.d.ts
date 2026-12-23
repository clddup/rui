declare namespace JSX {
  interface Element { readonly __native: unique symbol }
  interface ElementChildrenAttribute { children: {} }
  interface IntrinsicElements {
    div: { class?: string; children?: Element | Element[] }
    text: { class?: string; children: string | number }
  }
}

declare module "rui" {
  type Widen<T> = T extends boolean ? boolean : T extends number ? number : string
  export function reactive<T extends Record<string, string | number | boolean>>(initial: T): { [K in keyof T]: Widen<T[K]> }
}

declare module "rui-kit" {
  export function Button(props: {
    children: string | number
    disabled?: boolean
    onClick: () => void
  }): JSX.Element
}
