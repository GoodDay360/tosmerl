<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { mdiArrowLeft, mdiOpenInNew } from '@mdi/js'
import { useTypedI18n } from '@/i18n'
import { api, apiBase } from '@/lib/http'
import { translateError } from '@/lib/errors'
import StatePanel from '@/components/common/StatePanel.vue'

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

const { t } = useTypedI18n()
const spec = ref<OpenApiDocument | null>(null)
const loading = ref(true)
const error = ref('')
const selectedTag = ref<string>('all')

const rawUrl = computed(() => `${apiBase()}/docs/openapi.json`)

const methodOrder = ['get', 'post', 'put', 'patch', 'delete']

const endpoints = computed<EndpointRow[]>(() => {
  const rows: EndpointRow[] = []
  for (const [path, operations] of Object.entries(spec.value?.paths ?? {})) {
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

const tags = computed(() => {
  const set = new Set<string>()
  for (const ep of endpoints.value) for (const tag of ep.tags) set.add(tag)
  return [...set].sort()
})
const filteredEndpoints = computed(() =>
  selectedTag.value === 'all' ? endpoints.value : endpoints.value.filter((ep) => ep.tags.includes(selectedTag.value)),
)
const baseUrl = computed(() => spec.value?.servers?.[0]?.url ?? apiBase().replace(/\/api$/, ''))

function sampleLabel(sample: CodeSample): string {
  const lang = (sample.lang ?? '').toLowerCase()
  if (lang === 'curl') return t('docs.curlExample')
  if (lang === 'javascript' || lang === 'js') return t('docs.jsExample')
  return sample.label ?? sample.lang ?? t('docs.examples')
}

const guideItems = computed(() => [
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
  loading.value = true
  error.value = ''
  try {
    spec.value = await api.get<OpenApiDocument>('/docs/openapi.json')
  } catch (err) {
    error.value = translateError(t, err)
  } finally {
    loading.value = false
  }
}

onMounted(() => void load())
</script>

<template>
  <div class="fx-wrap py-6 d-flex flex-column ga-5">
    <div class="fx-docs-header d-flex flex-wrap align-end justify-space-between ga-3">
      <div class="fx-docs-heading d-flex align-start ga-2">
        <v-btn variant="text" :icon="mdiArrowLeft" to="/api-access" :aria-label="t('docs.backToApi')" />
        <div class="min-w-0">
          <h1 class="text-h5 text-sm-h4 font-weight-bold">{{ t('docs.title') }}</h1>
          <p class="text-body-2 text-medium-emphasis mt-1">{{ t('docs.intro') }}</p>
        </div>
      </div>
      <v-btn
        class="fx-docs-open"
        :href="rawUrl"
        target="_blank"
        rel="noopener noreferrer"
        variant="tonal"
        rounded="pill"
        :append-icon="mdiOpenInNew"
      >
        {{ t('docs.openJson') }}
      </v-btn>
    </div>

    <StatePanel v-if="loading" kind="loading" :body="t('app.loading')" />
    <StatePanel v-else-if="error" kind="error" :body="error" show-retry @retry="load" />

    <template v-else-if="spec">
      <v-card class="fx-glass rounded-xl pa-4 pa-sm-5" elevation="0">
        <div class="d-flex flex-wrap align-center ga-2 mb-2">
          <h2 class="text-h6 font-weight-bold">{{ spec.info?.title ?? 'TosMerl API' }}</h2>
          <v-chip v-if="spec.info?.version" size="small" variant="tonal">v{{ spec.info.version }}</v-chip>
          <v-chip v-if="spec.openapi" size="small" variant="outlined">OpenAPI {{ spec.openapi }}</v-chip>
        </div>
        <p v-if="spec.info?.description" class="text-body-2 text-medium-emphasis">{{ spec.info.description }}</p>
        <div class="mt-4">
          <div class="text-subtitle-2 font-weight-bold">{{ t('docs.baseUrl') }}</div>
          <code class="fx-docs-code d-inline-block mt-1">{{ baseUrl }}</code>
        </div>
        <div class="mt-4">
          <div class="text-subtitle-2 font-weight-bold">{{ t('docs.authentication') }}</div>
          <p class="text-body-2 text-medium-emphasis mt-1">{{ t('docs.authHelp') }}</p>
        </div>
      </v-card>

      <v-card class="fx-glass rounded-xl pa-4 pa-sm-5" elevation="0" data-test="api-guide">
        <h2 class="text-h6 font-weight-bold mb-3">{{ t('docs.guideTitle') }}</h2>
        <ol class="fx-guide-list">
          <li v-for="(item, idx) in guideItems" :key="idx" class="fx-guide-item">
            <v-chip size="x-small" color="primary" variant="tonal" class="fx-guide-num">{{ idx + 1 }}</v-chip>
            <span class="text-body-2">{{ item }}</span>
          </li>
        </ol>
      </v-card>

      <v-card class="fx-glass rounded-xl pa-4 pa-sm-5" elevation="0">
        <div class="d-flex flex-wrap align-center justify-space-between ga-3 mb-3">
          <h2 class="text-h6 font-weight-bold">{{ t('docs.endpoints') }}</h2>
          <div class="d-flex flex-wrap ga-2">
            <v-chip
              :color="selectedTag === 'all' ? 'primary' : undefined"
              :variant="selectedTag === 'all' ? 'flat' : 'outlined'"
              size="small"
              link
              @click="selectedTag = 'all'"
            >
              {{ t('common.all') }}
            </v-chip>
            <v-chip
              v-for="tag in tags"
              :key="tag"
              :color="selectedTag === tag ? 'primary' : undefined"
              :variant="selectedTag === tag ? 'flat' : 'outlined'"
              size="small"
              link
              @click="selectedTag = tag"
            >
              {{ tag }}
            </v-chip>
          </div>
        </div>

        <StatePanel v-if="!filteredEndpoints.length" kind="empty" :body="t('docs.noEndpoints')" />
        <div v-else class="d-flex flex-column ga-2">
          <v-card
            v-for="ep in filteredEndpoints"
            :key="`${ep.method}-${ep.path}`"
            class="fx-endpoint-row pa-3"
            elevation="0"
          >
            <div class="d-flex flex-wrap align-center ga-2">
              <v-chip :color="methodColor(ep.method)" variant="tonal" size="small" class="font-weight-bold">{{
                ep.method
              }}</v-chip>
              <code class="fx-docs-code">{{ ep.path }}</code>
            </div>
            <div v-if="ep.summary" class="text-body-2 font-weight-bold mt-2">{{ ep.summary }}</div>
            <div v-if="ep.description" class="text-caption text-medium-emphasis mt-1">{{ ep.description }}</div>
            <div class="mt-2">
              <div class="text-caption text-medium-emphasis">{{ t('docs.requiredScopes') }}</div>
              <div v-if="ep.scopes.length" class="d-flex flex-wrap ga-1 mt-1">
                <v-chip v-for="scope in ep.scopes" :key="scope" size="x-small" variant="outlined">{{ scope }}</v-chip>
              </div>
              <span v-else class="text-caption text-medium-emphasis">{{ t('docs.noScopeRequired') }}</span>
            </div>
            <div v-if="ep.codeSamples.length" class="mt-3 d-flex flex-column ga-2">
              <div class="text-caption font-weight-bold">{{ t('docs.examples') }}</div>
              <details
                v-for="(sample, idx) in ep.codeSamples"
                :key="`${ep.method}-${ep.path}-${idx}`"
                class="fx-sample-details"
              >
                <summary class="fx-sample-summary">{{ sampleLabel(sample) }}</summary>
                <pre class="fx-docs-pre fx-sample">{{ sample.source }}</pre>
              </details>
            </div>
          </v-card>
        </div>
      </v-card>

      <v-card v-if="spec.components" class="fx-glass rounded-xl pa-4 pa-sm-5" elevation="0">
        <h2 class="text-h6 font-weight-bold mb-3">{{ t('docs.schemas') }}</h2>
        <pre class="fx-docs-pre">{{ JSON.stringify(spec.components, null, 2) }}</pre>
      </v-card>
    </template>
  </div>
</template>

<style scoped>
.fx-docs-code {
  font-size: 12px;
  padding: 2px 7px;
  border-radius: 6px;
  background: rgba(var(--v-theme-surface0), 0.65);
  color: rgb(var(--v-theme-text));
  word-break: break-all;
}
.fx-endpoint-row {
  background: rgba(var(--v-theme-surface), 0.55);
  border: 1px solid rgba(var(--v-theme-overlay0), 0.22);
  border-radius: 14px;
}
.fx-sample {
  max-height: 260px;
}
.fx-sample-details {
  border: 1px solid rgba(var(--v-theme-overlay0), 0.22);
  border-radius: 10px;
  background: rgba(var(--v-theme-surface0), 0.3);
  overflow: hidden;
}
.fx-sample-summary {
  cursor: pointer;
  padding: 8px 12px;
  font-size: 12px;
  font-weight: 600;
  color: rgb(var(--v-theme-subtext0));
  user-select: none;
}
.fx-sample-summary:hover {
  color: rgb(var(--v-theme-text));
}
.fx-sample-details[open] .fx-sample-summary {
  border-bottom: 1px solid rgba(var(--v-theme-overlay0), 0.2);
}
.fx-sample-details .fx-docs-pre {
  border: 0;
  border-radius: 0;
  max-height: 260px;
}
.fx-docs-pre {
  max-height: 460px;
  overflow: auto;
  margin: 0;
  padding: 10px 12px;
  border-radius: 10px;
  background: rgba(var(--v-theme-surface0), 0.55);
  border: 1px solid rgba(var(--v-theme-overlay0), 0.2);
  font-size: 12px;
  line-height: 1.6;
  white-space: pre-wrap;
  word-break: break-word;
  color: rgb(var(--v-theme-subtext0));
}
.fx-docs-heading {
  flex: 1 1 260px;
  min-width: 0;
}
.fx-docs-heading h1 {
  overflow-wrap: anywhere;
}
.fx-docs-heading .v-btn {
  flex: 0 0 auto;
}
.fx-guide-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
.fx-guide-item {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  line-height: 1.55;
}
.fx-guide-num {
  flex: 0 0 auto;
  margin-top: 2px;
}
@media (max-width: 599px) {
  .fx-docs-header {
    align-items: stretch !important;
  }
  .fx-docs-heading {
    flex: 1 1 100%;
  }
  .fx-docs-heading h1 {
    font-size: 1.5rem;
    line-height: 1.25;
  }
  .fx-docs-open {
    width: 100%;
  }
  .fx-docs-pre {
    font-size: 11px;
    padding: 8px 10px;
  }
  .fx-endpoint-row {
    padding: 12px !important;
  }
}
</style>
