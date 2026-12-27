import { useState } from 'react'
export default function App() {
  const [count, setCount] = useState<number>(0)
  return <button onClick={() => setCount(count + 1)}>count is {count}</button>
}
