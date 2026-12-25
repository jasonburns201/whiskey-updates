import { invoke } from '@tauri-apps/api/core'
import { icons } from '../controls'
import { t } from '../i18n'
import { el, tx } from '../render'
import { state } from '../state'
import { esc } from '../ui'

interface Live {
  at: number
  cpu: number
  game: number
  ramFreeGb: number
  ramTotalGb: number
  fps: number | null
  disks: { name: string; busy: number }[]
  gpu: { load: number; usedGb: number; totalGb: number; temperature: number; watts: number } | null
}

export interface PcLog {
  recording: boolean
  live: Live | null
  name: string | null
  lines: string[]
  problem: string | null
}

let shown: PcLog | undefined
let timer: number | undefined

function renderPcLog(): string {
  return `<section class="pc-log" id="pc-log" aria-label="${tx('PC log')}">${body()}</section>`
}

function tile(label: string, value: string, detail = ''): string {
  return `<div class="pc-log-tile"><small>${tx(label)}</small><strong>${esc(value)}</strong>${detail ? `<small>${esc(detail)}</small>` : ''}</div>`
}

function tiles({ cpu, game, gpu, ramFreeGb, ramTotalGb, disks, fps }: Live): string {
  const busiest = disks.reduce((top, disk) => disk.busy > top.busy ? disk : top, { name: '', busy: 0 })
  return `<div class="pc-log-tiles">
    ${fps == null ? '' : tile('Fps', fps.toFixed(1))}
    ${tile('Processor', `${cpu.toFixed(0)}%`, t('game {0}%, others {1}%', game.toFixed(0), Math.max(0, cpu - game).toFixed(0)))}
    ${gpu ? tile('Graphics card', `${gpu.load.toFixed(0)}%`, `${gpu.temperature.toFixed(0)} °C, ${gpu.watts.toFixed(0)} W`) : ''}
    ${gpu ? tile('Card memory', `${gpu.usedGb.toFixed(1)} GB`, t('of {0} GB', gpu.totalGb.toFixed(1))) : ''}
    ${tile('Free memory', `${ramFreeGb.toFixed(1)} GB`, t('of {0} GB', ramTotalGb.toFixed(0)))}
    ${tile('Busiest disk', `${busiest.busy.toFixed(0)}%`, busiest.name)}
  </div>`
}

function body(): string {
  const { recording, live, lines, name, problem } = shown ?? { recording: false, live: null, lines: [], name: null, problem: null }
  const status = recording ? t('Recording now') : name ? t('Last recording') : t('Starts by itself with the game')
  return `<div class="pc-log-head">
      <div><strong>${tx('PC log')}</strong><small class="${recording ? 'pc-log-on' : ''}">${esc(status)}</small></div>
      <button type="button" class="btn sm" data-action="open-pc-logs">${icons.folder}<span>${tx('Open PC logs')}</span></button>
    </div>
    ${problem ? `<p class="pc-log-problem">${tx('The PC log could not be written: {0}', problem)}</p>` : ''}
    ${recording && live ? tiles(live) : ''}
    ${lines.length
      ? `<details${recording ? '' : ' open'}><summary>${tx('What it found')}</summary><ul>${lines.map(line => `<li>${esc(line)}</li>`).join('')}</ul></details>`
      : `<p>${tx('While you play or run a benchmark, Whiskey measures the processor, graphics card, memory, disks and other programs every 2 seconds.')}</p>`}`
}

async function refreshPcLog(): Promise<void> {
  if (state.tab !== 'Logs') return
  let next: PcLog
  try { next = await invoke<PcLog>('pc_log') } catch { return }
  if (JSON.stringify(next) === JSON.stringify(shown)) return
  // Keep the summary as the user left it while the numbers above it change.
  const open = document.querySelector<HTMLDetailsElement>('#pc-log details')?.open
  const same = shown?.recording === next.recording
  shown = next
  const box = el('pc-log')
  if (!box) return
  box.innerHTML = body()
  const details = box.querySelector('details')
  if (details && same && open !== undefined) details.open = open
}

/** Looks again every two seconds for as long as the Logs page is on screen. */
function mountPcLog(): void {
  if (typeof window === 'undefined') return
  if (timer !== undefined) window.clearInterval(timer)
  void refreshPcLog()
  timer = window.setInterval(() => {
    if (state.tab === 'Logs') {
      if (document.visibilityState === 'visible') void refreshPcLog()
    } else {
      window.clearInterval(timer)
      timer = undefined
    }
  }, 2000)
}

export { mountPcLog, renderPcLog }
