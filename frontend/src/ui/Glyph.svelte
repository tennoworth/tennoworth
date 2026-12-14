<script lang="ts">
  import { GLYPH_PATHS, type GlyphName } from './glyphs';

  let {
    name = 'unknown' as GlyphName,
    size = 16,
    label = '',
  }: { name?: GlyphName; size?: number; label?: string } = $props();
</script>

<svg
  class="glyph"
  viewBox="0 0 24 24"
  width={size}
  height={size}
  fill="none"
  stroke="currentColor"
  stroke-width="1.5"
  stroke-linecap="square"
  stroke-linejoin="miter"
  role={label ? 'img' : 'presentation'}
  aria-hidden={label ? undefined : 'true'}
  aria-label={label || undefined}
>
  <path d={GLYPH_PATHS[name] ?? GLYPH_PATHS.unknown} />
</svg>

<style>
  .glyph {
    flex: none;
    vertical-align: -0.15em;
    opacity: 0.85;
  }
</style>
