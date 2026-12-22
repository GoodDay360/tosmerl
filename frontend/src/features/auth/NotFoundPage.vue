<script setup lang="ts">
import { useTypedI18n } from '@/i18n'
import StatePanel from '@/components/common/StatePanel.vue'

const { t } = useTypedI18n()
</script>

<template>
  <div class="fx-wrap py-10">
    <StatePanel kind="empty" :title="t('states.notFoundTitle')" :body="t('states.notFoundBody')">
      <v-btn to="/" color="primary" variant="tonal">{{ t('states.goHome') }}</v-btn>
    </StatePanel>
  </div>
</template>
