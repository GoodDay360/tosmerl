const ENTITIES: Record<string, string> = {
  amp: '&',
  lt: '<',
  gt: '>',
  quot: '"',
  apos: "'",
  nbsp: ' ',
}

export function plainText(value: string | null | undefined): string {
  if (!value) return ''
  const withLines = value.replace(/<br\s*\/?>/gi, '\n').replace(/<\/p>/gi, '\n')
  const stripped = withLines.replace(/<[^>]+>/g, '')
  const decoded = stripped.replace(/&(#x?[0-9a-fA-F]+|[a-zA-Z]+);/g, (match, entity: string) => {
    if (entity.startsWith('#x') || entity.startsWith('#X')) {
      const code = Number.parseInt(entity.slice(2), 16)
      return Number.isFinite(code) ? String.fromCodePoint(code) : match
    }
    if (entity.startsWith('#')) {
      const code = Number.parseInt(entity.slice(1), 10)
      return Number.isFinite(code) ? String.fromCodePoint(code) : match
    }
    return ENTITIES[entity.toLowerCase()] ?? match
  })
  return decoded.replace(/\n{3,}/g, '\n\n').trim()
}
