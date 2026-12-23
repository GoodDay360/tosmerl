import { readFileSync, writeFileSync, mkdirSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const palette = JSON.parse(readFileSync(resolve(root, 'src/theme/catppuccin.json'), 'utf8'))
const publicDir = resolve(root, 'public')
mkdirSync(publicDir, { recursive: true })

const flavors = Object.entries(palette)
const bootCss = flavors
  .map(([key, flavor]) => {
    const c = flavor.colors
    return `html[data-flavor="${key}"]{background:${c.base};color:${c.text};color-scheme:${flavor.dark ? 'dark' : 'light'};--boot-surface:${c.surface0};--boot-mauve:${c.mauve};--boot-base:${c.base};--boot-mantle:${c.mantle};--boot-crust:${c.crust};--boot-text:${c.text}}`
  })
  .join('\n')

const flavorBases = Object.fromEntries(flavors.map(([key, flavor]) => [key, flavor.colors.base]))

const bootJs = `(function(){try{var k='tosmerl.theme';var v=localStorage.getItem(k);var ok=${JSON.stringify(['system', ...flavors.map(([k]) => k)])};if(!v||ok.indexOf(v)===-1){v='mocha'}if(v==='system'){v=window.matchMedia&&window.matchMedia('(prefers-color-scheme: dark)').matches?'mocha':'latte'}var accents=${JSON.stringify(['rosewater', 'flamingo', 'pink', 'mauve', 'red', 'peach', 'yellow', 'green', 'teal', 'sky', 'blue', 'lavender'])};var a=localStorage.getItem('tosmerl.accent');if(!a||accents.indexOf(a)===-1){a='mauve'}var bases=${JSON.stringify(flavorBases)};var r=document.documentElement;r.setAttribute('data-flavor',v);r.setAttribute('data-accent',a);var l=document.getElementById('app-favicon');if(l){l.setAttribute('href','/favicon-'+v+'.svg?v=2')}var m=document.getElementById('app-theme-color');if(m&&bases[v]){m.setAttribute('content',bases[v])}}catch(e){document.documentElement.setAttribute('data-flavor','mocha')}})();\n`

const faviconSvg = (_key, flavor) => {
  const c = flavor.colors
  const ink = palette.mocha.colors.base
  const petal = 'M32 6.5C37.5 12.5 40 20 32 28.5C24 20 26.5 12.5 32 6.5Z'
  const petals = [0, 72, 144, 216, 288]
    .map((angle) => (angle === 0 ? `<path d="${petal}"/>` : `<path d="${petal}" transform="rotate(${angle} 32 32)"/>`))
    .join('')
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${c.mauve}"/><stop offset="1" stop-color="${c.pink}"/></linearGradient><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="64" height="64"><rect width="64" height="64" fill="white"/><polygon points="28.5,27 38.5,32 28.5,37" fill="black" stroke="black" stroke-width="2.4" stroke-linejoin="round"/></mask></defs><rect x="2" y="2" width="60" height="60" rx="17" fill="url(#g)"/><g fill="${ink}" mask="url(#m)">${petals}</g></svg>\n`
}

writeFileSync(resolve(publicDir, 'theme-boot.css'), bootCss + '\n')
writeFileSync(resolve(publicDir, 'theme-boot.js'), bootJs)
for (const [key, flavor] of flavors) {
  writeFileSync(resolve(publicDir, `favicon-${key}.svg`), faviconSvg(key, flavor))
  if (key === 'mocha') writeFileSync(resolve(publicDir, 'favicon.svg'), faviconSvg(key, flavor))
}
console.log('theme boot files generated')
