import { For, Show, createMemo, createSignal, onMount } from 'solid-js'
import { mdiArrowLeft, mdiOpenInNew } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api, apiBase } from '@/lib/http'
import { translateError } from '@/lib/errors'
import StatePanel from '@/components/common/StatePanel'
import { Button, Card, Chip } from '@/components/ui'
import './DocsPage.css'

interface CodeSample {
  lang?: string
  label?: string
  source?: string
}

interface OpenApiOperation {
  summary?: string
  description?: string
  tags?: string[]
  security?: unknown[]
  responses?: Record<string, unknown>
  'x-required-scopes'?: string[]
  'x-codeSamples'?: CodeSample[]
}

interface OpenApiDocument {
  openapi?: string
  info?: { title?: string; version?: string; description?: string }
  servers?: Array<{ url?: string; description?: string }>
  tags?: Array<{ name?: string; description?: string }>
  paths?: Record<string, Record<string, OpenApiOperation>>
  components?: Record<string, unknown>
}

interface EndpointRow {
  method: string
  path: string
  summary: string
  description: string
  tags: string[]
  scopes: string[]
  codeSamples: CodeSample[]
}

const methodOrder = ['get', 'post', 'put', 'patch', 'delete']

export default function DocsPage() {
  const { t } = useTypedI18n()
  const [spec, setSpec] = createSignal<OpenApiDocument | null>(null)
  const [loading, setLoading] = createSignal(true)
  const [error, setError] = createSignal('')
  const [selectedTag, setSelectedTag] = createSignal<string>('all')

  const rawUrl = createMemo(() => `${apiBase()}/docs/openapi.json`)

  const endpoints = createMemo<EndpointRow[]>(() => {
    const rows: EndpointRow[] = []
    for (const [path, operations] of Object.entries(spec()?.paths ?? {})) {
      for (const [method, operation] of Object.entries(operations ?? {})) {
        if (!methodOrder.includes(method.toLowerCase())) continue
        if (!operation || typeof operation !== 'object') continue
        const scopes = operation['x-required-scopes'] ?? []
        const rawSamples = operation['x-codeSamples'] ?? []
        rows.push({
          method: method.toUpperCase(),
          path,
          summary: operation.summary ?? '',
          description: operation.description ?? '',
          tags: operation.tags ?? [],
          scopes: Array.isArray(scopes) ? scopes.map(String) : [],
          codeSamples: Array.isArray(rawSamples)
            ? rawSamples.filter((sample): sample is CodeSample => Boolean(sample && typeof sample.source === 'string'))
            : [],
        })
      }
    }
    return rows.sort(
      (a, b) =>
        a.path.localeCompare(b.path) ||
        methodOrder.indexOf(a.method.toLowerCase()) - methodOrder.indexOf(b.method.toLowerCase()),
    )
  })

  const tags = createMemo(() => {
    const set = new Set<string>()
    for (const ep of endpoints()) for (const tag of ep.tags) set.add(tag)
    return [...set].sort()
  })
  const filteredEndpoints = createMemo(() =>
    selectedTag() === 'all' ? endpoints() : endpoints().filter((ep) => ep.tags.includes(selectedTag())),
  )
  const baseUrl = createMemo(() => spec()?.servers?.[0]?.url ?? apiBase().replace(/\/api$/, ''))

  function sampleLabel(sample: CodeSample): string {
    const lang = (sample.lang ?? '').toLowerCase()
    if (lang === 'curl') return t('docs.curlExample')
    if (lang === 'javascript' || lang === 'js') return t('docs.jsExample')
    return sample.label ?? sample.lang ?? t('docs.examples')
  }

  const guideItems = createMemo(() => [
    t('docs.guideAuth'),
    t('docs.guideScopes'),
    t('docs.guidePagination'),
    t('docs.guideErrors'),
    t('docs.guideIdempotency'),
  ])

  function methodColor(method: string): 'success' | 'primary' | 'warning' | 'error' | 'info' | 'default' {
    if (method === 'GET') return 'info'
    if (method === 'POST') return 'success'
    if (method === 'PUT') return 'warning'
    if (method === 'PATCH') return 'primary'
    if (method === 'DELETE') return 'error'
    return 'default'
  }

  async function load(): Promise<void> {
    setLoading(true)
    setError('')
    try {
      setSpec(await api.get<OpenApiDocument>('/docs/openapi.json'))
    } catch (err) {
      setError(translateError(t, err))
    } finally {
      setLoading(false)
    }
  }

  onMount(() => {
    void load()
  })

  return (
    <div class="fx-wrap py-6 d-flex flex-column ga-5">
      <div class="fx-docs-header d-flex flex-wrap align-end justify-space-between ga-3">
        <div class="fx-docs-heading d-flex align-start ga-2">
          <Button variant="text" icon={mdiArrowLeft} to="/api-access" aria-label={t('docs.backToApi')} />
          <div class="min-w-0">
            <h1 class="text-h5 text-sm-h4 font-weight-bold">{t('docs.title')}</h1>
            <p class="text-body-2 text-medium-emphasis mt-1">{t('docs.intro')}</p>
          </div>
        </div>
        <Button
          class="fx-docs-open"
          href={rawUrl()}
          target="_blank"
          rel="noopener noreferrer"
          variant="tonal"
          rounded="pill"
          appendIcon={mdiOpenInNew}
        >
          {t('docs.openJson')}
        </Button>
      </div>

      <Show when={!loading()} fallback={<StatePanel kind="loading" body={t('app.loading')} />}>
        <Show
          when={!error()}
          fallback={<StatePanel kind="error" body={error()} showRetry onRetry={() => void load()} />}
        >
          <Show when={spec()}>
            <Card class="fx-glass rounded-xl pa-4 pa-sm-5">
              <div class="d-flex flex-wrap align-center ga-2 mb-2">
                <h2 class="text-h6 font-weight-bold">{spec()!.info?.title ?? 'TosMerl API'}</h2>
                <Show when={spec()!.info?.version}>
                  <Chip size="small" variant="tonal">
                    v{spec()!.info!.version}
                  </Chip>
                </Show>
                <Show when={spec()!.openapi}>
                  <Chip size="small" variant="outlined">
                    OpenAPI {spec()!.openapi}
                  </Chip>
                </Show>
              </div>
              <Show when={spec()!.info?.description}>
                <p class="text-body-2 text-medium-emphasis">{spec()!.info!.description}</p>
              </Show>
              <div class="mt-4">
                <div class="text-subtitle-2 font-weight-bold">{t('docs.baseUrl')}</div>
                <code class="fx-docs-code d-inline-block mt-1">{baseUrl()}</code>
              </div>
              <div class="mt-4">
                <div class="text-subtitle-2 font-weight-bold">{t('docs.authentication')}</div>
                <p class="text-body-2 text-medium-emphasis mt-1">{t('docs.authHelp')}</p>
              </div>
            </Card>

            <Card class="fx-glass rounded-xl pa-4 pa-sm-5" data-test="api-guide">
              <h2 class="text-h6 font-weight-bold mb-3">{t('docs.guideTitle')}</h2>
              <ol class="fx-guide-list">
                <For each={guideItems()}>
                  {(item, idx) => (
                    <li class="fx-guide-item">
                      <Chip size="x-small" color="primary" variant="tonal" class="fx-guide-num">
                        {idx() + 1}
                      </Chip>
                      <span class="text-body-2">{item}</span>
                    </li>
                  )}
                </For>
              </ol>
            </Card>

            <Card class="fx-glass rounded-xl pa-4 pa-sm-5">
              <div class="d-flex flex-wrap align-center justify-space-between ga-3 mb-3">
                <h2 class="text-h6 font-weight-bold">{t('docs.endpoints')}</h2>
                <div class="d-flex flex-wrap ga-2">
                  <Chip
                    color={selectedTag() === 'all' ? 'primary' : undefined}
                    variant={selectedTag() === 'all' ? 'flat' : 'outlined'}
                    size="small"
                    link
                    onClick={() => setSelectedTag('all')}
                  >
                    {t('common.all')}
                  </Chip>
                  <For each={tags()}>
                    {(tag) => (
                      <Chip
                        color={selectedTag() === tag ? 'primary' : undefined}
                        variant={selectedTag() === tag ? 'flat' : 'outlined'}
                        size="small"
                        link
                        onClick={() => setSelectedTag(tag)}
                      >
                        {tag}
                      </Chip>
                    )}
                  </For>
                </div>
              </div>

              <Show
                when={filteredEndpoints().length}
                fallback={<StatePanel kind="empty" body={t('docs.noEndpoints')} />}
              >
                <div class="d-flex flex-column ga-2">
                  <For each={filteredEndpoints()}>
                    {(ep) => (
                      <Card class="fx-endpoint-row pa-3">
                        <div class="d-flex flex-wrap align-center ga-2">
                          <Chip color={methodColor(ep.method)} variant="tonal" size="small" class="font-weight-bold">
                            {ep.method}
                          </Chip>
                          <code class="fx-docs-code">{ep.path}</code>
                        </div>
                        <Show when={ep.summary}>
                          <div class="text-body-2 font-weight-bold mt-2">{ep.summary}</div>
                        </Show>
                        <Show when={ep.description}>
                          <div class="text-caption text-medium-emphasis mt-1">{ep.description}</div>
                        </Show>
                        <div class="mt-2">
                          <div class="text-caption text-medium-emphasis">{t('docs.requiredScopes')}</div>
                          <Show
                            when={ep.scopes.length}
                            fallback={
                              <span class="text-caption text-medium-emphasis">{t('docs.noScopeRequired')}</span>
                            }
                          >
                            <div class="d-flex flex-wrap ga-1 mt-1">
                              <For each={ep.scopes}>
                                {(scope) => (
                                  <Chip size="x-small" variant="outlined">
                                    {scope}
                                  </Chip>
                                )}
                              </For>
                            </div>
                          </Show>
                        </div>
                        <Show when={ep.codeSamples.length}>
                          <div class="mt-3 d-flex flex-column ga-2">
                            <div class="text-caption font-weight-bold">{t('docs.examples')}</div>
                            <For each={ep.codeSamples}>
                              {(sample) => (
                                <details class="fx-sample-details">
                                  <summary class="fx-sample-summary">{sampleLabel(sample)}</summary>
                                  <pre class="fx-docs-pre fx-sample">{sample.source}</pre>
                                </details>
                              )}
                            </For>
                          </div>
                        </Show>
                      </Card>
                    )}
                  </For>
                </div>
              </Show>
            </Card>

            <Show when={spec()!.components}>
              <Card class="fx-glass rounded-xl pa-4 pa-sm-5">
                <h2 class="text-h6 font-weight-bold mb-3">{t('docs.schemas')}</h2>
                <pre class="fx-docs-pre">{JSON.stringify(spec()!.components, null, 2)}</pre>
              </Card>
            </Show>
          </Show>
        </Show>
      </Show>
    </div>
  )
}
