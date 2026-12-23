import './TitleCardSkeleton.css'

export default function TitleCardSkeleton() {
  return (
    <div class="fx-card-skeleton overflow-hidden" aria-hidden="true">
      <div class="fx-card-skeleton-media fx-skeleton" />
      <div class="fx-card-skeleton-body">
        <div class="fx-card-skeleton-line fx-skeleton" />
        <div class="fx-card-skeleton-line fx-card-skeleton-line-sm fx-skeleton" />
      </div>
    </div>
  )
}
