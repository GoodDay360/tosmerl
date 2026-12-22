<template>
  <div class="fx-card-skeleton overflow-hidden" aria-hidden="true">
    <div class="fx-card-skeleton-media fx-skeleton" />
    <div class="fx-card-skeleton-body">
      <div class="fx-card-skeleton-line fx-skeleton" style="width: 82%" />
      <div class="fx-card-skeleton-line fx-card-skeleton-line-sm fx-skeleton" style="width: 46%" />
    </div>
  </div>
</template>

<style scoped>
.fx-card-skeleton {
  border: 1px solid rgba(var(--v-theme-overlay0), 0.24);
  background: rgb(var(--v-theme-surface));
  border-radius: 10px;
}
.fx-card-skeleton-media {
  width: 100%;
  aspect-ratio: 2 / 3;
  border-radius: 10px 10px 0 0;
}
.fx-card-skeleton-body {
  padding: 10px 6px 9px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.fx-card-skeleton-line {
  height: 13px;
  border-radius: 6px;
}
.fx-card-skeleton-line-sm {
  height: 10px;
}
</style>
