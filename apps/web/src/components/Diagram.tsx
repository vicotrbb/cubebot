import { useEffect, useId, useState } from 'react'

const mermaid = () => import('mermaid').then((module) => module.default)

function dark() {
  const theme = document.documentElement.dataset.theme
  return theme
    ? theme === 'dark'
    : matchMedia('(prefers-color-scheme: dark)').matches
}

// Mermaid parses plain colours only, so these repeat the planes in tokens.css.
const DAY = {
  primaryColor: '#f3f3f3',
  primaryBorderColor: '#8b8b8b',
  primaryTextColor: '#171717',
  secondaryColor: '#f3f3f3',
  tertiaryColor: '#ffffff',
  lineColor: '#4a4a4a',
}
const NIGHT = {
  darkMode: true,
  primaryColor: '#1b1b1b',
  primaryBorderColor: '#858585',
  primaryTextColor: '#ffffff',
  secondaryColor: '#1b1b1b',
  tertiaryColor: '#121212',
  lineColor: '#a6a6a6',
}

/** Agents and people write the source, so scripts in it stay inert. */
function useDiagram(source: string) {
  const id = useId().replaceAll(/[^a-zA-Z0-9]/g, '')
  const [drawn, setDrawn] = useState<{ svg?: string; error?: string }>({})
  useEffect(() => {
    let current = true
    const draw = window.setTimeout(async () => {
      try {
        const library = await mermaid()
        library.initialize({
          startOnLoad: false,
          securityLevel: 'strict',
          suppressErrorRendering: true,
          theme: 'base',
          themeVariables: dark() ? NIGHT : DAY,
          fontFamily: "'Geist', system-ui, sans-serif",
        })
        const { svg } = await library.render(`diagram${id}`, source)
        if (current) setDrawn({ svg })
      } catch (error) {
        if (current) setDrawn({ error: String(error).split('\n')[0] ?? '' })
      }
    }, 300)
    return () => {
      current = false
      window.clearTimeout(draw)
    }
  }, [id, source])
  return drawn
}

export function Diagram({ source }: { source: string }) {
  const { svg, error } = useDiagram(source)
  if (error)
    return (
      <p className="kb-diagram__error small" contentEditable={false}>
        This diagram has a mistake: {error}
      </p>
    )
  if (!svg)
    return <div className="skeleton kb-diagram__wait" contentEditable={false} />
  return (
    <div
      className="kb-diagram__art"
      contentEditable={false}
      // Rendered by mermaid in strict mode, which sanitizes what it emits.
      dangerouslySetInnerHTML={{ __html: svg }}
    />
  )
}
